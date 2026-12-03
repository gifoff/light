//! Карта имён свойств (whitelist) и разбор значений CSS.
//!
//! `Property::from_name` — обратное преобразование из строкового имени в
//! вариант enum. Значения разбираются функциями этого модуля из потока
//! токенов; каждая функция возвращает `(CssValue, новое_индекс)` или
//! `CssError` с позицией проблемного токена.

use crate::ast::{CssValue, Length, Property};
use crate::error::CssError;
use crate::tokenizer::{Token, TokenKind};

/// Возвращает подсказку для явно неподдерживаемого свойства (если есть).
///
/// Сравнение имени нечувствительно к регистру.
pub fn unsupported_hint(name: &str) -> Option<&'static str> {
    match name.to_ascii_lowercase().as_str() {
        "display" | "flex-direction" => {
            Some("структура (Row/Column) задаётся атрибутом direction; скрытие — visible или v-if")
        }
        "gap" => Some("отступы между детьми задаются padding/margin"),
        "opacity" => Some("прозрачность задаётся alpha-каналом цвета (например, #RRGGBBAA)"),
        "visibility" => {
            Some("видимость задаётся атрибутом visible (элемент выпадает из раскладки) или v-if")
        }
        "border-radius" | "box-shadow" | "transition" => Some("не поддерживается"),
        _ => None,
    }
}

impl crate::ast::Property {
    /// Создать вариант из имени свойства (из whitelist).
    ///
    /// Сравнение имени нечувствительно к регистру (`WIDTH` ≡ `width`).
    pub fn from_name(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        Some(match name.as_str() {
            "width" => Property::Width,
            "height" => Property::Height,
            "min-width" => Property::MinWidth,
            "min-height" => Property::MinHeight,
            "max-width" => Property::MaxWidth,
            "max-height" => Property::MaxHeight,
            "flex-grow" => Property::FlexGrow,
            "flex-shrink" => Property::FlexShrink,
            "flex" => Property::Flex,
            "position" => Property::Position,
            "top" => Property::Top,
            "right" => Property::Right,
            "bottom" => Property::Bottom,
            "left" => Property::Left,
            "overflow" => Property::Overflow,
            "overflow-x" => Property::OverflowX,
            "overflow-y" => Property::OverflowY,
            "padding" => Property::Padding,
            "margin" => Property::Margin,
            "padding-top" => Property::PaddingTop,
            "padding-right" => Property::PaddingRight,
            "padding-bottom" => Property::PaddingBottom,
            "padding-left" => Property::PaddingLeft,
            "margin-top" => Property::MarginTop,
            "margin-right" => Property::MarginRight,
            "margin-bottom" => Property::MarginBottom,
            "margin-left" => Property::MarginLeft,
            "border-width" => Property::BorderWidth,
            "border-color" => Property::BorderColor,
            "background" => Property::Background,
            "background-color" => Property::BackgroundColor,
            "color" => Property::Color,
            "font-size" => Property::FontSize,
            "white-space" => Property::WhiteSpace,
            "justify-content" => Property::JustifyContent,
            "align-items" => Property::AlignItems,
            "z-index" => Property::ZIndex,
            "pointer-events" => Property::PointerEvents,
            _ => return None,
        })
    }

    /// Имя свойства в CSS (обратное преобразование).
    pub fn as_str(&self) -> &'static str {
        match self {
            Property::Width => "width",
            Property::Height => "height",
            Property::MinWidth => "min-width",
            Property::MinHeight => "min-height",
            Property::MaxWidth => "max-width",
            Property::MaxHeight => "max-height",
            Property::FlexGrow => "flex-grow",
            Property::FlexShrink => "flex-shrink",
            Property::Flex => "flex",
            Property::Position => "position",
            Property::Top => "top",
            Property::Right => "right",
            Property::Bottom => "bottom",
            Property::Left => "left",
            Property::Overflow => "overflow",
            Property::OverflowX => "overflow-x",
            Property::OverflowY => "overflow-y",
            Property::Padding => "padding",
            Property::Margin => "margin",
            Property::PaddingTop => "padding-top",
            Property::PaddingRight => "padding-right",
            Property::PaddingBottom => "padding-bottom",
            Property::PaddingLeft => "padding-left",
            Property::MarginTop => "margin-top",
            Property::MarginRight => "margin-right",
            Property::MarginBottom => "margin-bottom",
            Property::MarginLeft => "margin-left",
            Property::BorderWidth => "border-width",
            Property::BorderColor => "border-color",
            Property::Background => "background",
            Property::BackgroundColor => "background-color",
            Property::Color => "color",
            Property::FontSize => "font-size",
            Property::WhiteSpace => "white-space",
            Property::JustifyContent => "justify-content",
            Property::AlignItems => "align-items",
            Property::ZIndex => "z-index",
            Property::PointerEvents => "pointer-events",
        }
    }
}

impl std::fmt::Display for crate::ast::Property {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

/// Пропускает пробелы.
pub fn skip_ws(tokens: &[Token], i: &mut usize) {
    while *i < tokens.len() && matches!(tokens[*i].kind, TokenKind::Ws) {
        *i += 1;
    }
}

/// Конец входа.
///
/// Возвращает `true`, если индекс указывает на `Eof`-токен или уже вышел за
/// конец массива токенов (защита от индексов, ушедших за границу после
/// синхронизации).
pub fn at_eof(tokens: &[Token], i: usize) -> bool {
    i >= tokens.len()
        || matches!(
            tokens.get(i),
            Some(Token {
                kind: TokenKind::Eof,
                ..
            })
        )
}

/// Разбирает длину с полным набором единиц: `px`, `%`, `auto`.
///
/// Безразмерное ноль (`width: 0`) допустимо и даёт `Px(0)`;
/// безразмерное ненулевое значение — ошибка.
pub fn parse_full_length(tokens: &[Token], i: &mut usize) -> Result<CssValue, CssError> {
    match &tokens[*i].kind {
        TokenKind::Number(text) => {
            let f = parse_f32(text, tokens, i)?;
            *i += 1;
            skip_ws(tokens, i);
            match &tokens[*i].kind {
                TokenKind::Percent => {
                    *i += 1;
                    Ok(CssValue::Length(Length::Percent(f)))
                }
                TokenKind::Ident(name) if name.eq_ignore_ascii_case("px") => {
                    *i += 1;
                    Ok(CssValue::Length(Length::Px(f)))
                }
                // Безразмерное значение допустимо только для нуля.
                _ if f == 0.0 => Ok(CssValue::Length(Length::Px(0.0))),
                _ => Err(CssError::new(
                    "ожидается px или %",
                    tokens[*i].line,
                    tokens[*i].column,
                )),
            }
        }
        TokenKind::Ident(name) if name.eq_ignore_ascii_case("auto") => {
            *i += 1;
            Ok(CssValue::Length(Length::Auto))
        }
        _ => Err(CssError::new(
            "ожидается px, % или auto",
            tokens[*i].line,
            tokens[*i].column,
        )),
    }
}

/// Разбирает длину только в пикселях: `px`.
///
/// Безразмерное ноль (`top: 0`) допустимо и даёт `Px(0)`;
/// безразмерное ненулевое значение — ошибка.
pub fn parse_px_length(tokens: &[Token], i: &mut usize) -> Result<CssValue, CssError> {
    match &tokens[*i].kind {
        TokenKind::Number(text) => {
            let f = parse_f32(text, tokens, i)?;
            *i += 1;
            skip_ws(tokens, i);
            match &tokens[*i].kind {
                TokenKind::Ident(name) if name.eq_ignore_ascii_case("px") => {
                    *i += 1;
                    Ok(CssValue::Length(Length::Px(f)))
                }
                // Безразмерное значение допустимо только для нуля.
                _ if f == 0.0 => Ok(CssValue::Length(Length::Px(0.0))),
                _ => Err(CssError::new(
                    "ожидается px",
                    tokens[*i].line,
                    tokens[*i].column,
                )),
            }
        }
        _ => Err(CssError::new(
            "ожидается px",
            tokens[*i].line,
            tokens[*i].column,
        )),
    }
}

/// Разбирает дробное число: `1.5`, `0.5`, `-3`.
pub fn parse_number(tokens: &[Token], i: &mut usize) -> Result<CssValue, CssError> {
    match &tokens[*i].kind {
        TokenKind::Number(text) => {
            let f = parse_f32(text, tokens, i)?;
            *i += 1;
            Ok(CssValue::Number(f))
        }
        _ => Err(CssError::new(
            "ожидается число",
            tokens[*i].line,
            tokens[*i].column,
        )),
    }
}

/// Разбирает неотрицательное число (`flex-grow`/`flex-shrink`):
/// конечное и `>= 0.0`.
pub fn parse_non_negative_number(
    tokens: &[Token],
    i: &mut usize,
    prop: &str,
) -> Result<CssValue, CssError> {
    match &tokens[*i].kind {
        TokenKind::Number(text) => {
            let (line, column) = (tokens[*i].line, tokens[*i].column);
            let f = parse_f32(text, tokens, i)?;
            *i += 1;
            if !f.is_finite() || f < 0.0 {
                return Err(CssError::new(
                    format!(
                        "неверное значение для {}: число должно быть неотрицательным",
                        prop
                    ),
                    line,
                    column,
                ));
            }
            Ok(CssValue::Number(f))
        }
        _ => Err(CssError::new(
            format!("неверное значение для {}: ожидается число", prop),
            tokens[*i].line,
            tokens[*i].column,
        )),
    }
}

/// Разбирает целое число (например, `z-index`): только целые значения.
pub fn parse_integer(tokens: &[Token], i: &mut usize) -> Result<CssValue, CssError> {
    match &tokens[*i].kind {
        TokenKind::Number(text) => {
            let n = text.parse::<i32>().map_err(|_| {
                CssError::new("ожидается целое число", tokens[*i].line, tokens[*i].column)
            })?;
            *i += 1;
            Ok(CssValue::Integer(n))
        }
        _ => Err(CssError::new(
            "ожидается целое число",
            tokens[*i].line,
            tokens[*i].column,
        )),
    }
}

/// Разбирает цвет: только hex (`#RGB`/`#RGBA`/`#RRGGBB`/`#RRGGBBAA`).
pub fn parse_color(tokens: &[Token], i: &mut usize) -> Result<CssValue, CssError> {
    match &tokens[*i].kind {
        TokenKind::Hash(hex) => {
            let value = parse_hex_color(hex).ok_or_else(|| {
                CssError::new("ожидается hex-цвет", tokens[*i].line, tokens[*i].column)
            })?;
            *i += 1;
            Ok(CssValue::Color(value))
        }
        _ => Err(CssError::new(
            "ожидается hex-цвет",
            tokens[*i].line,
            tokens[*i].column,
        )),
    }
}

/// Разбирает ключевое слово из разрешённого списка.
///
/// Сравнение нечувствительно к регистру; в `CssValue` записывается
/// нормализованный (lowercase) вид.
pub fn parse_ident_value(
    tokens: &[Token],
    i: &mut usize,
    allowed: &[&str],
    prop: &str,
) -> Result<CssValue, CssError> {
    match &tokens[*i].kind {
        TokenKind::Ident(name) => {
            if allowed.contains(&(name.to_ascii_lowercase().as_str())) {
                *i += 1;
                Ok(CssValue::Ident(name.to_ascii_lowercase()))
            } else {
                Err(CssError::new(
                    format!("неверное значение для {}: {}", prop, name),
                    tokens[*i].line,
                    tokens[*i].column,
                ))
            }
        }
        _ => Err(CssError::new(
            format!("неверное значение для {}: ожидается ключевое слово", prop),
            tokens[*i].line,
            tokens[*i].column,
        )),
    }
}

/// Разбирает `justify-content`/`align-items`: `start`/`flex-start` → `start`,
/// `end`/`flex-end` → `end`, `center` → `center`; `space-between`, `stretch`,
/// `baseline` — не поддерживаются в Light.
///
/// Значение нормализуется в lowercase (`flex-start` → `start`).
pub fn parse_align_value(
    tokens: &[Token],
    i: &mut usize,
    prop: &str,
) -> Result<CssValue, CssError> {
    match &tokens[*i].kind {
        TokenKind::Ident(name) => {
            let name = name.to_ascii_lowercase();
            match name.as_str() {
                "start" | "flex-start" => {
                    *i += 1;
                    Ok(CssValue::Ident("start".into()))
                }
                "end" | "flex-end" => {
                    *i += 1;
                    Ok(CssValue::Ident("end".into()))
                }
                "center" => {
                    *i += 1;
                    Ok(CssValue::Ident("center".into()))
                }
                _other => Err(CssError::new(
                    "не поддерживается в Light",
                    tokens[*i].line,
                    tokens[*i].column,
                )),
            }
        }
        _ => Err(CssError::new(
            format!("неверное значение для {}: ожидается ключевое слово", prop),
            tokens[*i].line,
            tokens[*i].column,
        )),
    }
}

/// Разбирает `flex`: 1–3 значения — grow (число), shrink (число), basis (число/длина).
///
/// Значения канонизируются: `auto` → `1 1 auto`, `none` → `0 0 auto`,
/// `initial` → `0 1 auto`, `flex: 1 auto` → `1 1 auto`. Возвращает
/// канонический текст в `CssValue::Ident` (пробелы нормализованы).
pub fn parse_flex_value(tokens: &[Token], i: &mut usize) -> Result<CssValue, CssError> {
    let mut items: Vec<String> = Vec::new();
    for pos in 0..3usize {
        skip_ws(tokens, i);
        if at_eof(tokens, *i)
            || matches!(
                &tokens[*i].kind,
                TokenKind::Semicolon
                    | TokenKind::CloseBrace
                    | TokenKind::OpenBrace
                    | TokenKind::Bang
            )
        {
            break;
        }
        let allow_unit = pos == 2;
        let text = match &tokens[*i].kind {
            TokenKind::Number(text) => {
                let f = parse_f32(text, tokens, i)?;
                if pos < 2 && (!f.is_finite() || f < 0.0) {
                    return Err(CssError::new(
                        "неверное значение для flex: grow и shrink не могут быть отрицательными",
                        tokens[*i].line,
                        tokens[*i].column,
                    ));
                }
                let mut text = text.clone();
                *i += 1;
                skip_ws(tokens, i);
                match &tokens[*i].kind {
                    TokenKind::Ident(unit) if unit.eq_ignore_ascii_case("px") => {
                        if !allow_unit {
                            return Err(CssError::new(
                                "неверное значение для flex: grow и shrink не принимают единицы",
                                tokens[*i].line,
                                tokens[*i].column,
                            ));
                        }
                        text.push_str("px");
                        *i += 1;
                    }
                    TokenKind::Percent => {
                        if !allow_unit {
                            return Err(CssError::new(
                                "неверное значение для flex: grow и shrink не принимают единицы",
                                tokens[*i].line,
                                tokens[*i].column,
                            ));
                        }
                        text.push('%');
                        *i += 1;
                    }
                    _ => {}
                }
                text
            }
            TokenKind::Ident(name) => {
                let name = name.to_ascii_lowercase();
                match name.as_str() {
                    "auto" => {
                        *i += 1;
                        name
                    }
                    "none" | "initial" => {
                        if pos != 0 {
                            return Err(CssError::new(
                                "неверное значение для flex: none/initial допустимы только в одиночку",
                                tokens[*i].line,
                                tokens[*i].column,
                            ));
                        }
                        *i += 1;
                        name
                    }
                    _ => {
                        return Err(CssError::new(
                            format!("неверное значение для flex: {}", tokens[*i].text()),
                            tokens[*i].line,
                            tokens[*i].column,
                        ));
                    }
                }
            }
            _ => {
                return Err(CssError::new(
                    format!("неверное значение для flex: {}", tokens[*i].text()),
                    tokens[*i].line,
                    tokens[*i].column,
                ));
            }
        };
        items.push(text);
    }
    // Защита от 4-го значения.
    skip_ws(tokens, i);
    if !at_eof(tokens, *i)
        && (matches!(&tokens[*i].kind, TokenKind::Number(_) | TokenKind::Percent)
            || matches!(
                &tokens[*i].kind,
                TokenKind::Ident(name)
                    if name.eq_ignore_ascii_case("px") || name.eq_ignore_ascii_case("auto")
            ))
    {
        return Err(CssError::new(
            "неверное значение для flex: слишком много значений",
            tokens[*i].line,
            tokens[*i].column,
        ));
    }
    if items.is_empty() {
        return Err(CssError::new(
            "неверное значение для flex: пустое",
            tokens[*i].line,
            tokens[*i].column,
        ));
    }
    let canonical = canonicalize_flex(&items).ok_or_else(|| {
        CssError::new(
            format!("неверное значение для flex: {}", items.join(" ")),
            tokens[*i].line,
            tokens[*i].column,
        )
    })?;
    Ok(CssValue::Ident(canonical))
}

/// Канонизация значения `flex` в строку `<grow> <shrink> <basis>`.
///
/// `auto` → `1 1 auto`, `none` → `0 0 auto`, `initial` → `0 1 auto`;
/// два значения: второе `auto` → `<grow> 1 auto`, иначе
/// `<grow> <shrink> auto`; одно значение — число → `<grow> 1 auto`.
fn canonicalize_flex(items: &[String]) -> Option<String> {
    fn non_negative_number(s: &str) -> bool {
        s.parse::<f32>()
            .map(|f| f.is_finite() && f >= 0.0)
            .unwrap_or(false)
    }
    match items.len() {
        1 => match items[0].as_str() {
            "auto" => Some("1 1 auto".to_string()),
            "none" => Some("0 0 auto".to_string()),
            "initial" => Some("0 1 auto".to_string()),
            other if non_negative_number(other) => Some(format!("{other} 1 auto")),
            _ => None,
        },
        2 => {
            if !non_negative_number(&items[0]) {
                return None;
            }
            match items[1].as_str() {
                "auto" => Some(format!("{} 1 auto", items[0])),
                other if non_negative_number(other) => Some(format!("{} {} auto", items[0], other)),
                _ => None,
            }
        }
        3 => {
            if !non_negative_number(&items[0]) || !non_negative_number(&items[1]) {
                return None;
            }
            Some(items.join(" "))
        }
        _ => None,
    }
}

/// Разбирает `padding`/`margin`: 1–4 значения, каждое строго `px`
/// (безразмерное ноль допустимо и даёт `0px`).
/// Возвращает канонический текст в `CssValue::Ident`.
pub fn parse_edges_value(
    tokens: &[Token],
    i: &mut usize,
    prop: &str,
) -> Result<CssValue, CssError> {
    let mut items: Vec<String> = Vec::new();
    loop {
        skip_ws(tokens, i);
        if at_eof(tokens, *i)
            || matches!(
                &tokens[*i].kind,
                TokenKind::Semicolon
                    | TokenKind::CloseBrace
                    | TokenKind::OpenBrace
                    | TokenKind::Bang
            )
        {
            break;
        }
        let text = match &tokens[*i].kind {
            TokenKind::Number(text) => {
                let f = parse_f32(text, tokens, i)?;
                let mut text = text.clone();
                *i += 1;
                skip_ws(tokens, i);
                match &tokens[*i].kind {
                    TokenKind::Ident(name) if name.eq_ignore_ascii_case("px") => {
                        text.push_str("px");
                        *i += 1;
                    }
                    TokenKind::Percent => {
                        return Err(CssError::new(
                            format!("неверное значение для {}: ожидается px", prop),
                            tokens[*i].line,
                            tokens[*i].column,
                        ));
                    }
                    // Безразмерное ноль (`padding: 0`) — допустимо.
                    _ if f == 0.0 => {
                        text.push_str("px");
                    }
                    _ => {
                        return Err(CssError::new(
                            format!("неверное значение для {}: ожидается px", prop),
                            tokens[*i].line,
                            tokens[*i].column,
                        ));
                    }
                }
                text
            }
            _ => {
                return Err(CssError::new(
                    format!("неверное значение для {}: ожидается px", prop),
                    tokens[*i].line,
                    tokens[*i].column,
                ));
            }
        };
        items.push(text);
        if items.len() > 4 {
            return Err(CssError::new(
                format!("неверное значение для {}: слишком много значений", prop),
                tokens[*i].line,
                tokens[*i].column,
            ));
        }
    }
    if items.is_empty() {
        return Err(CssError::new(
            format!("неверное значение для {}: пустое", prop),
            tokens[*i].line,
            tokens[*i].column,
        ));
    }
    Ok(CssValue::Ident(items.join(" ")))
}

/// Конвертирует hex-цвет в `u32` (`0xRRGGBBAA`); alpha по умолчанию `0xFF`.
pub fn parse_hex_color(hex: &str) -> Option<u32> {
    fn hex_digit(s: &str) -> Option<u32> {
        u32::from_str_radix(s, 16).ok()
    }
    match hex.len() {
        3 => {
            // `#RGB` — каждая цифра дублируется: `#fff` → `#ffffff`.
            let r = hex_digit(&hex[0..1])? * 17;
            let g = hex_digit(&hex[1..2])? * 17;
            let b = hex_digit(&hex[2..3])? * 17;
            Some((r << 24) | (g << 16) | (b << 8) | 0xFF)
        }
        4 => {
            // `#RGBA` — каждая цифра дублируется: `#1234` → `#11223344`.
            let r = hex_digit(&hex[0..1])? * 17;
            let g = hex_digit(&hex[1..2])? * 17;
            let b = hex_digit(&hex[2..3])? * 17;
            let a = hex_digit(&hex[3..4])? * 17;
            Some((r << 24) | (g << 16) | (b << 8) | a)
        }
        6 => {
            let r = hex_digit(&hex[0..2])?;
            let g = hex_digit(&hex[2..4])?;
            let b = hex_digit(&hex[4..6])?;
            Some((r << 24) | (g << 16) | (b << 8) | 0xFF)
        }
        8 => {
            let r = hex_digit(&hex[0..2])?;
            let g = hex_digit(&hex[2..4])?;
            let b = hex_digit(&hex[4..6])?;
            let a = hex_digit(&hex[6..8])?;
            Some((r << 24) | (g << 16) | (b << 8) | a)
        }
        _ => None,
    }
}

/// Конвертирует текст числа в `f32` с позицией ошибки.
fn parse_f32(text: &str, tokens: &[Token], i: &usize) -> Result<f32, CssError> {
    text.parse::<f32>()
        .map_err(|_| CssError::new("неверное число", tokens[*i].line, tokens[*i].column))
}
