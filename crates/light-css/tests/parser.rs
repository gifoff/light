//! Парсер: проверка разбора stylesheet.

use light_css::{
    Combinator, CssError, CssValue, Length, Property, Specificity, Stylesheet, parse, parse_recover,
};

fn parse_ok(input: &str) -> Stylesheet {
    parse(input).unwrap_or_else(|errors| panic!("unexpected errors: {:?}", errors))
}

fn parse_err(input: &str) -> Vec<CssError> {
    parse(input).unwrap_err()
}

#[test]
fn parse_empty_stylesheet() {
    let sheet = parse_ok("");
    assert_eq!(sheet.rules.len(), 0);
}

#[test]
fn parse_brace_only_inputs_terminate() {
    // Regression: входы со скобками в начале или с лишними скобками
    // не должны зацикливаться (каждый путь синхронизации продвигает индекс).
    let errors = parse_err("{");
    assert!(!errors.is_empty());
    let errors = parse_err("div {} {}");
    assert!(!errors.is_empty());
    let errors = parse_err("div }");
    assert!(!errors.is_empty());
}

#[test]
fn parse_simple_rule() {
    let sheet = parse_ok("div { color: #fff; }");
    assert_eq!(sheet.rules.len(), 1);
    let rule = &sheet.rules[0];
    assert_eq!(rule.order, 0);
    assert_eq!(rule.selectors.len(), 1);
    assert_eq!(rule.declarations.len(), 1);
    assert_eq!(rule.declarations[0].property, Property::Color);
    assert_eq!(rule.declarations[0].value, CssValue::Color(0xFFFFFFFF));
    assert!(!rule.declarations[0].important);
}

#[test]
fn test_parse_selector_list() {
    let sheet = parse_ok("a, b, c { color: #000; }");
    assert_eq!(sheet.rules[0].selectors.len(), 3);
    assert_eq!(sheet.rules[0].selectors[0].parts[0].tag, Some("a".into()));
    assert_eq!(sheet.rules[0].selectors[2].parts[0].tag, Some("c".into()));
}

#[test]
fn parse_specificity() {
    let sheet = parse_ok("#main .card div { color: #000; }");
    let sel = &sheet.rules[0].selectors[0];
    assert_eq!(
        sel.specificity,
        Specificity {
            ids: 1,
            classes: 1,
            types: 1
        }
    );
    let sheet = parse_ok("div p { color: #000; }");
    assert_eq!(
        sheet.rules[0].selectors[0].specificity,
        Specificity {
            ids: 0,
            classes: 0,
            types: 2
        }
    );
}

#[test]
fn parse_combinators() {
    let sheet = parse_ok("div > span { color: #000; }");
    assert_eq!(
        sheet.rules[0].selectors[0].combinators,
        vec![Combinator::Child]
    );
    let sheet = parse_ok("div  >  span { color: #000; }");
    assert_eq!(
        sheet.rules[0].selectors[0].combinators,
        vec![Combinator::Child]
    );
    let sheet = parse_ok("div span { color: #000; }");
    assert_eq!(
        sheet.rules[0].selectors[0].combinators,
        vec![Combinator::Descendant]
    );
}

#[test]
fn test_parse_compound() {
    let sheet = parse_ok("div.card#main { color: #000; }");
    let compound = &sheet.rules[0].selectors[0].parts[0];
    assert_eq!(compound.tag, Some("div".into()));
    assert_eq!(compound.classes, vec!["card".to_string()]);
    assert_eq!(compound.id, Some("main".into()));
    assert!(!compound.universal);
    let sheet = parse_ok("* { color: #000; }");
    assert!(sheet.rules[0].selectors[0].parts[0].universal);
}

#[test]
fn parse_important() {
    let sheet = parse_ok("div { color: #000 !important; }");
    assert!(sheet.rules[0].declarations[0].important);
}

#[test]
fn parse_unknown_property_with_hint() {
    let errors = parse_err("div { display: block; }");
    // Одна ошибка: «неизвестное свойство» с подсказкой в скобках.
    assert_eq!(errors.len(), 1);
    assert!(errors[0].message.contains("неизвестное свойство: display"));
    assert!(
        errors[0]
            .message
            .contains("структура (Row/Column) задаётся атрибутом direction")
    );
}

#[test]
fn parse_unknown_property() {
    let errors = parse_err("div { grid-gap: 1px; }");
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].message, "неизвестное свойство: grid-gap");
}

#[test]
fn parse_named_color_error() {
    let errors = parse_err("div { color: red; }");
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].message, "ожидается hex-цвет");
}

#[test]
fn parse_invalid_hex() {
    let errors = parse_err("div { color: #12345; }");
    assert_eq!(errors[0].message, "ожидается hex-цвет");
}

#[test]
fn parse_hex_expansion() {
    let sheet = parse_ok("div { color: #123; background: #11223344; }");
    assert_eq!(
        sheet.rules[0].declarations[0].value,
        CssValue::Color(0x112233FF)
    );
    assert_eq!(
        sheet.rules[0].declarations[1].value,
        CssValue::Color(0x11223344)
    );
}

#[test]
fn parse_position() {
    let sheet = parse_ok("div { position: absolute; }");
    assert_eq!(
        sheet.rules[0].declarations[0].value,
        CssValue::Ident("absolute".into())
    );
    // `static`/`relative`/`flow` — flow-позиция, `fixed`/`sticky` — нет.
    let sheet = parse_ok("div { position: relative; }");
    assert_eq!(
        sheet.rules[0].declarations[0].value,
        CssValue::Ident("relative".into())
    );
    let sheet = parse_ok("div { position: static; }");
    assert_eq!(
        sheet.rules[0].declarations[0].value,
        CssValue::Ident("static".into())
    );
    let errors = parse_err("div { position: fixed; }");
    assert!(errors[0].message.contains("неверное значение для position"));
    let errors = parse_err("div { position: sticky; }");
    assert!(errors[0].message.contains("неверное значение для position"));
}

#[test]
fn parse_align_values() {
    // `flex-start`/`flex-end` нормализуются в `start`/`end`.
    let sheet = parse_ok("div { justify-content: flex-start; }");
    assert_eq!(
        sheet.rules[0].declarations[0].value,
        CssValue::Ident("start".into())
    );
    let sheet = parse_ok("div { align-items: flex-end; }");
    assert_eq!(
        sheet.rules[0].declarations[0].value,
        CssValue::Ident("end".into())
    );
    let sheet = parse_ok("div { justify-content: center; }");
    assert_eq!(
        sheet.rules[0].declarations[0].value,
        CssValue::Ident("center".into())
    );
    // `space-between`/`stretch`/`baseline` — не поддерживаются в Light.
    let errors = parse_err("div { justify-content: space-between; }");
    assert!(errors[0].message.contains("не поддерживается в Light"));
    let errors = parse_err("div { align-items: stretch; }");
    assert!(errors[0].message.contains("не поддерживается в Light"));
    let errors = parse_err("div { align-items: baseline; }");
    assert!(errors[0].message.contains("не поддерживается в Light"));
}

#[test]
fn parse_padding_shorthand() {
    let sheet = parse_ok("div { padding: 10px 20px; }");
    assert_eq!(
        sheet.rules[0].declarations[0].value,
        CssValue::Ident("10px 20px".into())
    );
    let errors = parse_err("div { padding: 10%; }");
    assert!(errors[0].message.contains("неверное значение для padding"));
}

#[test]
fn parse_flex() {
    let sheet = parse_ok("div { flex: 1 0 auto; }");
    assert_eq!(
        sheet.rules[0].declarations[0].value,
        CssValue::Ident("1 0 auto".into())
    );
    let errors = parse_err("div { flex: 1px 0; }");
    assert!(errors[0].message.contains("неверное значение для flex"));
}

#[test]
fn parse_z_index() {
    let sheet = parse_ok("div { z-index: -1; }");
    assert_eq!(sheet.rules[0].declarations[0].value, CssValue::Integer(-1));
}

#[test]
fn parse_missing_semicolon() {
    // Последняя декларация может опускать `;` перед `}` (и в конце файла).
    let sheet = parse_ok("div { color: #000 }");
    assert_eq!(sheet.rules.len(), 1);
    assert_eq!(sheet.rules[0].declarations.len(), 1);
    assert_eq!(sheet.rules[0].declarations[0].value, CssValue::Color(0xFF));
    // Между декларациями `;` всё ещё обязателен.
    let errors = parse_err("div { color: #000 background: #fff }");
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].message, "ожидается ';'");
}

#[test]
fn parse_missing_close_brace() {
    let errors = parse_err("div { color: #000;");
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].message, "ожидается '}'");
}

#[test]
fn parse_pseudo_class() {
    let errors = parse_err("div:hover { color: #000; }");
    assert!(errors[0].message.contains("не поддерживаются псевдоклассы"));
}

#[test]
fn parse_attribute_selector() {
    let errors = parse_err("div[type=\"a\"] { color: #000; }");
    assert!(
        errors[0]
            .message
            .contains("не поддерживаются атрибутные селекторы")
    );
}

#[test]
fn parse_sibling_combinator() {
    let errors = parse_err("div + span { color: #000; }");
    assert!(
        errors[0]
            .message
            .contains("не поддерживаются комбинаторы + и ~")
    );
    let errors = parse_err("div ~ span { color: #000; }");
    assert!(
        errors[0]
            .message
            .contains("не поддерживаются комбинаторы + и ~")
    );
}

#[test]
fn parse_at_rule() {
    let errors = parse_err("@media screen { div { color: #000; } }");
    assert!(errors[0].message.contains("не поддерживаются at-правила"));
}

#[test]
fn parse_at_rule_variants() {
    // At-rule без блока: граница — `;`.
    let errors = parse_err("@import url('x.css');");
    assert!(errors[0].message.contains("не поддерживаются at-правила"));
    // Пустой блок at-rule.
    let errors = parse_err("@media { }");
    assert!(errors[0].message.contains("не поддерживаются at-правила"));
    // Нестыковка: без закрывающей скобки.
    let errors = parse_err("@media {");
    assert!(errors[0].message.contains("не поддерживаются at-правила"));
    // At-rule в конце файла.
    let errors = parse_err("@media screen { div { color: #000; } } extra");
    assert!(errors[0].message.contains("не поддерживаются at-правила"));
    // После at-rule валидное правило всё ещё собирается (через recovery).
    let sheet = parse_recover("@media screen { div { color: #000; } } span { color: #001; }");
    assert_eq!(sheet.stylesheet.rules.len(), 1);
    assert_eq!(sheet.stylesheet.rules[0].declarations.len(), 1);
}

#[test]
fn parse_recover_returns_partial_sheet() {
    // At-правила и сломанные участки пропускаются, валидные правила
    // сохраняются.
    let sheet = parse_recover("@media screen { div { color: #000; } }");
    assert_eq!(sheet.stylesheet.rules.len(), 0);
    let sheet = parse_recover(
        "div { color: #000; } @media screen { div { color: #000; } } span { color: #001; }",
    );
    assert_eq!(sheet.stylesheet.rules.len(), 2);
    assert_eq!(sheet.stylesheet.rules[0].declarations.len(), 1);
    assert_eq!(sheet.stylesheet.rules[1].declarations.len(), 1);
    // Ошибки в значениях не выбрасывают правило целиком.
    let sheet = parse_recover("div { color: red; width: 100px; }");
    assert_eq!(sheet.stylesheet.rules.len(), 1);
    assert_eq!(sheet.stylesheet.rules[0].declarations.len(), 1);
}

#[test]
fn parse_recover_keeps_valid_rule_with_trailing_error() {
    // Валидное правило сохраняется, сломанный хвост даёт ошибку.
    let sheet = parse_recover("a { width: 1px } bad-prop: 1;");
    assert_eq!(sheet.stylesheet.rules.len(), 1);
    assert_eq!(
        sheet.stylesheet.rules[0].selectors[0].parts[0].tag,
        Some("a".into())
    );
    assert!(!sheet.errors.is_empty());
}

#[test]
fn parse_rule_order() {
    let sheet = parse_ok("a { color: #000; } b { color: #001; }");
    assert_eq!(sheet.rules[0].order, 0);
    assert_eq!(sheet.rules[1].order, 1);
}

#[test]
fn parse_comments_inside_rule() {
    let sheet = parse_ok("div { /* c */ color: #000; }");
    assert_eq!(sheet.rules[0].declarations.len(), 1);
}

#[test]
fn parse_duplicate_id() {
    let errors = parse_err("div#main#other { color: #000; }");
    assert!(errors[0].message.contains("несколько id"));
}

#[test]
fn parse_universal_with_tag() {
    let errors = parse_err("*div { color: #000; }");
    assert!(errors[0].message.contains("универсальный селектор"));
}

#[test]
fn parse_percent_and_auto_width() {
    let sheet = parse_ok("div { width: 100%; }");
    assert_eq!(
        sheet.rules[0].declarations[0].value,
        CssValue::Length(Length::Percent(100.0))
    );
    let sheet = parse_ok("div { width: auto; }");
    assert_eq!(
        sheet.rules[0].declarations[0].value,
        CssValue::Length(Length::Auto)
    );
}

#[test]
fn parse_top_px_only() {
    let sheet = parse_ok("div { top: 5px; }");
    assert_eq!(
        sheet.rules[0].declarations[0].value,
        CssValue::Length(Length::Px(5.0))
    );
    let errors = parse_err("div { top: 50%; }");
    assert_eq!(errors[0].message, "ожидается px");
}

#[test]
fn parse_font_size() {
    let sheet = parse_ok("div { font-size: 16px; }");
    assert_eq!(
        sheet.rules[0].declarations[0].value,
        CssValue::Length(Length::Px(16.0))
    );
    let errors = parse_err("div { font-size: 16; }");
    assert_eq!(errors[0].message, "ожидается px");
}

#[test]
fn parse_multiple_errors_collected() {
    let errors = parse_err("div { color: red; display: block; }");
    // 2 ошибки: hex-цвет + неизвестное свойство (hint в той же ошибке).
    assert_eq!(errors.len(), 2);
    assert!(errors[0].message.contains("hex-цвет"));
    assert!(errors[1].message.contains("неизвестное свойство: display"));
    assert!(errors[1].message.contains("direction"));
}

#[test]
fn parse_error_positions() {
    let errors = parse_err("div {\n  color: red;\n}");
    assert_eq!(errors[0].line, 2);
    // `red` начинается со столбца 10 (два пробела + `color: `).
    assert_eq!(errors[0].column, 10);
}

#[test]
fn parse_flex_grow_shrink_non_negative() {
    // `flex-grow`/`flex-shrink` — только неотрицательные конечные числа.
    let errors = parse_err("div { flex-grow: -2; }");
    assert_eq!(errors.len(), 1);
    assert!(errors[0].message.contains("flex-grow"));
    assert!(errors[0].message.contains("неотрицательным"));
    let errors = parse_err("div { flex-shrink: -0.5; }");
    assert_eq!(errors.len(), 1);
    assert!(errors[0].message.contains("flex-shrink"));
    // Ноль допустим.
    let sheet = parse_ok("div { flex-grow: 0; }");
    assert_eq!(sheet.rules[0].declarations[0].value, CssValue::Number(0.0));
}

#[test]
fn parse_recover_selector_error_skips_block() {
    // Ошибка в селекторе: сломанный блок пропускается целиком,
    // последующие валидные правила сохраняются, лишних ошибок нет.
    let sheet = parse_recover("div:hover { color: #000 } a { width: 1px }");
    assert_eq!(sheet.errors.len(), 1);
    assert!(
        sheet.errors[0]
            .message
            .contains("не поддерживаются псевдоклассы")
    );
    assert_eq!(sheet.stylesheet.rules.len(), 1);
    assert_eq!(
        sheet.stylesheet.rules[0].selectors[0].parts[0].tag,
        Some("a".into())
    );

    // Сломанный фрагмент до `;`: семиколон потреблён, следующее правило
    // собирается.
    let sheet = parse_recover("bad-prop: 1; b { width: 2px }");
    assert_eq!(sheet.errors.len(), 1);
    assert_eq!(sheet.stylesheet.rules.len(), 1);
    assert_eq!(
        sheet.stylesheet.rules[0].selectors[0].parts[0].tag,
        Some("b".into())
    );

    // Атрибутный селектор.
    let sheet = parse_recover("div[type=a] { color: #000 } a { width: 1px }");
    assert_eq!(sheet.errors.len(), 1);
    assert!(
        sheet.errors[0]
            .message
            .contains("не поддерживаются атрибутные селекторы")
    );
    assert_eq!(sheet.stylesheet.rules.len(), 1);
    assert_eq!(
        sheet.stylesheet.rules[0].selectors[0].parts[0].tag,
        Some("a".into())
    );

    // Соседний комбинатор.
    let sheet = parse_recover("div + span { color: #000 } a { width: 1px }");
    assert_eq!(sheet.errors.len(), 1);
    assert!(
        sheet.errors[0]
            .message
            .contains("не поддерживаются комбинаторы + и ~")
    );
    assert_eq!(sheet.stylesheet.rules.len(), 1);
    assert_eq!(
        sheet.stylesheet.rules[0].selectors[0].parts[0].tag,
        Some("a".into())
    );

    // At-rule: блок пропускается, следующее правило собирается.
    let sheet = parse_recover("@media screen { div { color: #000; } } span { width: 1px }");
    assert_eq!(sheet.stylesheet.rules.len(), 1);
    assert_eq!(
        sheet.stylesheet.rules[0].selectors[0].parts[0].tag,
        Some("span".into())
    );
}

#[test]
fn parse_visibility_unsupported() {
    // `visibility` не поддерживается: ошибка с подсказкой про `visible`,
    // без упоминания `direction`.
    let errors = parse_err("div { visibility: hidden }");
    assert_eq!(errors.len(), 1);
    assert!(errors[0].message.contains("visible"));
    assert!(!errors[0].message.contains("direction"));
}
