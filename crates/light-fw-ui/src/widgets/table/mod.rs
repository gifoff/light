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
//!
//! Данные меняет приложение через методы handle (`set_rows` / `append_rows` /
//! `set_page` / `sort`) — они вызывают колбэки и запрашивают перерисовку.
//! События виджета:
//! - `Scroll` (со скроллера) → виджет записывает смещение в handle и в режиме
//!   `infinite` вызывает `on_load_more` у дна;
//! - `Click` → клик по строке (`on_row_click`) или навигация по страницам
//!   (`on_page`) — по ключу целевого узла.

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
        // children намеренно игнорируются: `<table>` строит поддерево по
        // handle, найденному по `source` (см. doc модуля).
        let _ = children;

        // Дефолты виджета (применяются ВСЕГДА; явный атрибут перекрывает).
        let mut config = TableConfig::default();
        let mut columns: Vec<String> = Vec::new();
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
                // Остальные атрибуты игнорируются.
                _ => {}
            }
        }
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
            render::build(handle, &columns)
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

#[cfg(test)]
mod tests {
    //! Unit-тесты Table: дефолты, виртуализация, пустое состояние, пагинация,
    //! парсинг атрибутов, обработка событий и регистрация.

    use super::super::data::model::{Row, TextRow};
    use super::*;
    use light_fw_core::plugins::lookup;
    use light_fw_core::vdom::{Overflow, ScrollInfo};

    /// Создаёт handle с `n` строками (id `r0000`.., 2 клетки).
    fn make_handle(source: &str, n: usize) -> Rc<TableHandle> {
        let rows: Vec<TextRow> = (0..n)
            .map(|i| {
                TextRow::new(
                    format!("r{i:04}"),
                    vec![format!("cell-0-{i}"), format!("cell-1-{i}")],
                )
            })
            .collect();
        TableHandle::new(source, rows)
    }

    /// Рендерит `<table source="t-test">` с `rows` строками и атрибутами,
    /// возвращает корень.
    fn render_with(rows: usize, attrs: &[(&'static str, &str)]) -> VElement {
        // Сильная ссылка на handle должна жить во время render: реестр хранит
        // только `Weak`.
        let _handle = make_handle("t-test", rows);
        let mut raw: Vec<(&'static str, String)> = vec![("source", "t-test".to_string())];
        raw.extend(attrs.iter().map(|(k, v)| (*k, (*v).to_string())));
        let t = Table::new();
        t.render(&raw, &[])
    }

    /// Собирает скроллер из корня (второй ребёнок: заголовок опущен).
    fn scroller_of(root: &VElement) -> &VElement {
        root.children
            .iter()
            .find(|c| c.key.contains("scroller"))
            .expect("скроллер найден")
    }

    /// Собирает количество строк в скроллере (узы вида `Row` с ключом
    /// `row-`).
    fn row_count(scroller: &VElement) -> usize {
        scroller
            .children
            .iter()
            .filter(|c| c.key.contains("row-"))
            .count()
    }

    /// Без атрибутов: режим `virtual`, высота скроллера 300, строки 32px,
    /// буфер 3, page-size 20; скроллер содержит строки.
    #[test]
    fn default_values() {
        let root = render_with(5, &[]);
        let scroller = scroller_of(&root);
        assert_eq!(scroller.style.height, Size::Px(300.0));
        assert_eq!(scroller.style.overflow_y, Overflow::Auto);
        // 5 строк: все отрисованы (меньше видимого числа), спейсеры не нужны.
        assert_eq!(row_count(scroller), 5);
        assert!(
            scroller
                .children
                .iter()
                .all(|c| !c.key.contains("top") && !c.key.contains("bottom"))
        );
        // Нет футера (режим virtual).
        assert!(root.children.iter().all(|c| !c.key.contains("next")));
    }

    /// Виртуализация: 100 строк, viewport 300, row-height 32 → отрисовывается
    /// `visible + 2*buffer` строк, а не все 100.
    #[test]
    fn virtual_mode_renders_subset() {
        let root = render_with(100, &[]);
        let scroller = scroller_of(&root);
        // visible = ceil(300/32) = 10, buffer = 3 → end = 10 + 3 = 13.
        assert_eq!(row_count(scroller), 13, "отрисовано только видимое + буфер");
        // Нижний спейсер занимает место под остальные строки.
        assert!(scroller.children.iter().any(|c| c.key.contains("bottom")));
    }

    /// Пустой список: скроллер содержит «Нет данных».
    #[test]
    fn empty_state() {
        let root = render_with(0, &[]);
        let scroller = scroller_of(&root);
        assert_eq!(scroller.children.len(), 1);
        assert_eq!(scroller.children[0].content(), Some("Нет данных"));
    }

    /// Режим `pages`: рисуется футер с «Стр. 1 из N» и кнопками.
    #[test]
    fn pages_mode_footer() {
        let root = render_with(100, &[("mode", "pages"), ("page-size", "20")]);
        let footer = root
            .children
            .iter()
            .find(|c| c.key.contains("footer"))
            .expect("футер найден");
        let label = footer
            .children
            .iter()
            .find(|c| c.key.contains("label"))
            .expect("футер-лэйбл найден");
        assert_eq!(label.content(), Some("Стр. 1 из 5"));
        assert!(footer.children.iter().any(|c| c.key.contains(":next")));
        assert!(footer.children.iter().any(|c| c.key.contains(":prev")));
    }

    /// Режим `pages`: отрисовываются только строки текущей страницы, без
    /// спейсеров (смещение локально для страницы).
    #[test]
    fn pages_mode_renders_only_current_page_rows() {
        // Сильная ссылка держит handle в реестре (реестр хранит только `Weak`).
        let _handle = make_handle("t-test", 100);
        let raw: Vec<(&'static str, String)> = vec![
            ("source", "t-test".to_string()),
            ("mode", "pages".to_string()),
            ("page-size", "20".to_string()),
        ];
        let t = Table::new();
        let root = t.render(&raw, &[]);
        let scroller = scroller_of(&root);
        assert_eq!(row_count(scroller), 20, "только строки текущей страницы");
        // В режиме `pages` спейсеров нет.
        assert!(
            scroller
                .children
                .iter()
                .all(|c| !c.key.contains("top") && !c.key.contains("bottom"))
        );
        // Все строки первой страницы присутствуют.
        for i in 0..20 {
            let expected = format!("row-r{i:04}");
            assert!(
                scroller
                    .children
                    .iter()
                    .any(|c| c.key.contains(expected.as_str())),
                "строка r{i:04} должна быть видна"
            );
        }
        // Строки следующей страницы отсутствуют.
        assert!(
            scroller
                .children
                .iter()
                .all(|c| !c.key.contains("row-r0020"))
        );
    }

    /// Режим `pages`: ключ скроллера содержит номер страницы
    /// (`scroller-p-<page>`), и после `set_page` отрисовываются строки
    /// новой страницы.
    #[test]
    fn pages_mode_scroller_key_includes_page() {
        let handle = make_handle("t-test", 100);
        let raw: Vec<(&'static str, String)> = vec![
            ("source", "t-test".to_string()),
            ("mode", "pages".to_string()),
            ("page-size", "20".to_string()),
        ];
        let t = Table::new();
        let root = t.render(&raw, &[]);
        assert_eq!(scroller_of(&root).key, "tbl:t-test:scroller-p-0");
        handle.set_page(1);
        let root = t.render(&raw, &[]);
        let scroller = scroller_of(&root);
        assert_eq!(scroller.key, "tbl:t-test:scroller-p-1");
        assert!(
            scroller
                .children
                .iter()
                .any(|c| c.key.contains("row-r0020"))
        );
        assert!(
            scroller
                .children
                .iter()
                .all(|c| !c.key.contains("row-r0019"))
        );
    }

    /// Режим `pages`: без строк — футер «Стр. 0 из 0» и кнопки заблокированы
    /// (одна или нулевая страница).
    #[test]
    fn pages_mode_footer_empty() {
        // Сильная ссылка держит handle в реестре (реестр хранит только `Weak`).
        let _handle = make_handle("t-test", 0);
        let raw: Vec<(&'static str, String)> = vec![
            ("source", "t-test".to_string()),
            ("mode", "pages".to_string()),
        ];
        let t = Table::new();
        let root = t.render(&raw, &[]);
        let footer = root
            .children
            .iter()
            .find(|c| c.key.contains("footer"))
            .expect("футер найден");
        let label = footer
            .children
            .iter()
            .find(|c| c.key.contains("label"))
            .expect("футер-лэйбл найден");
        assert_eq!(label.content(), Some("Стр. 0 из 0"));
        let buttons: Vec<_> = footer
            .children
            .iter()
            .filter(|c| c.key.contains(":next") || c.key.contains(":prev"))
            .collect();
        assert_eq!(buttons.len(), 2, "две кнопки в футере");
        for button in &buttons {
            assert!(
                matches!(button.kind, NodeKind::Button { disabled: true, .. }),
                "кнопки заблокированы, когда страница одна"
            );
        }
    }

    /// Атрибут `columns` строит заголовок с нужным числом клеток.
    #[test]
    fn columns_header() {
        let root = render_with(3, &[("columns", "id, name, city")]);
        let header = root
            .children
            .iter()
            .find(|c| c.key.contains("header"))
            .expect("заголовок найден");
        assert_eq!(header.children.len(), 3);
        assert_eq!(header.children[0].content(), Some("id"));
        assert_eq!(header.children[2].content(), Some("city"));
    }

    /// Атрибуты размеров: `row-height`/`height`/`buffer`/`page-size`.
    #[test]
    fn size_attrs() {
        let root = render_with(
            10,
            &[("height", "400"), ("row-height", "40"), ("buffer", "5")],
        );
        let scroller = scroller_of(&root);
        assert_eq!(scroller.style.height, Size::Px(400.0));
        // Каждая строка имеет высоту row-height (40px).
        let row = scroller
            .children
            .iter()
            .find(|c| c.key.contains("row-"))
            .expect("строка найдена");
        assert_eq!(row.style.height, Size::Px(40.0));
    }

    /// Клик по строке вызывает `on_row_click` с id строки (и по клетке).
    #[test]
    fn click_row_invokes_callback() {
        let handle = make_handle("t-test", 5);
        let clicked = Rc::new(RefCell::new(String::new()));
        let cb = clicked.clone();
        handle.set_on_row_click(move |id| cb.borrow_mut().push_str(id));
        let raw: Vec<(&'static str, String)> = vec![("source", "t-test".to_string())];
        let mut t = Table::new();
        t.render(&raw, &[]);
        let redraw = || {};
        let mut ctx = EventCtx::with_target(&redraw, "tbl:t-test:row-r0003");
        t.on_event(&Event::Click, &mut ctx);
        assert_eq!(*clicked.borrow(), "r0003");

        // Клик по клетке внутри строки тоже даёт id строки.
        let mut ctx = EventCtx::with_target(&redraw, "tbl:t-test:row-r0001:c1");
        t.on_event(&Event::Click, &mut ctx);
        assert_eq!(*clicked.borrow(), "r0003r0001");
    }

    /// Клик по кнопке `next` переходит на следующую страницу (`on_page`).
    #[test]
    fn click_next_page() {
        let handle = make_handle("t-test", 100);
        let page = Rc::new(RefCell::new(usize::MAX));
        let cb = page.clone();
        handle.set_on_page(move |p| *cb.borrow_mut() = p);
        let raw: Vec<(&'static str, String)> = vec![
            ("source", "t-test".to_string()),
            ("mode", "pages".to_string()),
        ];
        let mut t = Table::new();
        t.render(&raw, &[]);
        let redraw = || {};
        let mut ctx = EventCtx::with_target(&redraw, "tbl:t-test:next");
        t.on_event(&Event::Click, &mut ctx);
        assert_eq!(*page.borrow(), 1);
    }

    /// Скролл у дна в режиме `infinite` вызывает `on_load_more` с числом строк.
    #[test]
    fn scroll_infinite_loads_more() {
        let handle = make_handle("t-test", 100);
        let loaded = Rc::new(RefCell::new(usize::MAX));
        let cb = loaded.clone();
        handle.set_on_load_more(move |count| *cb.borrow_mut() = count);
        let raw: Vec<(&'static str, String)> = vec![
            ("source", "t-test".to_string()),
            ("mode", "infinite".to_string()),
        ];
        let mut t = Table::new();
        t.render(&raw, &[]);
        // 100 строк * 32px = 3200px; viewport 300 → max_scroll = 2900.
        let info = ScrollInfo {
            x: 0.0,
            y: 2900.0,
            max_x: 0.0,
            max_y: 2900.0,
        };
        let redraw = || {};
        let mut ctx = EventCtx::with_target(&redraw, "tbl:t-test:scroller");
        t.on_event(&Event::Scroll(info), &mut ctx);
        assert_eq!(
            *loaded.borrow(),
            100,
            "on_load_more получил текущее количество строк"
        );
    }

    /// Скролл вверху — `on_load_more` не вызывается.
    #[test]
    fn scroll_top_no_load_more() {
        let handle = make_handle("t-test", 100);
        let loaded = Rc::new(RefCell::new(usize::MAX));
        let cb = loaded.clone();
        handle.set_on_load_more(move |count| *cb.borrow_mut() = count);
        let raw: Vec<(&'static str, String)> = vec![
            ("source", "t-test".to_string()),
            ("mode", "infinite".to_string()),
        ];
        let mut t = Table::new();
        t.render(&raw, &[]);
        let info = ScrollInfo {
            x: 0.0,
            y: 0.0,
            max_x: 0.0,
            max_y: 2900.0,
        };
        let redraw = || {};
        let mut ctx = EventCtx::with_target(&redraw, "tbl:t-test:scroller");
        t.on_event(&Event::Scroll(info), &mut ctx);
        assert_eq!(
            *loaded.borrow(),
            usize::MAX,
            "вверху on_load_more не вызывается"
        );
    }

    /// D2: `page_size = 0` не приводит к панике — инвариант `page_size >= 1`
    /// обеспечивается в `set_config`, а в местах деления есть защитное
    /// `.max(1)`.
    #[test]
    fn zero_page_size_is_safe() {
        let handle = make_handle("t-test", 100);
        let config = TableConfig {
            mode: TableMode::Pages,
            page_size: 0,
            ..Default::default()
        };
        handle.set_config(config);
        assert_eq!(
            handle.config().page_size,
            1,
            "set_config клампит page_size в 1"
        );
        // Деление на ноль не должно произойти.
        handle.set_page(1);
        assert_eq!(handle.current_page(), 1);
        handle.set_rows(
            (0..10)
                .map(|i| TextRow::new(format!("r{i:04}"), vec!["a".to_string()]))
                .collect::<Vec<TextRow>>(),
        );
        // Рендер страниц и футера без паники.
        let raw: Vec<(&'static str, String)> = vec![
            ("source", "t-test".to_string()),
            ("mode", "pages".to_string()),
            ("page-size", "1".to_string()),
        ];
        let t = Table::new();
        let root = t.render(&raw, &[]);
        let footer = root
            .children
            .iter()
            .find(|c| c.key.contains("footer"))
            .expect("футер найден");
        let label = footer
            .children
            .iter()
            .find(|c| c.key.contains("label"))
            .expect("футер-лэйбл найден");
        // 10 строк, page_size=1 → 10 страниц, страница 1 → «Стр. 2 из 10».
        assert_eq!(label.content(), Some("Стр. 2 из 10"));
    }

    /// D3: после `set_rows` (например, фильтра) смещение прокрутки клампится
    /// к новому содержимому, а не сбрасывается — окно остаётся видимым.
    #[test]
    fn virtual_set_rows_clamps_scroll_window() {
        // 10000 строк, как в examples/data-table (id r0001..r10000, city-XX).
        let rows: Vec<TextRow> = (1..=10_000)
            .map(|i| {
                let id = format!("r{:04}", i);
                let city = format!("city-{:02}", (i % 20) + 1);
                TextRow::new(id, vec![format!("User {:04}", i), city, "1".to_string()])
            })
            .collect();
        // Фильтр "city-07" → 500 строк (r0006, r0026, ..., r9996).
        let filtered: Vec<TextRow> = rows
            .iter()
            .filter(|row| row.cells().iter().any(|c| c.contains("city-07")))
            .cloned()
            .collect();
        assert_eq!(filtered.len(), 500);
        let handle = TableHandle::new("t-clamp", rows);
        // Прокрутка до конца полной таблицы: 10000 * 32 - 300 = 319700.
        handle.set_scroll_offset(319_700.0);
        handle.set_rows(filtered);

        let raw: Vec<(&'static str, String)> = vec![("source", "t-clamp".to_string())];
        let t = Table::new();
        let root = t.render(&raw, &[]);
        let scroller = scroller_of(&root);
        // После клампинга: first_visible = 490, visible = 10, buffer = 3 →
        // 487..500 → 13 строк (без клампинга было бы 3).
        assert_eq!(
            row_count(scroller),
            13,
            "после фильтра отрисовано 13 строк, а не 3"
        );
        // Верхний спейсер = render_start * row_height = 487 * 32.
        let top = scroller
            .children
            .iter()
            .find(|c| c.key.contains("top"))
            .expect("верхний спейсер найден");
        assert_eq!(top.style.height, Size::Px(487.0_f32 * 32.0));
        // Последний видимый ряд (r9986) присутствует в скроллере.
        assert!(
            scroller
                .children
                .iter()
                .any(|c| c.key.contains("row-r9986")),
            "r9986 должна быть видна после фильтра + клампинга"
        );
    }

    /// Тег зарегистрирован в distributed-slice.
    #[test]
    fn table_registered_in_distributed_slice() {
        let Some(factory) = lookup("table") else {
            panic!("фабрика 'table' не найдена в REGISTERED_COMPONENTS");
        };
        assert_eq!(factory.tag, "table");
        assert_eq!(factory.crate_name, "light-fw-ui");
        assert_eq!(factory.provides, &["table"]);
        assert_eq!(factory.core_version_req, "^0.22");
    }
}
