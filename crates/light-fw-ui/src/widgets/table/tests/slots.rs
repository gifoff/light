//! Слоты и пагинация Table: `slot="header"`/`slot="footer"`, `pagination`,
//! видимость контейнеров, события.

use super::*;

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
