//! Тема Table: цвета, высоты, отступы (константы из `data::theme`).

use super::super::super::data::theme;
use super::*;
use light_fw_core::vdom::{Align, Edges};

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
