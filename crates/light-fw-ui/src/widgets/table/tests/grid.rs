//! Grid-логика Table: атрибут `column-spans` (12-колонковая сетка),
//! заголовок, размеры.

use super::super::super::data::model::TextRow;
use super::*;
use light_fw_core::layout::{Layout, TextMetrics};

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
