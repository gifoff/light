//! Собирает VDOM-дерево виджета `<table>` (0.23.0).
//!
//! Структура дерева:
//!
//! ```text
//! root (Column)
//! ├─ header (Column) — если заданы `columns`
//! │  └─ header-row (Row) — одна `Text`-клетка на каждый заголовок
//! ├─ scroller (Column, overflow-y=auto, высота = `height`)
//! │  ├─ top spacer (Column, высота = верхний спейсер)
//! │  ├─ row (Row, высота = `row-height`)  × (render_start..render_end)
//! │  │  └─ cell (Text)  × N
//! │  └─ bottom spacer (Column, высота = нижний спейсер)
//! └─ footer (Row) — если режим `pages`
//! ```
//!
//! Ключи (используются для доставки событий в `on_event`):
//! - заголовок — `tbl:<source>:header` (Column), заголовочная строка —
//!   `tbl:<source>:header-row` (Row);
//! - скроллер — `tbl:<source>:scroller` (режимы `virtual`/`infinite`);
//!   в режиме `pages` — `tbl:<source>:scroller-p-<page>` (номер страницы
//!   — часть идентичности узла);
//! - строка — `tbl:<source>:row-<id>`;
//! - клетка — `tbl:<source>:row-<id>:c<i>`;
//! - кнопки футера — `tbl:<source>:prev` / `tbl:<source>:next`.
//!
//! Клетки (и заголовок, и строки) выстраиваются по 12-колонковой сетке:
//! ширина — 0, `flex-grow` — вес из атрибута `column-spans` (по умолчанию 1),
//! `flex-shrink` — 0.
//!
//! Динамические ключи интернируются через [`intern_key`]: одна и та же
//! строка всегда даёт один и тот же указатель, поэтому ключи стабильны между
//! рендерами (важно для diff и для адресации в DevTools).

use light_fw_core::vdom::{
    Align, ButtonType, Edges, NodeKind, Overflow, Size, VElement, WhiteSpace, intern_key,
};

use super::super::data::math::VirtualWindow;
use super::super::data::model::Row;
use super::super::data::{TableConfig, TableHandle, TableMode};

/// Строит дерево `<table>` для handle с колонками `columns`.
///
/// `columns` — заголовки колонок (из атрибута `columns`); если пусто —
/// заголовок не рисуется. `spans` — веса колонок по 12-колонковой сетке (из
/// атрибута `column-spans`, равные единицы при отсутствии/мусоре).
pub(super) fn build(handle: &TableHandle, columns: &[String], spans: &[f32]) -> VElement {
    let config = handle.config();
    let total = handle.len();
    let offset = handle.scroll_offset();

    let root = VElement::container(intern_key(""), NodeKind::Column, Vec::new());
    let mut root = root;
    root.style.width = Size::Percent(100.0);

    // Заголовок (если заданы колонки).
    if !columns.is_empty() {
        root.children.push(header(handle, columns, spans));
    }

    // Виртуализируемый скроллер (всегда рисуется; при пустом списке —
    // пустое состояние внутри).
    root.children
        .push(scroller(handle, &config, total, offset, spans));

    // Футер пагинации (только в режиме `pages`).
    if config.mode == TableMode::Pages {
        root.children.push(footer(handle, &config));
    }

    root
}

/// Заголовок: `Column` (ключ `tbl:<source>:header`) с заголовочной строкой
/// (`header-row`, `Row`) — одна `Text`-клетка на каждый заголовок.
///
/// `Column` нужен, чтобы ключ заголовка оставался контейнером: слоты и
/// пагинация (если они перенесены в заголовок) добавляются в него, а сама
/// строка получает отдельный ключ `tbl:<source>:header-row`.
fn header(handle: &TableHandle, columns: &[String], spans: &[f32]) -> VElement {
    let key = intern_key(&format!("tbl:{}:header", handle.source()));
    let mut header_el = VElement::container(key, NodeKind::Column, Vec::new());
    header_el.style.width = Size::Percent(100.0);
    header_el.children.push(header_row(handle, columns, spans));
    header_el
}

/// Заголовочная строка: одна `Text`-клетка на каждый заголовок.
///
/// Ширина 100%, высота 36px, `align-items: center`, фон `0xF1F5F9FF`;
/// клетки — по сетке (см. `apply_grid_style`).
fn header_row(handle: &TableHandle, columns: &[String], spans: &[f32]) -> VElement {
    let key = intern_key(&format!("tbl:{}:header-row", handle.source()));
    let mut row = VElement::container(key, NodeKind::Row, Vec::new());
    row.style.width = Size::Percent(100.0);
    row.style.height = Size::Px(36.0);
    row.style.align_items = Align::Center;
    row.style.background = Some(0xF1F5F9FF);
    for (i, label) in columns.iter().enumerate() {
        let key = intern_key(&format!("tbl:{}:header:c{}", handle.source(), i));
        let mut cell = VElement::leaf(
            key,
            NodeKind::Text {
                content: label.clone(),
            },
        );
        apply_grid_style(&mut cell, spans, i, 0x0F172AFF);
        row.children.push(cell);
    }
    row
}

/// Стили сетки для клетки таблицы (атрибут `column-spans`): `width: 0`,
/// `flex-grow` — вес колонки, `flex-shrink: 0`, отступы 8px,
/// `white-space: nowrap`, `font-size: 13px`.
fn apply_grid_style(cell: &mut VElement, spans: &[f32], index: usize, color: u32) {
    cell.style.width = Size::Px(0.0);
    cell.style.flex_grow = spans.get(index).copied().unwrap_or(1.0);
    cell.style.flex_shrink = 0.0;
    cell.style.padding = Edges::all(8.0);
    cell.style.white_space = Some(WhiteSpace::Nowrap);
    cell.style.font_size = Some(13.0);
    cell.style.font_color = Some(color);
}

/// Скроллер: верхний спейсер + видимые строки + нижний спейсер.
///
/// При пустом списке вместо спейсеров и строк рисуется текст «Нет данных».
fn scroller(
    handle: &TableHandle,
    config: &TableConfig,
    total: usize,
    offset: f32,
    spans: &[f32],
) -> VElement {
    // Режим `pages`: отрисовываются только строки текущей страницы, без
    // спейсеров (смещение локально для страницы, см. `TableHandle::set_page`).
    if config.mode == TableMode::Pages {
        return scroller_pages(handle, config, total, spans);
    }
    let key = intern_key(&format!("tbl:{}:scroller", handle.source()));
    let mut scroller = VElement::container(key, NodeKind::Column, Vec::new());
    scroller.style.width = Size::Percent(100.0);
    scroller.style.height = Size::Px(config.height);
    scroller.style.overflow_y = Overflow::Auto;

    if total == 0 {
        let empty = VElement::leaf(
            intern_key(&format!("tbl:{}:empty", handle.source())),
            NodeKind::Text {
                content: "Нет данных".to_string(),
            },
        );
        scroller.children.push(empty);
        return scroller;
    }

    let window = VirtualWindow::new(total, config.row_height, config.height, config.buffer);

    // Клампим смещение к новому содержимому (например, после фильтра):
    // скролл сохраняется, но не уходит за конец списка (ROADMAP: «скролл
    // клампится, а не сбрасывается в начало»).
    let offset = offset.clamp(0.0, window.max_scroll());

    // Верхний спейсер (место под строки выше первой отрисовываемой).
    let top = window.top_spacer_height(offset);
    if top > 0.0 {
        let mut spacer = VElement::container(
            intern_key(&format!("tbl:{}:top", handle.source())),
            NodeKind::Column,
            Vec::new(),
        );
        spacer.style.height = Size::Px(top);
        scroller.children.push(spacer);
    }

    // Видимые строки (с буфером).
    for index in window.render_start(offset)..window.render_end(offset) {
        if let Some(row) = handle.row_at(index) {
            scroller
                .children
                .push(render_row(handle, row.as_ref(), config.row_height, spans));
        }
    }

    // Нижний спейсер (место под строки ниже последней отрисовываемой).
    let bottom = window.bottom_spacer_height(offset);
    if bottom > 0.0 {
        let mut spacer = VElement::container(
            intern_key(&format!("tbl:{}:bottom", handle.source())),
            NodeKind::Column,
            Vec::new(),
        );
        spacer.style.height = Size::Px(bottom);
        scroller.children.push(spacer);
    }

    scroller
}

/// Скроллер в режиме `pages`: строки текущей страницы
/// (`page * page_size..page * page_size + page_size`), без спейсеров —
/// контент страницы прокручивается внутри скроллера.
fn scroller_pages(
    handle: &TableHandle,
    config: &TableConfig,
    total: usize,
    spans: &[f32],
) -> VElement {
    // page_size >= 1 гарантируется `TableHandle::set_config`.
    let total_pages = total.div_ceil(config.page_size.max(1));
    // Страница клампится на случай, если handle ещё не клампит её
    // (например, после изменения строк без `set_rows`).
    let page = handle.current_page().min(total_pages.saturating_sub(1));
    let key = intern_key(&format!("tbl:{}:scroller-p-{page}", handle.source()));
    let mut scroller = VElement::container(key, NodeKind::Column, Vec::new());
    scroller.style.width = Size::Percent(100.0);
    scroller.style.height = Size::Px(config.height);
    scroller.style.overflow_y = Overflow::Auto;

    if total == 0 {
        let empty = VElement::leaf(
            intern_key(&format!("tbl:{}:empty", handle.source())),
            NodeKind::Text {
                content: "Нет данных".to_string(),
            },
        );
        scroller.children.push(empty);
        return scroller;
    }

    let start = page * config.page_size;
    let end = (start + config.page_size).min(total);
    for index in start..end {
        if let Some(row) = handle.row_at(index) {
            scroller
                .children
                .push(render_row(handle, row.as_ref(), config.row_height, spans));
        }
    }

    scroller
}

/// Одна строка таблицы: `Row` с клетками-`Text`.
///
/// Высота строки жёстко `row_height` (инвариант виртуализации: спейсеры +
/// строки = полная высота содержимого). Клетки раскладываются по той же
/// сетке, что и заголовок (см. `apply_grid_style`).
fn render_row(handle: &TableHandle, row: &dyn Row, row_height: f32, spans: &[f32]) -> VElement {
    let id = row.row_id();
    let key = intern_key(&format!("tbl:{}:row-{}", handle.source(), id));
    let mut row_el = VElement::container(key, NodeKind::Row, Vec::new());
    row_el.style.width = Size::Percent(100.0);
    row_el.style.height = Size::Px(row_height);
    row_el.style.align_items = Align::Center;
    row_el.style.overflow_y = Overflow::Hidden;
    for (i, cell) in row.cells().iter().enumerate() {
        let cell_key = intern_key(&format!("tbl:{}:row-{}:c{}", handle.source(), id, i));
        let mut cell_el = VElement::leaf(
            cell_key,
            NodeKind::Text {
                content: cell.clone(),
            },
        );
        apply_grid_style(&mut cell_el, spans, i, 0x334155FF);
        row_el.children.push(cell_el);
    }
    row_el
}

/// Футер пагинации: «Стр. X из Y» + кнопки «Предыдущая» / «Следующая».
///
/// Без строк — «Стр. 0 из 0»; кнопки заблокированы, если страниц одна или
/// ноль.
fn footer(handle: &TableHandle, config: &TableConfig) -> VElement {
    let total = handle.len();
    // page_size >= 1 гарантируется `TableHandle::set_config`.
    let total_pages = total.div_ceil(config.page_size.max(1));
    let page = handle.current_page().min(total_pages.saturating_sub(1));
    let label = if total_pages == 0 {
        "Стр. 0 из 0".to_string()
    } else {
        format!("Стр. {} из {}", page + 1, total_pages)
    };

    let key = intern_key(&format!("tbl:{}:footer", handle.source()));
    let mut footer = VElement::container(key, NodeKind::Row, Vec::new());

    let label_el = VElement::leaf(
        intern_key(&format!("tbl:{}:label", handle.source())),
        NodeKind::Text { content: label },
    );
    footer.children.push(label_el);

    let disabled = total_pages <= 1;
    footer
        .children
        .push(button(handle, "prev", "Предыдущая", disabled));
    footer
        .children
        .push(button(handle, "next", "Следующая", disabled));

    footer
}

/// Кнопка футера: `Button`-контейнер с одной `Text`-подписью.
fn button(handle: &TableHandle, name: &str, label: &str, disabled: bool) -> VElement {
    let key = intern_key(&format!("tbl:{}:{}", handle.source(), name));
    let text = VElement::leaf(
        intern_key(&format!("tbl:{}:{}:label", handle.source(), name)),
        NodeKind::Text {
            content: label.to_string(),
        },
    );
    VElement::container(
        key,
        NodeKind::Button {
            disabled,
            button_type: ButtonType::Button,
        },
        vec![text],
    )
}
