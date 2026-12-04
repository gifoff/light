//! Тесты матчинга селекторов и каскада (публичный API).

use light_css::{
    CssValue, Declaration, ElementView, Length, Property, Rule, Selector, StylePatch, Stylesheet,
    cascade, cascade_patch, parse,
};

fn view<'a>(tag: &'a str, id: Option<&'a str>, class: Option<&'a str>) -> ElementView<'a> {
    ElementView { tag, id, class }
}

fn selector(input: &str) -> Selector {
    parse(&format!("{input} {{ color: #000 }}")).unwrap().rules[0].selectors[0].clone()
}

// ---------------------------------------------------------------------------
// Матчинг составных селекторов
// ---------------------------------------------------------------------------

#[test]
fn matching_tag_case_insensitive() {
    assert!(selector("div").matches(&view("div", None, None), &[]));
    assert!(selector("DIV").matches(&view("div", None, None), &[]));
    assert!(!selector("span").matches(&view("div", None, None), &[]));
}

#[test]
fn matching_class_case_sensitive() {
    assert!(selector(".card").matches(&view("div", None, Some("card primary")), &[]));
    assert!(!selector(".Card").matches(&view("div", None, Some("card primary")), &[]));
}

#[test]
fn matching_id_case_sensitive() {
    assert!(selector("#main").matches(&view("div", Some("main"), None), &[]));
    assert!(!selector("#Main").matches(&view("div", Some("main"), None), &[]));
}

#[test]
fn matching_compound() {
    assert!(
        selector("div.card#main").matches(&view("div", Some("main"), Some("card primary")), &[])
    );
    assert!(
        !selector("div.card.missing")
            .matches(&view("div", Some("main"), Some("card primary")), &[])
    );
}

#[test]
fn matching_universal() {
    assert!(selector("*").matches(&view("div", None, None), &[]));
    assert!(selector("*.card").matches(&view("div", None, Some("card")), &[]));
}

// ---------------------------------------------------------------------------
// Матчинг комбинаторов
// ---------------------------------------------------------------------------

#[test]
fn matching_combinators() {
    let ancestors = vec![
        view("div", Some("root"), None),
        view("section", None, Some("wrap")),
        view("div", None, Some("inner")),
    ];
    let element = view("a", None, None);

    assert!(selector("div a").matches(&element, &ancestors));
    assert!(selector("section a").matches(&element, &ancestors));
    assert!(!selector("p a").matches(&element, &ancestors));
    assert!(selector("div > a").matches(&element, &ancestors));
    assert!(!selector("section > a").matches(&element, &ancestors));
    assert!(selector("section > div a").matches(&element, &ancestors));
    assert!(selector("div div a").matches(&element, &ancestors));
}

// ---------------------------------------------------------------------------
// Backtracking: ближайший предок не всегда подходит
// ---------------------------------------------------------------------------

#[test]
fn matching_backtracking() {
    let ancestors = vec![
        view("div", Some("root"), None),
        view("div", None, Some("mid")),
        view("span", None, Some("x")),
        view("div", None, Some("leaf")),
    ];
    let element = view("a", None, None);

    // Ближайший предок div.leaf не подходит (div#root не его родитель),
    // но div.mid — ребёнок div#root.
    assert!(selector("div > div a").matches(&element, &ancestors));
    assert!(selector("div > span a").matches(&element, &ancestors));
}

// ---------------------------------------------------------------------------
// Каскад
// ---------------------------------------------------------------------------

#[test]
fn cascade_specificity() {
    let sheet =
        parse("div { color: #111111 } .card { color: #222222 } #main { color: #333333 }").unwrap();
    let (patch, errors) = cascade_patch(&sheet, &view("div", Some("main"), Some("card")), &[]);
    assert!(errors.is_empty());
    assert_eq!(patch.font_color, Some(0x333333FF));
}

#[test]
fn cascade_later_rule_wins() {
    let sheet = parse("div { width: 1px } div { width: 2px }").unwrap();
    let (patch, errors) = cascade_patch(&sheet, &view("div", None, None), &[]);
    assert!(errors.is_empty());
    assert_eq!(patch.width, Some(Length::Px(2.0)));
}

#[test]
fn cascade_important_beats_specificity() {
    let sheet = parse("#main { width: 1px } div { width: 2px !important }").unwrap();
    let element = view("div", Some("main"), None);
    let (patch, errors) = cascade_patch(&sheet, &element, &[]);
    assert!(errors.is_empty());
    assert_eq!(patch.width, Some(Length::Px(2.0)));

    // В результате `cascade` последним идёт important-декларация.
    let matched = cascade(&sheet, &element, &[]);
    assert_eq!(matched.len(), 2);
    assert!(!matched.first().unwrap().declaration.important);
    assert!(matched.last().unwrap().declaration.important);
}

#[test]
fn cascade_class_order() {
    let sheet = parse(".a { color: #111111 } .b { color: #222222 }").unwrap();
    let (patch, errors) = cascade_patch(&sheet, &view("span", None, Some("a b")), &[]);
    assert!(errors.is_empty());
    assert_eq!(patch.font_color, Some(0x222222FF));
}

#[test]
fn cascade_multi_selector_added_once() {
    let sheet = parse("h1, .title { width: 1px }").unwrap();
    let (patch, errors) = cascade_patch(&sheet, &view("span", None, Some("title")), &[]);
    assert!(errors.is_empty());
    assert_eq!(patch.width, Some(Length::Px(1.0)));
}

#[test]
fn cascade_no_match_empty_patch() {
    let sheet = parse("span { width: 1px }").unwrap();
    let (patch, errors) = cascade_patch(&sheet, &view("div", None, None), &[]);
    assert_eq!(patch, StylePatch::default());
    assert!(errors.is_empty());
}

#[test]
fn cascade_empty_stylesheet() {
    let sheet = parse("").unwrap();
    let matched = cascade(&sheet, &view("div", None, None), &[]);
    assert!(matched.is_empty());
    let (patch, errors) = cascade_patch(&sheet, &view("div", None, None), &[]);
    assert_eq!(patch, StylePatch::default());
    assert!(errors.is_empty());
}

#[test]
fn cascade_patch_collects_errors() {
    // Вручную собранный stylesheet с невалидным значением `flex-grow`.
    let sheet = Stylesheet {
        rules: vec![Rule {
            selectors: vec![selector("div")],
            declarations: vec![Declaration {
                property: Property::FlexGrow,
                value: CssValue::Number(-1.0),
                important: false,
            }],
            order: 0,
        }],
    };
    let (patch, errors) = cascade_patch(&sheet, &view("div", None, None), &[]);
    assert_eq!(patch.flex_grow, None);
    assert_eq!(errors.len(), 1);
}

// ---------------------------------------------------------------------------
// Регрессия: матчинг должен быть линейным, а не экспоненциальным (backtracking)
// ---------------------------------------------------------------------------

#[test]
fn matching_exponential_case_terminates() {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let css = format!("span {} a {{ color: #000 }}", "div ".repeat(12));
        let sel = parse(&css).unwrap().rules[0].selectors[0].clone();
        let tags = vec!["div"; 40];
        let ancestors: Vec<ElementView<'_>> = tags
            .iter()
            .map(|tag| ElementView {
                tag,
                id: None,
                class: None,
            })
            .collect();
        let element = ElementView {
            tag: "a",
            id: None,
            class: None,
        };
        let _ = tx.send(sel.matches(&element, &ancestors));
    });
    let got = rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("selector matching must not be exponential");
    assert!(!got);
}

#[test]
fn matching_exponential_case_matches() {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let css = format!("span {} a {{ color: #000 }}", "div ".repeat(12));
        let sel = parse(&css).unwrap().rules[0].selectors[0].clone();
        let tags = std::iter::once("span").chain(std::iter::repeat_n("div", 40));
        let ancestors: Vec<ElementView<'_>> = tags
            .map(|tag| ElementView {
                tag,
                id: None,
                class: None,
            })
            .collect();
        let element = ElementView {
            tag: "a",
            id: None,
            class: None,
        };
        let _ = tx.send(sel.matches(&element, &ancestors));
    });
    let got = rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("selector matching must not be exponential");
    assert!(got);
}
