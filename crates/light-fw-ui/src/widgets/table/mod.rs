//! Виджет **Table** (0.23.0): кастомный элемент `<table source="…" …>`.
//!
//! ## Модель
//!
//! Таблица — колонка с заголовком, виртуализируемым скроллером и (в режиме
//! `pages`) футером пагинации. Данные живут в [`TableHandle`] (ищется по
//! `source` через thread-local реестр); сам виджет не хранит постоянного
//! состояния — экземпляр пересоздаётся при каждом рендере, поэтому в `render`
//! он лишь складывает ссылку на handle в `RefCell` и использует её в
//! `on_event`.
//!
//! Атрибуты (все опциональные; дефолты виджета применяются всегда, явный
//! атрибут их переопределяет):
//!
//! | атрибут      | поле                      | дефолт              |
//! |--------------|---------------------------|---------------------|
//! | `source`     | ключ handle               | (без него — пустой) |
//! | `mode`       | `virtual`/`pages`/`infinite` | `virtual`       |
//! | `row-height` | высота строки (px)        | `32`                |
//! | `height`     | высота скроллера (px)     | `300`               |
//! | `buffer`     | буфер (строки)            | `3`                 |
//! | `page-size`  | строк на страницу (pages) | `20`                |
//! | `columns`    | заголовки, через запятую  | (без заголовка)     |
//! | `column-spans` | веса колонок по 12-колонковой сетке, через запятую | равные веса `1` |
//! | `pagination` | позиция пагинации (pages) | `footer`            |
//!
//! Данные меняет приложение через методы handle (`set_rows` / `append_rows` /
//! `set_page` / `sort`) — они вызывают колбэки и запрашивают перерисовку.
//! События виджета:
//! - `Scroll` (со скроллера) → виджет записывает смещение в handle и в режиме
//!   `infinite` вызывает `on_load_more` у дна;
//! - `Click` → клик по строке (`on_row_click`) или навигация по страницам
//!   (`on_page`) — по ключу целевого узла.
//!
//! Слоты: прямые дети `<table>` с `slot="header"`/`slot="footer"` добавляются
//! в соответствующий контейнер (header-слот — до заголовочной строки,
//! footer-слот — после пагинации); дети без слота и с неизвестным слотом не
//! рендерятся.

use std::cell::RefCell;
use std::rc::Rc;

use light_fw_core::plugins::{CustomElement, CustomElementFactory, EventCtx};
use light_fw_core::vdom::{Event, NodeKind, Size, VElement, intern_key};

use super::data::{TableConfig, TableHandle, TableMode, registry};

mod render;

/// Кастомный элемент `<table>`: виртуализированная таблица (см. doc модуля).
pub struct Table {
    /// Handle, найденный по `source` в `render` (экземпляр пересоздаётся при
    /// каждом рендере, поэтому ссылка хранится здесь и используется в
    /// `on_event`).
    handle: RefCell<Option<Rc<TableHandle>>>,
}

impl Table {
    fn new() -> Self {
        Self {
            handle: RefCell::new(None),
        }
    }
}

impl CustomElement for Table {
    fn tag(&self) -> &'static str
    where
        Self: Sized,
    {
        "table"
    }

    fn render(&self, attrs: &[(&'static str, String)], children: &[VElement]) -> VElement {
        // Слоты: только прямые дети `<table>` с `slot="header"`/`slot="footer"`.
        // Дети без слота и с неизвестным слотом не рендерятся. Детей клонируем
        // (ключи, атрибуты и обработчики сохраняются).
        let (mut header_slot, mut footer_slot) = (Vec::new(), Vec::new());
        for child in children {
            match child.attr("slot") {
                Some("header") => header_slot.push(child.clone()),
                Some("footer") => footer_slot.push(child.clone()),
                _ => {}
            }
        }

        // Дефолты виджета (применяются ВСЕГДА; явный атрибут перекрывает).
        let mut config = TableConfig::default();
        let mut columns: Vec<String> = Vec::new();
        let mut column_spans: Option<String> = None;
        let mut pagination = Pagination::Footer;
        let mut source: Option<String> = None;
        for (name, val) in attrs {
            match *name {
                "source" => source = Some(val.clone()),
                "mode" => config.mode = parse_mode(val),
                "row-height" => config.row_height = parse_f32(val).unwrap_or(config.row_height),
                "height" => config.height = parse_f32(val).unwrap_or(config.height),
                "buffer" => config.buffer = parse_usize(val).unwrap_or(config.buffer),
                "page-size" => config.page_size = parse_usize(val).unwrap_or(config.page_size),
                "columns" => {
                    columns = val
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                }
                "column-spans" => column_spans = Some(val.clone()),
                // Используется только в режиме `pages`; дефолт — `footer`.
                // Не храним в конфиге: позиция пагинации нужна только при
                // рендере (как `columns`/`column-spans`).
                "pagination" => pagination = parse_pagination(val),
                // Остальные атрибуты игнорируются.
                _ => {}
            }
        }
        // Веса колонок вычисляем после парсинга `columns`: порядок атрибутов
        // в шаблоне может быть любым.
        let spans = column_spans
            .as_deref()
            .map(|v| parse_column_spans(v, columns.len()))
            .unwrap_or_else(|| vec![1.0; columns.len()]);
        // Защита от нулевых/отрицательных размеров (деление на ноль в
        // виртуализации).
        if config.row_height <= 0.0 {
            config.row_height = TableConfig::default().row_height;
        }
        if config.height <= 0.0 {
            config.height = TableConfig::default().height;
        }
        if config.page_size == 0 {
            config.page_size = TableConfig::default().page_size;
        }

        // Ищем handle по `source` и сохраняем ссылку для `on_event`.
        let handle = source.as_deref().and_then(registry::table);
        *self.handle.borrow_mut() = handle;

        if let Some(handle) = self.handle.borrow().as_ref() {
            // Конфигурация виджета записывается в handle: `on_event` читает её
            // через `handle.config()`.
            handle.set_config(config);
            render::build(
                handle,
                &columns,
                &spans,
                &header_slot,
                &footer_slot,
                pagination,
            )
        } else {
            // Нет handle (нет `source` или handle не зарегистрирован): рисуем
            // пустой контейнер, чтобы виджет не падал.
            let mut root = VElement::container(intern_key(""), NodeKind::Column, Vec::new());
            root.style.width = Size::Percent(100.0);
            root
        }
    }

    /// События: `Scroll` (смещение + infinite-подгрузка) и `Click` (строка /
    /// страница).
    fn on_event(&mut self, event: &Event, ctx: &mut EventCtx<'_>) {
        let handle_ref = self.handle.borrow();
        let Some(handle) = handle_ref.as_ref() else {
            return;
        };
        match event {
            Event::Scroll(info) => {
                handle.set_scroll_offset(info.y);
                // У дна (в пределах 100 px) запрашиваем подгрузку.
                if handle.should_load_more(info.y, 100.0) {
                    handle.load_more();
                }
            }
            Event::Click => handle_click(handle, &ctx.target),
            _ => {}
        }
    }
}

/// Разбирает клик по ключу целевого узла: строка → `on_row_click`, кнопка
/// футера → навигация по страницам.
fn handle_click(handle: &TableHandle, target: &str) {
    // Строка: ищем сегмент `row-<id>` в целевом ключе (работает и для самой
    // строки, и для клетки внутри неё, например `tbl:s:row-r0003:c0`).
    if let Some(row_id) = target.split(':').find_map(|seg| seg.strip_prefix("row-")) {
        handle.click_row(row_id);
        return;
    }
    // Кнопки футера: префиксное сопоставление (`tbl:<source>:next` / `prev`).
    let next_prefix = format!("tbl:{}:next", handle.source());
    let prev_prefix = format!("tbl:{}:prev", handle.source());
    if target.starts_with(&next_prefix) {
        handle.next_page();
    } else if target.starts_with(&prev_prefix) {
        handle.prev_page();
    }
}

/// Фабрика плагина: регистрирует кастомный элемент `table`
/// (distributed-slice). `const`: все поля — `&'static`/`fn pointer`.
///
/// `core_version_req: "^0.22"` — согласовано с другими виджетами light-fw-ui.
const TABLE: CustomElementFactory = CustomElementFactory {
    tag: "table",
    core_version_req: "^0.22",
    crate_name: "light-fw-ui",
    provides: &["table"],
    factory: || Box::new(Table::new()),
};

#[linkme::distributed_slice(light_fw_core::plugins::REGISTERED_COMPONENTS)]
static TABLE_ENTRY: CustomElementFactory = TABLE;

/// Парсит режим (`virtual`/`pages`/`infinite`); неизвестное → `virtual`.
fn parse_mode(value: &str) -> TableMode {
    match value.trim().to_ascii_lowercase().as_str() {
        "pages" => TableMode::Pages,
        "infinite" => TableMode::Infinite,
        _ => TableMode::Virtual,
    }
}

/// Позиция пагинации (атрибут `pagination`, режим `pages`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pagination {
    /// В заголовке (`pagination="header"`).
    Header,
    /// В футере (`pagination="footer"`) — дефолт.
    Footer,
    /// Не рисуется (`pagination="none"`).
    None,
}

/// Парсит `pagination` (`header`/`footer`/`none`); неизвестное → `footer`.
fn parse_pagination(value: &str) -> Pagination {
    match value.trim().to_ascii_lowercase().as_str() {
        "header" => Pagination::Header,
        "none" => Pagination::None,
        _ => Pagination::Footer,
    }
}

/// Парсит `px`/число в `f32` (`"32"` или `"32px"` → `32.0`).
fn parse_f32(value: &str) -> Option<f32> {
    let v = value.trim().strip_suffix("px").unwrap_or(value).trim();
    if v.is_empty() {
        return None;
    }
    v.parse::<f32>().ok()
}

/// Парсит целое в `usize` (`"3"` → `Some(3)`).
fn parse_usize(value: &str) -> Option<usize> {
    value.trim().parse::<usize>().ok()
}

/// Парсит `column-spans` (`"2,4,4,2"` — веса колонок по 12-колонковой сетке).
///
/// Требует ровно `column_count` положительных целых; при несовпадении
/// количества, «мусоре» или нулях — равные веса `1` (сумма весов не обязана
/// равняться 12 — веса нормализуются раскладкой).
fn parse_column_spans(value: &str, column_count: usize) -> Vec<f32> {
    if column_count == 0 {
        return Vec::new();
    }
    let parts: Option<Vec<usize>> = value
        .split(',')
        .map(|p| p.trim().parse::<usize>().ok())
        .collect();
    match parts {
        Some(parts) if parts.len() == column_count && parts.iter().all(|p| *p > 0) => {
            parts.into_iter().map(|p| p as f32).collect()
        }
        _ => vec![1.0; column_count],
    }
}

#[cfg(test)]
mod tests;
