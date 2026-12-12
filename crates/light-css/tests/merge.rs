//! Тесты слияния stylesheet'ов (`Stylesheet::append`).

use light_css::{ElementView, Length, cascade_patch, parse};

fn view<'a>(tag: &'a str, id: Option<&'a str>, class: Option<&'a str>) -> ElementView<'a> {
    ElementView { tag, id, class }
}

#[test]
fn append_empty_is_noop() {
    let mut sheet = parse("div { color: #111 } span { color: #222 }").unwrap();
    let rules_before = sheet.rules.clone();
    sheet.append(parse("").unwrap());
    assert_eq!(sheet.rules, rules_before);
    assert_eq!(
        sheet.rules.iter().map(|r| r.order).collect::<Vec<_>>(),
        vec![0, 1]
    );
}

#[test]
fn append_renumbers_orders() {
    let mut sheet = parse("div { color: #111 } span { color: #222 }").unwrap();
    sheet.append(parse("p { color: #333 } i { color: #444 }").unwrap());
    assert_eq!(
        sheet.rules.iter().map(|r| r.order).collect::<Vec<_>>(),
        vec![0, 1, 2, 3]
    );
}

#[test]
fn cascade_across_sheets_later_wins() {
    let mut sheet = parse("div { width: 1px }").unwrap();
    sheet.append(parse("div { width: 2px }").unwrap());
    let (patch, errors) = cascade_patch(&sheet, &view("div", None, None), &[]);
    assert!(errors.is_empty());
    assert_eq!(patch.width, Some(Length::Px(2.0)));
}

#[test]
fn important_across_sheets() {
    let mut sheet = parse("div { color: #f00 !important }").unwrap();
    sheet.append(parse("div { color: #0f0 }").unwrap());
    let (patch, errors) = cascade_patch(&sheet, &view("div", None, None), &[]);
    assert!(errors.is_empty());
    assert_eq!(patch.font_color, Some(0xFF0000FF));
}

#[test]
fn specificity_beats_order() {
    let mut sheet = parse("#x { width: 1px }").unwrap();
    sheet.append(parse("div { width: 2px }").unwrap());
    let (patch, errors) = cascade_patch(&sheet, &view("div", Some("x"), None), &[]);
    assert!(errors.is_empty());
    assert_eq!(patch.width, Some(Length::Px(1.0)));
}
