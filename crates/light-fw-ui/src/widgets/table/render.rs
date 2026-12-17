//! Собирает VDOM-дерево виджета `<table>` (0.23.0).
//!
//! Структура дерева:
//!
//! ```text
//! root (Column)
//! ├─ header (Column) — если заданы `columns`, есть header-слот или
//! │  `pagination="header"` (режим `pages`)
//! │  ├─ дети header-слота (`slot="header"`)
//! │  ├─ header-row (Row) — одна `Text`-клетка на каждый заголовок
//! │  └─ pagination (Row) — если `pages` и `pagination="header"`
//! ├─ body (Column) — всегда
//! │  └─ scroller (Column, overflow-y=auto, высота = `height`)
//! │     ├─ top spacer (Column, высота = верхний спейсер)
//! │     ├─ row (Row, высота = `row-height`)  × (render_start..render_end)
//! │     │  └─ cell (Text)  × N
//! │     └─ bottom spacer (Column, высота = нижний спейсер)
//! └─ footer (Column) — если есть footer-слот или `pagination="footer"`
//!    ├─ pagination (Row) — если `pages` и `pagination="footer"`
//!    └─ дети footer-слота (`slot="footer"`)
//! ```
//!
//! Ключи (используются для доставки событий в `on_event`):
//! - заголовок — `tbl:<source>:header` (Column), заголовочная строка —
//!   `tbl:<source>:header-row` (Row);
//! - body — `tbl:<source>:body` (Column);
//! - скроллер — `tbl:<source>:scroller` (режимы `virtual`/`infinite`);
//!   в режиме `pages` — `tbl:<source>:scroller-p-<page>` (номер страницы
//!   — часть идентичности узла);
//! - строка — `tbl:<source>:row-<id>`;
//! - клетка — `tbl:<source>:row-<id>:c<i>`;
//! - пагинация — `tbl:<source>:pagination` (Row), лэйбл —
//!   `tbl:<source>:label`;
//! - кнопки пагинации — `tbl:<source>:prev` / `tbl:<source>:next`;
//! - пустое состояние — `tbl:<source>:empty` (Column) и
//!   `tbl:<source>:empty:text` (Text).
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
use super::super::data::theme;
use super::super::data::{TableConfig, TableHandle, TableMode};
use super::Pagination;

/// Строит дерево `<table>` для handle с колонками `columns`.
///
/// `columns` — заголовки колонок (из атрибута `columns`); если пусто —
/// заголовок не рисуется. `spans` — веса колонок по 12-колонковой сетке (из
/// атрибута `column-spans`, равные единицы при отсутствии/мусоре).
/// `header_slot`/`footer_slot` — дети `<table>` с `slot="header"`/
/// `slot="footer"`; `pagination` — позиция пагинации (атрибут
/// `pagination`).
pub(super) fn build(
    handle: &TableHandle,
    columns: &[String],
    spans: &[f32],
    header_slot: &[VElement],
    footer_slot: &[VElement],
    pagination: Pagination,
) -> VElement {
    let config = handle.config();
    let total = handle.len();
    let offset = handle.scroll_offset();

    let root = VElement::container(intern_key(""), NodeKind::Column, Vec::new());
    let mut root = root;
    root.style.width = Size::Percent(100.0);
    root.style.background = Some(theme::ROW_BG);
    root.style.border_size = 1.0;
    root.style.border_color = Some(theme::BORDER);

    // Заголовок: если заданы колонки, есть header-слот или пагинация в
    // заголовке.
    let header_visible = !columns.is_empty()
        || !header_slot.is_empty()
        || (config.mode == TableMode::Pages && pagination == Pagination::Header);
    if header_visible {
        root.children.push(header(
            handle,
            columns,
            spans,
            header_slot,
            &config,
            pagination,
        ));
    }

    // Body: всегда рисуется; внутри — виртуализируемый скроллер (при пустом
    // списке — пустое состояние внутри скроллера).
    let mut body = VElement::container(
        intern_key(&format!("tbl:{}:body", handle.source())),
        NodeKind::Column,
        Vec::new(),
    );
    body.style.width = Size::Percent(100.0);
    body.children
        .push(scroller(handle, &config, total, offset, spans));
    root.children.push(body);

    // Футер: если есть footer-слот или пагинация в футере.
    let footer_visible = !footer_slot.is_empty()
        || (config.mode == TableMode::Pages && pagination == Pagination::Footer);
    if footer_visible {
        root.children
            .push(footer(handle, &config, footer_slot, pagination));
    }

    root
}

/// Заголовок: `Column` (ключ `tbl:<source>:header`) с заголовочной строкой
/// (`header-row`, `Row`) — одна `Text`-клетка на каждый заголовок.
///
/// `Column` нужен, чтобы ключ заголовка оставался контейнером: слоты и
/// пагинация (если она в заголовке) добавляются в него, а сама строка
/// получает отдельный ключ `tbl:<source>:header-row`.
fn header(
    handle: &TableHandle,
    columns: &[String],
    spans: &[f32],
    header_slot: &[VElement],
    config: &TableConfig,
    pagination: Pagination,
) -> VElement {
    let key = intern_key(&format!("tbl:{}:header", handle.source()));
    let mut header_el = VElement::container(key, NodeKind::Column, Vec::new());
    header_el.style.width = Size::Percent(100.0);
    // Дети header-слота — до заголовочной строки (ключи и атрибуты
    // сохраняются при клонировании).
    for child in header_slot {
        header_el.children.push(child.clone());
    }
    if !columns.is_empty() {
        header_el.children.push(header_row(handle, columns, spans));
    }
    // Пагинация в заголовке — после заголовочной строки.
    if config.mode == TableMode::Pages && pagination == Pagination::Header {
        header_el.children.push(pagination_row(handle, config));
    }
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
    row.style.height = Size::Px(theme::HEADER_HEIGHT);
    row.style.align_items = Align::Center;
    row.style.background = Some(theme::HEADER_BG);
    for (i, label) in columns.iter().enumerate() {
        let key = intern_key(&format!("tbl:{}:header:c{}", handle.source(), i));
        let mut cell = VElement::leaf(
            key,
            NodeKind::Text {
                content: label.clone(),
            },
        );
        apply_grid_style(&mut cell, spans, i, theme::TEXT);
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
    cell.style.padding = Edges::all(theme::CELL_PAD);
    cell.style.white_space = Some(WhiteSpace::Nowrap);
    cell.style.font_size = Some(theme::FONT_SIZE);
    cell.style.font_color = Some(color);
}

/// Скроллер: верхний спейсер + видимые строки + нижний спейсер.
///
/// При пустом списке вместо спейсеров и строк рисуется пустое состояние
/// (см. `empty_state`).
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
        scroller.children.push(empty_state(handle));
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

    // Видимые строки (с буфером). `render_index` — позиция в порядке
    // отрисовки: по ней строится зебра (см. `render_row`).
    let start = window.render_start(offset);
    let end = window.render_end(offset);
    for (render_index, index) in (start..end).enumerate() {
        if let Some(row) = handle.row_at(index) {
            scroller.children.push(render_row(
                handle,
                row.as_ref(),
                config.row_height,
                spans,
                render_index,
            ));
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
        scroller.children.push(empty_state(handle));
        return scroller;
    }

    let start = page * config.page_size;
    let end = (start + config.page_size).min(total);
    for (render_index, index) in (start..end).enumerate() {
        if let Some(row) = handle.row_at(index) {
            scroller.children.push(render_row(
                handle,
                row.as_ref(),
                config.row_height,
                spans,
                render_index,
            ));
        }
    }

    scroller
}

/// Одна строка таблицы: `Row` с клетками-`Text`.
///
/// Высота строки жёстко `row_height` (инвариант виртуализации: спейсеры +
/// строки = полная высота содержимого). Клетки раскладываются по той же
/// сетке, что и заголовок (см. `apply_grid_style`).
///
/// `render_index` — позиция строки в порядке отрисовки: фон строки зебрируется
/// по ней (`ROW_BG` / `ROW_ALT_BG`).
fn render_row(
    handle: &TableHandle,
    row: &dyn Row,
    row_height: f32,
    spans: &[f32],
    render_index: usize,
) -> VElement {
    let id = row.row_id();
    let key = intern_key(&format!("tbl:{}:row-{}", handle.source(), id));
    let mut row_el = VElement::container(key, NodeKind::Row, Vec::new());
    row_el.style.width = Size::Percent(100.0);
    row_el.style.height = Size::Px(row_height);
    row_el.style.align_items = Align::Center;
    row_el.style.overflow_y = Overflow::Hidden;
    row_el.style.background = if render_index.is_multiple_of(2) {
        Some(theme::ROW_BG)
    } else {
        Some(theme::ROW_ALT_BG)
    };
    for (i, cell) in row.cells().iter().enumerate() {
        let cell_key = intern_key(&format!("tbl:{}:row-{}:c{}", handle.source(), id, i));
        let mut cell_el = VElement::leaf(
            cell_key,
            NodeKind::Text {
                content: cell.clone(),
            },
        );
        apply_grid_style(&mut cell_el, spans, i, theme::TEXT_MUTED);
        row_el.children.push(cell_el);
    }
    row_el
}

/// Футер: `Column` (ключ `tbl:<source>:footer`).
///
/// Пагинация (если `pagination="footer"`) — до детей footer-слота; сами
/// дети слота клонируются (ключи, атрибуты и обработчики сохраняются).
fn footer(
    handle: &TableHandle,
    config: &TableConfig,
    footer_slot: &[VElement],
    pagination: Pagination,
) -> VElement {
    let key = intern_key(&format!("tbl:{}:footer", handle.source()));
    let mut footer = VElement::container(key, NodeKind::Column, Vec::new());
    footer.style.width = Size::Percent(100.0);
    footer.style.background = Some(theme::FOOTER_BG);
    // Пагинация в футере — до детей слота.
    if config.mode == TableMode::Pages && pagination == Pagination::Footer {
        footer.children.push(pagination_row(handle, config));
    }
    for child in footer_slot {
        footer.children.push(child.clone());
    }
    footer
}

/// Строка пагинации: «Стр. X из Y» + кнопки «Предыдущая» / «Следующая».
///
/// Без строк — «Стр. 0 из 0»; кнопки заблокированы, если страниц одна или
/// ноль.
fn pagination_row(handle: &TableHandle, config: &TableConfig) -> VElement {
    let total = handle.len();
    // page_size >= 1 гарантируется `TableHandle::set_config`.
    let total_pages = total.div_ceil(config.page_size.max(1));
    let page = handle.current_page().min(total_pages.saturating_sub(1));
    let label = if total_pages == 0 {
        "Стр. 0 из 0".to_string()
    } else {
        format!("Стр. {} из {}", page + 1, total_pages)
    };

    let key = intern_key(&format!("tbl:{}:pagination", handle.source()));
    let mut row = VElement::container(key, NodeKind::Row, Vec::new());
    row.style.height = Size::Px(theme::HEADER_HEIGHT);
    row.style.padding = Edges::all(theme::CELL_PAD);
    row.style.align_items = Align::Center;
    row.style.background = Some(theme::FOOTER_BG);

    let mut label_el = VElement::leaf(
        intern_key(&format!("tbl:{}:label", handle.source())),
        NodeKind::Text { content: label },
    );
    label_el.style.font_size = Some(theme::FONT_SIZE);
    row.children.push(label_el);

    let disabled = total_pages <= 1;
    row.children
        .push(button(handle, "prev", "Предыдущая", disabled));
    row.children
        .push(button(handle, "next", "Следующая", disabled));

    row
}

/// Пустое состояние: `Column` `tbl:<source>:empty` (ширина 100%, padding 16,
/// по центру) с текстом `tbl:<source>:empty:text` «Нет данных».
fn empty_state(handle: &TableHandle) -> VElement {
    let mut empty = VElement::container(
        intern_key(&format!("tbl:{}:empty", handle.source())),
        NodeKind::Column,
        Vec::new(),
    );
    empty.style.width = Size::Percent(100.0);
    empty.style.padding = Edges::all(16.0);
    empty.style.align_items = Align::Center;
    let mut text = VElement::leaf(
        intern_key(&format!("tbl:{}:empty:text", handle.source())),
        NodeKind::Text {
            content: "Нет данных".to_string(),
        },
    );
    text.style.font_color = Some(theme::TEXT_MUTED);
    empty.children.push(text);
    empty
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
