//! Разбор значений свойств: проверка функций парсинга.

use light_css::ast::{CssValue, Length, Property};
use light_css::property::{
    parse_color, parse_edges_value, parse_flex_value, parse_full_length, parse_hex_color,
    parse_ident_value, parse_integer, parse_non_negative_number, parse_number, parse_px_length,
    unsupported_hint,
};
use light_css::tokenizer::{Token, tokenize};

fn toks(s: &str) -> Vec<Token> {
    tokenize(s)
}

#[test]
fn property_from_name() {
    assert_eq!(Property::from_name("width"), Some(Property::Width));
    assert_eq!(Property::from_name("min-width"), Some(Property::MinWidth));
    assert_eq!(Property::from_name("flex"), Some(Property::Flex));
    assert_eq!(Property::from_name("opacity"), None);
    assert_eq!(Property::from_name("color"), Some(Property::Color));
    // Сравнение имён нечувствительно к регистру.
    assert_eq!(Property::from_name("WIDTH"), Some(Property::Width));
    assert_eq!(
        Property::from_name("Pointer-Events"),
        Some(Property::PointerEvents)
    );
}

#[test]
fn property_as_str_roundtrip() {
    let prop = Property::from_name("pointer-events").unwrap();
    assert_eq!(prop.as_str(), "pointer-events");
}

#[test]
fn unsupported_hint_check() {
    assert_eq!(
        unsupported_hint("display"),
        Some("структура (Row/Column) задаётся атрибутом direction; скрытие — visible или v-if")
    );
    assert_eq!(
        unsupported_hint("gap"),
        Some("отступы между детьми задаются padding/margin")
    );
    assert_eq!(
        unsupported_hint("opacity"),
        Some("прозрачность задаётся alpha-каналом цвета (например, #RRGGBBAA)")
    );
    assert_eq!(
        unsupported_hint("visibility"),
        Some("видимость задаётся атрибутом visible (элемент выпадает из раскладки) или v-if")
    );
    assert_eq!(unsupported_hint("border-radius"), Some("не поддерживается"));
    assert_eq!(unsupported_hint("width"), None);
}

#[test]
fn test_parse_hex_color() {
    assert_eq!(parse_hex_color("123"), Some(0x112233FF));
    assert_eq!(parse_hex_color("112233"), Some(0x112233FF));
    assert_eq!(parse_hex_color("11223344"), Some(0x11223344));
    assert_eq!(parse_hex_color("1122"), Some(0x11112222));
    assert_eq!(parse_hex_color("1234"), Some(0x11223344));
    assert_eq!(parse_hex_color("12345"), None);
    assert_eq!(parse_hex_color("12G345"), None);
}

#[test]
fn test_parse_full_length() {
    let mut i = 0;
    let tokens = toks("100px");
    assert_eq!(
        parse_full_length(&tokens, &mut i),
        Ok(CssValue::Length(Length::Px(100.0)))
    );
    let mut i = 0;
    let tokens = toks("50%");
    assert_eq!(
        parse_full_length(&tokens, &mut i),
        Ok(CssValue::Length(Length::Percent(50.0)))
    );
    let mut i = 0;
    let tokens = toks("auto");
    assert_eq!(
        parse_full_length(&tokens, &mut i),
        Ok(CssValue::Length(Length::Auto))
    );
    let mut i = 0;
    let tokens = toks("50");
    assert!(parse_full_length(&tokens, &mut i).is_err());
    // Безразмерное ноль допустимо: `width: 0` → `Px(0)`.
    let mut i = 0;
    let tokens = toks("0");
    assert_eq!(
        parse_full_length(&tokens, &mut i),
        Ok(CssValue::Length(Length::Px(0.0)))
    );
    // `width: 0%` → `Percent(0)`.
    let mut i = 0;
    let tokens = toks("0%");
    assert_eq!(
        parse_full_length(&tokens, &mut i),
        Ok(CssValue::Length(Length::Percent(0.0)))
    );
    // Единица нечувствительна к регистру.
    let mut i = 0;
    let tokens = toks("100PX");
    assert_eq!(
        parse_full_length(&tokens, &mut i),
        Ok(CssValue::Length(Length::Px(100.0)))
    );
}

#[test]
fn test_parse_px_length() {
    let mut i = 0;
    let tokens = toks("10px");
    assert_eq!(
        parse_px_length(&tokens, &mut i),
        Ok(CssValue::Length(Length::Px(10.0)))
    );
    let mut i = 0;
    let tokens = toks("10%");
    assert!(parse_px_length(&tokens, &mut i).is_err());
    // Безразмерное ноль: `top: 0` → `Px(0)`; ненулевое — ошибка.
    let mut i = 0;
    let tokens = toks("0");
    assert_eq!(
        parse_px_length(&tokens, &mut i),
        Ok(CssValue::Length(Length::Px(0.0)))
    );
    let mut i = 0;
    let tokens = toks("10");
    assert!(parse_px_length(&tokens, &mut i).is_err());
}

#[test]
fn parse_number_and_integer() {
    let mut i = 0;
    let tokens = toks("1.5");
    assert_eq!(parse_number(&tokens, &mut i), Ok(CssValue::Number(1.5)));
    let mut i = 0;
    let tokens = toks("-3");
    assert_eq!(parse_integer(&tokens, &mut i), Ok(CssValue::Integer(-3)));
    let mut i = 0;
    let tokens = toks("1.5");
    assert!(parse_integer(&tokens, &mut i).is_err());
}

#[test]
fn test_parse_non_negative_number() {
    // `flex-grow`/`flex-shrink`: только неотрицательные конечные числа.
    let mut i = 0;
    let tokens = toks("1.5");
    assert_eq!(
        parse_non_negative_number(&tokens, &mut i, "flex-grow"),
        Ok(CssValue::Number(1.5))
    );
    let mut i = 0;
    let tokens = toks("0");
    assert_eq!(
        parse_non_negative_number(&tokens, &mut i, "flex-grow"),
        Ok(CssValue::Number(0.0))
    );
    let mut i = 0;
    let tokens = toks("-2");
    assert!(parse_non_negative_number(&tokens, &mut i, "flex-grow").is_err());
    let mut i = 0;
    let tokens = toks("-0.5");
    assert!(parse_non_negative_number(&tokens, &mut i, "flex-shrink").is_err());
    // Нон-число — тоже ошибка.
    let mut i = 0;
    let tokens = toks("auto");
    assert!(parse_non_negative_number(&tokens, &mut i, "flex-grow").is_err());
}

#[test]
fn parse_color_hex_and_named() {
    let mut i = 0;
    let tokens = toks("#112233");
    assert_eq!(
        parse_color(&tokens, &mut i),
        Ok(CssValue::Color(0x112233FF))
    );
    let mut i = 0;
    let tokens = toks("red");
    assert_eq!(
        parse_color(&tokens, &mut i).unwrap_err().message,
        "ожидается hex-цвет"
    );
}

#[test]
fn test_parse_ident_value() {
    let mut i = 0;
    let tokens = toks("absolute");
    assert_eq!(
        parse_ident_value(&tokens, &mut i, &["static", "absolute"], "position"),
        Ok(CssValue::Ident("absolute".into()))
    );
    let mut i = 0;
    let tokens = toks("relative");
    assert!(parse_ident_value(&tokens, &mut i, &["static", "absolute"], "position").is_err());
    // Сравнение нечувствительно к регистру; в результат — lowercase.
    let mut i = 0;
    let tokens = toks("Absolute");
    assert_eq!(
        parse_ident_value(&tokens, &mut i, &["static", "absolute"], "position"),
        Ok(CssValue::Ident("absolute".into()))
    );
}

#[test]
fn test_parse_flex_value() {
    let mut i = 0;
    let tokens = toks("1 0 10px");
    assert_eq!(
        parse_flex_value(&tokens, &mut i),
        Ok(CssValue::Ident("1 0 10px".into()))
    );
    let mut i = 0;
    let tokens = toks("1 0");
    assert_eq!(
        parse_flex_value(&tokens, &mut i),
        Ok(CssValue::Ident("1 0 auto".into()))
    );
    let mut i = 0;
    let tokens = toks("1 0 auto");
    assert_eq!(
        parse_flex_value(&tokens, &mut i),
        Ok(CssValue::Ident("1 0 auto".into()))
    );
    let mut i = 0;
    let tokens = toks("1px 0");
    assert!(parse_flex_value(&tokens, &mut i).is_err());
    let mut i = 0;
    let tokens = toks("1 0 1 1");
    assert!(parse_flex_value(&tokens, &mut i).is_err());
}

#[test]
fn test_parse_flex_value_canonicalization() {
    // Однозначные ключевые слова канонизируются.
    let mut i = 0;
    let tokens = toks("auto");
    assert_eq!(
        parse_flex_value(&tokens, &mut i),
        Ok(CssValue::Ident("1 1 auto".into()))
    );
    let mut i = 0;
    let tokens = toks("none");
    assert_eq!(
        parse_flex_value(&tokens, &mut i),
        Ok(CssValue::Ident("0 0 auto".into()))
    );
    let mut i = 0;
    let tokens = toks("initial");
    assert_eq!(
        parse_flex_value(&tokens, &mut i),
        Ok(CssValue::Ident("0 1 auto".into()))
    );
    // Два значения: второе `auto` — `1 auto` → `1 1 auto`.
    let mut i = 0;
    let tokens = toks("1 auto");
    assert_eq!(
        parse_flex_value(&tokens, &mut i),
        Ok(CssValue::Ident("1 1 auto".into()))
    );
    // Отрицательные grow/shrink — ошибка.
    let mut i = 0;
    let tokens = toks("-1 0");
    assert!(parse_flex_value(&tokens, &mut i).is_err());
    let mut i = 0;
    let tokens = toks("1 -0.5");
    assert!(parse_flex_value(&tokens, &mut i).is_err());
    // Регистр не важен; `!important` не является частью значения.
    let mut i = 0;
    let tokens = toks("AUTO");
    assert_eq!(
        parse_flex_value(&tokens, &mut i),
        Ok(CssValue::Ident("1 1 auto".into()))
    );
    let mut i = 0;
    let tokens = toks("1!important");
    assert_eq!(
        parse_flex_value(&tokens, &mut i),
        Ok(CssValue::Ident("1 1 auto".into()))
    );
}

#[test]
fn test_parse_edges_value() {
    let mut i = 0;
    let tokens = toks("10px");
    assert_eq!(
        parse_edges_value(&tokens, &mut i, "padding"),
        Ok(CssValue::Ident("10px".into()))
    );
    let mut i = 0;
    let tokens = toks("10px 20px 30px 40px");
    assert_eq!(
        parse_edges_value(&tokens, &mut i, "padding"),
        Ok(CssValue::Ident("10px 20px 30px 40px".into()))
    );
    let mut i = 0;
    let tokens = toks("10%");
    assert!(parse_edges_value(&tokens, &mut i, "padding").is_err());
    let mut i = 0;
    let tokens = toks("10px 20px 30px 40px 50px");
    assert!(parse_edges_value(&tokens, &mut i, "margin").is_err());
    // Безразмерное ноль: `padding: 0` → `0px`, `0 0 0 0` → `0px 0px 0px 0px`.
    let mut i = 0;
    let tokens = toks("0");
    assert_eq!(
        parse_edges_value(&tokens, &mut i, "padding"),
        Ok(CssValue::Ident("0px".into()))
    );
    let mut i = 0;
    let tokens = toks("0 0 0 0");
    assert_eq!(
        parse_edges_value(&tokens, &mut i, "margin"),
        Ok(CssValue::Ident("0px 0px 0px 0px".into()))
    );
    // `padding: 0%` — ошибка (проценты не допустимы в padding/margin).
    let mut i = 0;
    let tokens = toks("0%");
    assert!(parse_edges_value(&tokens, &mut i, "padding").is_err());
    // Ненулевое безразмерное значение — ошибка.
    let mut i = 0;
    let tokens = toks("10");
    assert!(parse_edges_value(&tokens, &mut i, "padding").is_err());
}
