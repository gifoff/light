//! Unit-тесты Table: дефолты, виртуализация, пустое состояние, пагинация,
//! парсинг атрибутов, обработка событий и регистрация.

use super::super::data::model::TextRow;
use super::*;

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

mod core;
mod grid;
mod slots;
mod theme;
