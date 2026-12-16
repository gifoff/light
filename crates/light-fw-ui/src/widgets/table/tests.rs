//! Unit-тесты Table: дефолты, виртуализация, пустое состояние, пагинация,
//! парсинг атрибутов, обработка событий и регистрация.

use super::super::data::model::{Row, TextRow};
use super::super::data::theme;
use super::*;
use light_fw_core::layout::{Layout, TextMetrics};
use light_fw_core::plugins::lookup;
use light_fw_core::vdom::{Align, Edges, Overflow, ScrollInfo};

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

/// Рендерит `<table source="t-test">` с `rows` строками, атрибутами и
/// детьми (слотами), возвращает корень.
fn render_with_children(
    rows: usize,
    attrs: &[(&'static str, &str)],
    children: &[VElement],
) -> VElement {
    // Сильная ссылка на handle должна жить во время render: реестр хранит
    // только `Weak`.
    let _handle = make_handle("t-test", rows);
    let mut raw: Vec<(&'static str, String)> = vec![("source", "t-test".to_string())];
    raw.extend(attrs.iter().map(|(k, v)| (*k, (*v).to_string())));
    let t = Table::new();
    t.render(&raw, children)
}

/// Строит ребёнка-слот: `Column`-контейнер с ключом, атрибутами и
/// текстовым ребёнком (эмулирует `<div>`/`<span>` в шаблоне).
fn make_slot_child(key: &str, attrs: &[(&'static str, &str)], text: &str) -> VElement {
    let mut el = VElement::container(intern_key(key), NodeKind::Column, Vec::new());
    for (name, value) in attrs {
        el.attrs.push((intern_key(name), value.to_string()));
    }
    el.children.push(VElement::leaf(
        intern_key(&format!("{key}:text")),
        NodeKind::Text {
            content: text.to_string(),
        },
    ));
    el
}

/// Рекурсивно ищет узел по ключу в дереве.
fn find_key<'a>(root: &'a VElement, key: &str) -> Option<&'a VElement> {
    if root.key == key {
        return Some(root);
    }
    root.children.iter().find_map(|c| find_key(c, key))
}

/// Собирает скроллер из `body`-колонки (body всегда рисуется, скроллер —
/// её ребёнок).
fn scroller_of(root: &VElement) -> &VElement {
    let body = root
        .children
        .iter()
        .find(|c| c.key.contains(":body"))
        .expect("body-колонка найдена");
    body.children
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

/// Пустой список: скроллер содержит `Column` `:empty` (ширина 100%,
/// padding 16, по центру) с текстом `:empty:text` «Нет данных».
#[test]
fn empty_state() {
    let root = render_with(0, &[]);
    let scroller = scroller_of(&root);
    assert_eq!(scroller.children.len(), 1);
    let empty = &scroller.children[0];
    assert!(empty.key.contains(":empty"));
    assert_eq!(empty.style.width, Size::Percent(100.0));
    assert_eq!(empty.style.padding, Edges::all(16.0));
    assert_eq!(empty.style.align_items, Align::Center);
    assert_eq!(empty.children.len(), 1);
    assert_eq!(empty.children[0].content(), Some("Нет данных"));
    assert_eq!(empty.children[0].style.font_color, Some(0x64748BFF));
}

/// Пустой список в режиме `pages`: то же пустое состояние в скроллере.
#[test]
fn empty_state_pages() {
    let root = render_with(0, &[("mode", "pages")]);
    let scroller = scroller_of(&root);
    assert_eq!(scroller.children.len(), 1);
    let empty = &scroller.children[0];
    assert!(empty.key.contains(":empty"));
    assert_eq!(empty.children.len(), 1);
    assert_eq!(empty.children[0].content(), Some("Нет данных"));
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
    // Пагинация — `Row` `:pagination` внутри футера; лэйбл и кнопки — в ней.
    let pagination = footer
        .children
        .iter()
        .find(|c| c.key.contains("pagination"))
        .expect("строка пагинации найдена");
    let label = pagination
        .children
        .iter()
        .find(|c| c.key.contains("label"))
        .expect("футер-лэйбл найден");
    assert_eq!(label.content(), Some("Стр. 1 из 5"));
    assert!(pagination.children.iter().any(|c| c.key.contains(":next")));
    assert!(pagination.children.iter().any(|c| c.key.contains(":prev")));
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
    let pagination = footer
        .children
        .iter()
        .find(|c| c.key.contains("pagination"))
        .expect("строка пагинации найдена");
    let label = pagination
        .children
        .iter()
        .find(|c| c.key.contains("label"))
        .expect("футер-лэйбл найден");
    assert_eq!(label.content(), Some("Стр. 0 из 0"));
    let buttons: Vec<_> = pagination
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
///
/// Заголовок — `Column`, внутри него заголовочная строка (`header-row`) с
/// клетками (см. B-UI-1: сетка колонок).
#[test]
fn columns_header() {
    let root = render_with(3, &[("columns", "id, name, city")]);
    let header = root
        .children
        .iter()
        .find(|c| c.key.contains("header"))
        .expect("заголовок найден");
    // Заголовок — Column; его единственный ребёнок — заголовочная строка.
    assert_eq!(header.children.len(), 1);
    let header_row = &header.children[0];
    assert!(header_row.key.contains("header-row"));
    assert_eq!(header_row.children.len(), 3);
    assert_eq!(header_row.children[0].content(), Some("id"));
    assert_eq!(header_row.children[2].content(), Some("city"));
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
    let pagination = footer
        .children
        .iter()
        .find(|c| c.key.contains("pagination"))
        .expect("строка пагинации найдена");
    let label = pagination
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

/// Заглушка метрик текста: 8px на символ, высота строки 16px.
struct StubMetrics;

impl TextMetrics for StubMetrics {
    fn measure(&self, text: &str, _size: f32) -> (f32, f32) {
        (text.chars().count() as f32 * 8.0, 16.0)
    }
}

/// Создаёт handle с `n` строками (id `r0000`.., 4 клетки: id, name, city,
/// amount) — как в `examples/data-table`.
fn make_handle_4col(source: &str, n: usize) -> Rc<TableHandle> {
    let rows: Vec<TextRow> = (0..n)
        .map(|i| {
            TextRow::new(
                format!("r{i:04}"),
                vec![
                    format!("r{i:04}"),
                    format!("User {i:04}"),
                    format!("city-{:02}", (i % 20) + 1),
                    format!("{}", (i * 37) % 1000),
                ],
            )
        })
        .collect();
    TableHandle::new(source, rows)
}

/// B-UI-1: атрибут `column-spans` выстраивает ячейки по 12-колонковой сетке:
/// геометрия заголовка и строк совпадает по x и w, а ширина каждой колонки
/// пропорциональна весу (`2,4,4,2` → w(c1)/w(c0) ≈ 2.0).
#[test]
fn column_spans_grid_geometry() {
    // Сильная ссылка держит handle в реестре (реестр хранит только `Weak`).
    let _handle = make_handle_4col("t-test", 3);
    let raw: Vec<(&'static str, String)> = vec![
        ("source", "t-test".to_string()),
        ("columns", "id, name, city, amount".to_string()),
        ("column-spans", "2,4,4,2".to_string()),
    ];
    let t = Table::new();
    let root = t.render(&raw, &[]);
    let window = VElement::container("window", NodeKind::Window, vec![root]);
    let layout = Layout::build(&window, (480.0, 320.0), &StubMetrics);

    // Структура: `header` — Column, внутри него `header-row` (Row) с клетками.
    assert!(
        layout.rect_of("tbl:t-test:header").is_some(),
        "header отсутствует"
    );
    assert!(
        layout.rect_of("tbl:t-test:header-row").is_some(),
        "header-row отсутствует"
    );

    // Клетки заголовка и первой строки присутствуют.
    for i in 0..4 {
        assert!(
            layout
                .rect_of(&format!("tbl:t-test:header:c{}", i))
                .is_some(),
            "header c{} отсутствует",
            i
        );
        assert!(
            layout
                .rect_of(&format!("tbl:t-test:row-r0000:c{}", i))
                .is_some(),
            "row c{} отсутствует",
            i
        );
    }

    // Геометрия: заголовок и строка совпадают по x и w (±0.5px).
    for i in 0..4 {
        let h = layout
            .rect_of(&format!("tbl:t-test:header:c{}", i))
            .unwrap();
        let r = layout
            .rect_of(&format!("tbl:t-test:row-r0000:c{}", i))
            .unwrap();
        assert!(
            (h.x - r.x).abs() <= 0.5,
            "cell c{} x mismatch: {} vs {}",
            i,
            h.x,
            r.x
        );
        assert!(
            (h.w - r.w).abs() <= 0.5,
            "cell c{} w mismatch: {} vs {}",
            i,
            h.w,
            r.w
        );
    }

    // Пропорция: w(c1)/w(c0) ≈ 4/2 = 2.0 (±0.02).
    let c0 = layout.rect_of("tbl:t-test:header:c0").unwrap();
    let c1 = layout.rect_of("tbl:t-test:header:c1").unwrap();
    let ratio = c1.w / c0.w;
    assert!(
        (ratio - 2.0).abs() <= 0.02,
        "ratio w(c1)/w(c0) = {}, ожидалось ~2.0",
        ratio
    );
}

/// Парсинг `column-spans`: ровно `column_count` положительных целых;
/// несовпадение количества, мусор или нули → равные веса `1`.
#[test]
fn column_spans_parse_fallback() {
    assert_eq!(parse_column_spans("2,4,4,2", 4), vec![2.0, 4.0, 4.0, 2.0]);
    assert_eq!(
        parse_column_spans("2, 4 , 4 , 2", 4),
        vec![2.0, 4.0, 4.0, 2.0],
        "пробелы допустимы"
    );
    // Сумма весов не обязана быть 12.
    assert_eq!(
        parse_column_spans("1,1,1,1,1,1,1,1,1,1,1,1", 12),
        vec![1.0; 12]
    );
    assert_eq!(parse_column_spans("3,3,3,3", 4), vec![3.0, 3.0, 3.0, 3.0]);
    // Несоответствие количества.
    assert_eq!(parse_column_spans("2,4,4", 4), vec![1.0; 4]);
    assert_eq!(parse_column_spans("2,4,4,2,2", 4), vec![1.0; 4]);
    // Мусор.
    assert_eq!(parse_column_spans("a,4,4,2", 4), vec![1.0; 4]);
    assert_eq!(parse_column_spans("2,4,4,", 4), vec![1.0; 4]);
    assert_eq!(parse_column_spans("2,4,4,2", 0), Vec::<f32>::new());
    // Ноль — не положительное целое.
    assert_eq!(parse_column_spans("2,0,4,2", 4), vec![1.0; 4]);
    // Нецелое — не целое.
    assert_eq!(parse_column_spans("2.5,4,4,2", 4), vec![1.0; 4]);
    // Пустая строка.
    assert_eq!(parse_column_spans("", 4), vec![1.0; 4]);
}

/// Без `column-spans` веса равны: клетки делят ширину поровну, заголовок и
/// строки совпадают по x и w.
#[test]
fn column_spans_default_equal_weights() {
    let _handle = make_handle_4col("t-test", 2);
    let raw: Vec<(&'static str, String)> = vec![
        ("source", "t-test".to_string()),
        ("columns", "id, name, city, amount".to_string()),
    ];
    let t = Table::new();
    let root = t.render(&raw, &[]);
    let window = VElement::container("window", NodeKind::Window, vec![root]);
    let layout = Layout::build(&window, (480.0, 320.0), &StubMetrics);

    let c0 = layout.rect_of("tbl:t-test:header:c0").unwrap();
    let c1 = layout.rect_of("tbl:t-test:header:c1").unwrap();
    let c2 = layout.rect_of("tbl:t-test:header:c2").unwrap();
    let c3 = layout.rect_of("tbl:t-test:header:c3").unwrap();
    assert!(
        (c0.w - c1.w).abs() <= 0.5 && (c1.w - c2.w).abs() <= 0.5 && (c2.w - c3.w).abs() <= 0.5,
        "равные веса: c0={:.1} c1={:.1} c2={:.1} c3={:.1}",
        c0.w,
        c1.w,
        c2.w,
        c3.w
    );
    let r0 = layout.rect_of("tbl:t-test:row-r0000:c0").unwrap();
    assert!((c0.x - r0.x).abs() <= 0.5 && (c0.w - r0.w).abs() <= 0.5);
}

/// B-UI-2: слоты — только прямые дети `<table>` с `slot="header"`/
/// `slot="footer"`; неизвестные слоты и дети без слота не рендерятся.
/// Дети слотов клонируются: ключи и атрибуты сохраняются.
#[test]
fn slots_header_footer() {
    let header_slot = make_slot_child(
        "slot-header",
        &[("slot", "header"), ("aria-label", "slot-h")],
        "header-slot",
    );
    let footer_slot = make_slot_child(
        "slot-footer",
        &[("slot", "footer"), ("aria-label", "slot-f")],
        "footer-slot",
    );
    let no_slot = make_slot_child("no-slot", &[], "no-slot");
    let unknown_slot = make_slot_child("unknown-slot", &[("slot", "body")], "unknown-slot");

    let root = render_with_children(
        1,
        &[("columns", "id,name")],
        &[header_slot, footer_slot, no_slot, unknown_slot],
    );

    // Заголовок: слотовые дети ДО header-row, ключи и атрибуты сохранены.
    let header = root
        .children
        .iter()
        .find(|c| c.key.contains(":header"))
        .expect("заголовок найден");
    assert_eq!(header.children.len(), 2, "слот-дети + header-row");
    assert_eq!(header.children[0].key, "slot-header");
    assert_eq!(header.children[0].attr("aria-label"), Some("slot-h"));
    assert!(header.children[1].key.contains("header-row"));

    // Футер (режим virtual — без пагинации): только слотовые дети.
    let footer = root
        .children
        .iter()
        .find(|c| c.key.contains(":footer"))
        .expect("футер найден");
    assert_eq!(footer.children.len(), 1);
    assert_eq!(footer.children[0].key, "slot-footer");
    assert_eq!(footer.children[0].attr("aria-label"), Some("slot-f"));

    // Дети без слота и с неизвестным слотом не отрисованы.
    assert!(find_key(&root, "no-slot").is_none());
    assert!(find_key(&root, "unknown-slot").is_none());
}

/// B-UI-2: `pagination="header"` — строка пагинации внутри заголовка
/// (после header-row), футера нет.
#[test]
fn pagination_header() {
    let root = render_with(
        100,
        &[
            ("mode", "pages"),
            ("pagination", "header"),
            ("columns", "id,name"),
        ],
    );
    let header = root
        .children
        .iter()
        .find(|c| c.key.contains(":header"))
        .expect("заголовок найден");
    // Порядок: header-row, затем пагинация.
    assert!(header.children.iter().any(|c| c.key.contains("header-row")));
    let pagination = header
        .children
        .iter()
        .find(|c| c.key.contains("pagination"))
        .expect("пагинация в заголовке найдена");
    let label = pagination
        .children
        .iter()
        .find(|c| c.key.contains("label"))
        .expect("лэйбл найден");
    assert_eq!(label.content(), Some("Стр. 1 из 5"));
    assert!(root.children.iter().all(|c| !c.key.contains(":footer")));
}

/// B-UI-2: `pagination="none"` — строки пагинации нет вовсе, футера нет.
#[test]
fn pagination_none() {
    let root = render_with(100, &[("mode", "pages"), ("pagination", "none")]);
    assert!(root.children.iter().all(|c| !c.key.contains("pagination")));
    assert!(root.children.iter().all(|c| !c.key.contains(":footer")));
    // body всегда рисуется.
    assert!(root.children.iter().any(|c| c.key.contains(":body")));
}

/// B-UI-2: неизвестное значение `pagination` — дефолт `footer`.
#[test]
fn pagination_unknown_defaults_to_footer() {
    let root = render_with(100, &[("mode", "pages"), ("pagination", "bogus")]);
    let footer = root
        .children
        .iter()
        .find(|c| c.key.contains("footer"))
        .expect("футер найден");
    assert!(footer.children.iter().any(|c| c.key.contains("pagination")));
}

/// B-UI-2: видимость контейнеров: header — если columns, header-слот или
/// пагинация в заголовке; footer — если footer-слот или пагинация в футере;
/// body — всегда.
#[test]
fn container_visibility() {
    // Без columns/слотов в режиме virtual: ни заголовка, ни футера; body есть.
    let root = render_with(5, &[]);
    assert!(root.children.iter().all(|c| !c.key.contains(":header")));
    assert!(root.children.iter().all(|c| !c.key.contains(":footer")));
    assert!(root.children.iter().any(|c| c.key.contains(":body")));

    // Только header-слот: заголовок есть, header-row нет, футера нет.
    let root = render_with_children(
        5,
        &[],
        &[make_slot_child("slot-h", &[("slot", "header")], "h")],
    );
    let header = root
        .children
        .iter()
        .find(|c| c.key.contains(":header"))
        .expect("заголовок найден");
    assert!(
        header
            .children
            .iter()
            .all(|c| !c.key.contains("header-row"))
    );
    assert!(root.children.iter().all(|c| !c.key.contains(":footer")));

    // Только footer-слот: футер есть, пагинации нет, заголовка нет.
    let root = render_with_children(
        5,
        &[],
        &[make_slot_child("slot-f", &[("slot", "footer")], "f")],
    );
    let footer = root
        .children
        .iter()
        .find(|c| c.key.contains(":footer"))
        .expect("футер найден");
    assert!(
        footer
            .children
            .iter()
            .all(|c| !c.key.contains("pagination"))
    );
    assert!(root.children.iter().all(|c| !c.key.contains(":header")));
}

/// B-UI-2: `on_event` игнорирует цели, которые не строки и не prev/next
/// (например, дети слотов).
#[test]
fn on_event_ignores_slot_targets() {
    let handle = make_handle("t-test", 5);
    let clicked = Rc::new(RefCell::new(String::new()));
    let cb = clicked.clone();
    handle.set_on_row_click(move |id| cb.borrow_mut().push_str(id));
    let raw: Vec<(&'static str, String)> = vec![("source", "t-test".to_string())];
    let mut t = Table::new();
    t.render(
        &raw,
        &[make_slot_child("slot-h", &[("slot", "header")], "h")],
    );
    let redraw = || {};
    let mut ctx = EventCtx::with_target(&redraw, "slot-h");
    t.on_event(&Event::Click, &mut ctx);
    assert_eq!(
        *clicked.borrow(),
        "",
        "клик по слотовому ребёнку не вызывает колбэк"
    );
}

/// B-UI-3: тема — корень: ширина 100%, фон ROW_BG, рамка 1px BORDER.
#[test]
fn table_root_theme() {
    let root = render_with(5, &[]);
    assert_eq!(root.style.width, Size::Percent(100.0));
    assert_eq!(root.style.background, Some(theme::ROW_BG));
    assert_eq!(root.style.border_size, 1.0);
    assert_eq!(root.style.border_color, Some(theme::BORDER));
}

/// B-UI-3: тема — заголовочная строка: фон HEADER_BG, высота HEADER_HEIGHT,
/// клетки — отступ CELL_PAD, шрифт FONT_SIZE, цвет TEXT.
#[test]
fn table_header_row_theme() {
    let root = render_with(5, &[("columns", "id,name")]);
    let header = root
        .children
        .iter()
        .find(|c| c.key.contains(":header"))
        .expect("заголовок найден");
    let header_row = header
        .children
        .iter()
        .find(|c| c.key.contains("header-row"))
        .expect("header-row найден");
    assert_eq!(header_row.style.height, Size::Px(theme::HEADER_HEIGHT));
    assert_eq!(header_row.style.background, Some(theme::HEADER_BG));
    let cell = &header_row.children[0];
    assert_eq!(cell.style.padding, Edges::all(theme::CELL_PAD));
    assert_eq!(cell.style.font_size, Some(theme::FONT_SIZE));
    assert_eq!(cell.style.font_color, Some(theme::TEXT));
}

/// B-UI-3: тема — строки зебраны по индексу рендера (ROW_BG / ROW_ALT_BG).
#[test]
fn table_rows_zebra() {
    let root = render_with(5, &[]);
    let scroller = scroller_of(&root);
    let rows: Vec<_> = scroller
        .children
        .iter()
        .filter(|c| c.key.contains("row-"))
        .collect();
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0].style.background, Some(theme::ROW_BG));
    assert_eq!(rows[1].style.background, Some(theme::ROW_ALT_BG));
    assert_eq!(rows[2].style.background, Some(theme::ROW_BG));
}

/// B-UI-3: тема — клетки строк: отступ CELL_PAD, шрифт FONT_SIZE, цвет
/// TEXT_MUTED.
#[test]
fn table_cells_theme() {
    let root = render_with(5, &[]);
    let scroller = scroller_of(&root);
    let row = scroller
        .children
        .iter()
        .find(|c| c.key.contains("row-"))
        .expect("строка найдена");
    let cell = &row.children[0];
    assert_eq!(cell.style.padding, Edges::all(theme::CELL_PAD));
    assert_eq!(cell.style.font_size, Some(theme::FONT_SIZE));
    assert_eq!(cell.style.font_color, Some(theme::TEXT_MUTED));
}

/// B-UI-3: тема — строка пагинации: высота HEADER_HEIGHT, отступ CELL_PAD,
/// по центру, фон FOOTER_BG, лэйбл FONT_SIZE.
#[test]
fn table_pagination_row_theme() {
    let root = render_with(100, &[("mode", "pages"), ("columns", "id,name")]);
    let footer = root
        .children
        .iter()
        .find(|c| c.key.contains(":footer"))
        .expect("футер найден");
    let pagination = footer
        .children
        .iter()
        .find(|c| c.key.contains("pagination"))
        .expect("пагинация найдена");
    assert_eq!(pagination.style.height, Size::Px(theme::HEADER_HEIGHT));
    assert_eq!(pagination.style.padding, Edges::all(theme::CELL_PAD));
    assert_eq!(pagination.style.align_items, Align::Center);
    assert_eq!(pagination.style.background, Some(theme::FOOTER_BG));
    let label = pagination
        .children
        .iter()
        .find(|c| c.key.contains("label"))
        .expect("лэйбл найден");
    assert_eq!(label.style.font_size, Some(theme::FONT_SIZE));
}

/// B-UI-3: тема — футер: фон FOOTER_BG, ширина 100%.
#[test]
fn table_footer_theme() {
    let root = render_with(100, &[("mode", "pages"), ("columns", "id,name")]);
    let footer = root
        .children
        .iter()
        .find(|c| c.key.contains(":footer"))
        .expect("футер найден");
    assert_eq!(footer.style.width, Size::Percent(100.0));
    assert_eq!(footer.style.background, Some(theme::FOOTER_BG));
}
