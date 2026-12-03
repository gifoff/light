//! Парсер CSS-подмножества Light.
//!
//! Грамматика:
//! ```text
//! stylesheet → rule*
//! rule       → selector_list { declaration* }
//! selector_list → complex (, complex)*
//! complex   → compound (combinator compound)*
//! combinator → > | whitespace (потомок)
//! compound  → (* | ident)? ( .ident | #ident )*
//! declaration → ident : value (!important)? ;
//! ```
//!
//! Комментарии `/* ... */` пропускаются везде. Пустой stylesheet допустим.
//! Все ошибки накапливаются в `Vec<CssError>` с позицией (строка, столбец).
//!
//! Последняя декларация в блоке может опускать `;` перед `}` или в конце
//! файла; между декларациями `;` обязателен.

use crate::ast::*;
use crate::error::CssError;
use crate::property::{
    at_eof, parse_align_value, parse_color, parse_edges_value, parse_flex_value, parse_full_length,
    parse_ident_value, parse_integer, parse_non_negative_number, parse_px_length, skip_ws,
    unsupported_hint,
};
use crate::selector::parse_selector_list;
use crate::tokenizer::{Token, TokenKind, tokenize};

/// Разбирает stylesheet.
///
/// Возвращает `Ok(Stylesheet)` без ошибок или `Err(Vec<CssError>)` со всеми
/// найденными ошибками (парсер не останавливается на первой ошибке, а
/// пытается синхронизироваться и продолжить сбор).
pub fn parse(input: &str) -> Result<Stylesheet, Vec<CssError>> {
    let (sheet, errors) = parse_inner(input);
    if errors.is_empty() {
        Ok(sheet)
    } else {
        Err(errors)
    }
}

/// Результат разбора: (возможный частичный) stylesheet и все найденные ошибки.
#[derive(Debug, Clone, PartialEq)]
pub struct ParseOutcome {
    /// Stylesheet (может быть частичным после recovery).
    pub stylesheet: Stylesheet,
    /// Все найденные ошибки разбора.
    pub errors: Vec<CssError>,
}

/// Разбирает stylesheet с восстановлением (recovery).
///
/// Всегда возвращает `ParseOutcome` — максимум валидных правил из
/// повреждённого входа: несогласованные участки (at-правила, обрывы,
/// неизвестные свойства) пропускаются, а не вызывают паник. Ошибки
/// возвращаются вместе с stylesheet.
pub fn parse_recover(input: &str) -> ParseOutcome {
    let (sheet, errors) = parse_inner(input);
    ParseOutcome {
        stylesheet: sheet,
        errors,
    }
}

/// Разбирает stylesheet, возвращая `(Stylesheet, Vec<CssError>)`.
fn parse_inner(input: &str) -> (Stylesheet, Vec<CssError>) {
    let tokens = tokenize(input);
    let mut errors: Vec<CssError> = Vec::new();
    let mut rules: Vec<Rule> = Vec::new();
    let mut i = 0usize;

    while i < tokens.len() {
        skip_ws(&tokens, &mut i);
        if at_eof(&tokens, i) {
            break;
        }
        // Лишние `;`/`}` на уровне stylesheet — пропускаем без ошибки
        // (блок уже закрыт, а лишняя `;` — просто шум).
        if matches!(tokens[i].kind, TokenKind::Semicolon | TokenKind::CloseBrace) {
            i += 1;
            continue;
        }

        let rule = match recover_rule(&tokens, &mut i, &mut errors, rules.len() as u32) {
            Some(rule) => rule,
            None => continue,
        };
        rules.push(rule);
    }

    (Stylesheet { rules }, errors)
}

/// Разбирает одно правило: `selector { declaration* }`.
///
/// Возвращает `None`, если правило не удалось разобрать (ошибка уже
/// записана в `errors`, индекс синхронизирован: всегда продвигается
/// вперёд, зацикливание невозможно).
fn recover_rule(
    tokens: &[Token],
    i: &mut usize,
    errors: &mut Vec<CssError>,
    order: u32,
) -> Option<Rule> {
    let selectors = match parse_selector_list(tokens, i, errors) {
        Some(selectors) => selectors,
        None => {
            // At-rule (`@media`, `@import`, ...): пропускаем блок целиком
            // (если есть) или до `;` (если at-rule без блока).
            if matches!(tokens[*i].kind, TokenKind::At) {
                skip_at_rule(tokens, i);
                return None;
            }
            // Ошибка в селекторе: пропускаем до `;` (потребляем) или до
            // следующего блока `{ ... }` (пропускаем целиком), чтобы
            // не дёргать лишние ошибки из тела блока и сохранить
            // последующие валидные правила.
            skip_to_semicolon_or_block(tokens, i);
            return None;
        }
    };

    skip_ws(tokens, i);
    if !is_open_brace(tokens, *i) {
        errors.push(CssError::new(
            "ожидается '{'",
            tokens[*i].line,
            tokens[*i].column,
        ));
        skip_to_semicolon_or_block(tokens, i);
        return None;
    }
    *i += 1;

    let declarations = parse_declarations(tokens, i, errors);

    skip_ws(tokens, i);
    if !is_close_brace(tokens, *i) {
        errors.push(CssError::new(
            "ожидается '}'",
            tokens[*i].line,
            tokens[*i].column,
        ));
        skip_to_brace(tokens, i);
        return None;
    }
    *i += 1;

    Some(Rule {
        selectors,
        declarations,
        order,
    })
}

/// Блок объявлений: `declaration*`.
fn parse_declarations(
    tokens: &[Token],
    i: &mut usize,
    errors: &mut Vec<CssError>,
) -> Vec<Declaration> {
    let mut declarations: Vec<Declaration> = Vec::new();
    loop {
        skip_ws(tokens, i);
        if is_close_brace(tokens, *i) {
            break;
        }
        if at_eof(tokens, *i) {
            // Ошибка «ожидается '}'» будет сообщена парсером на верхнем уровне.
            break;
        }
        if is_open_brace(tokens, *i) {
            // Лишняя `{` внутри блока — обрыв; синхронизация до `}` и
            // ошибка «ожидается '}'» сообщаются на верхнем уровне.
            // Без этого `skip_to_semicolon_or_brace` не продвигал бы
            // индекс и парсер зациклился.
            break;
        }

        let property = match &tokens[*i].kind {
            TokenKind::Ident(name) => match Property::from_name(name) {
                Some(prop) => prop,
                None => {
                    let message = match unsupported_hint(name) {
                        Some(hint) => format!("неизвестное свойство: {} ({hint})", name),
                        None => format!("неизвестное свойство: {}", name),
                    };
                    errors.push(CssError::new(message, tokens[*i].line, tokens[*i].column));
                    *i += 1;
                    skip_to_semicolon_or_brace(tokens, i);
                    continue;
                }
            },
            _ => {
                errors.push(CssError::new(
                    "ожидается имя свойства",
                    tokens[*i].line,
                    tokens[*i].column,
                ));
                skip_to_semicolon_or_brace(tokens, i);
                continue;
            }
        };
        *i += 1;

        skip_ws(tokens, i);
        if !is_colon(tokens, *i) {
            errors.push(CssError::new(
                "ожидается ':'",
                tokens[*i].line,
                tokens[*i].column,
            ));
            skip_to_semicolon_or_brace(tokens, i);
            continue;
        }
        *i += 1;

        skip_ws(tokens, i);
        let value = match parse_declaration_value(property, tokens, i) {
            Ok(value) => value,
            Err(err) => {
                errors.push(err);
                skip_to_semicolon_or_brace(tokens, i);
                continue;
            }
        };

        let mut important = false;
        skip_ws(tokens, i);
        if is_bang(tokens, *i) {
            *i += 1;
            skip_ws(tokens, i);
            let important_word = matches!(
                &tokens[*i].kind,
                TokenKind::Ident(name) if name.eq_ignore_ascii_case("important")
            );
            if !important_word {
                errors.push(CssError::new(
                    "ожидается important после !",
                    tokens[*i].line,
                    tokens[*i].column,
                ));
                skip_to_semicolon_or_brace(tokens, i);
                continue;
            }
            *i += 1;
            important = true;
        }

        skip_ws(tokens, i);
        if is_semicolon(tokens, *i) {
            *i += 1;
        } else if is_close_brace(tokens, *i) || at_eof(tokens, *i) {
            // Последняя декларация может опускать `;` перед `}` или в конце
            // файла.
        } else {
            errors.push(CssError::new(
                "ожидается ';'",
                tokens[*i].line,
                tokens[*i].column,
            ));
            skip_to_semicolon_or_brace(tokens, i);
            continue;
        }

        declarations.push(Declaration {
            property,
            value,
            important,
        });
    }
    declarations
}

/// Разбор значения в зависимости от свойства.
fn parse_declaration_value(
    property: Property,
    tokens: &[Token],
    i: &mut usize,
) -> Result<CssValue, CssError> {
    match property {
        Property::Width
        | Property::Height
        | Property::MinWidth
        | Property::MinHeight
        | Property::MaxWidth
        | Property::MaxHeight => parse_full_length(tokens, i),
        Property::Top
        | Property::Right
        | Property::Bottom
        | Property::Left
        | Property::FontSize
        | Property::BorderWidth
        | Property::PaddingTop
        | Property::PaddingRight
        | Property::PaddingBottom
        | Property::PaddingLeft
        | Property::MarginTop
        | Property::MarginRight
        | Property::MarginBottom
        | Property::MarginLeft => parse_px_length(tokens, i),
        Property::FlexGrow => parse_non_negative_number(tokens, i, "flex-grow"),
        Property::FlexShrink => parse_non_negative_number(tokens, i, "flex-shrink"),
        Property::Flex => parse_flex_value(tokens, i),
        Property::Padding => parse_edges_value(tokens, i, "padding"),
        Property::Margin => parse_edges_value(tokens, i, "margin"),
        Property::Position => parse_ident_value(
            tokens,
            i,
            &["static", "relative", "flow", "absolute"],
            "position",
        ),
        Property::Overflow | Property::OverflowX | Property::OverflowY => parse_ident_value(
            tokens,
            i,
            &["visible", "hidden", "auto", "scroll"],
            "overflow",
        ),
        Property::WhiteSpace => parse_ident_value(tokens, i, &["normal", "nowrap"], "white-space"),
        Property::JustifyContent => parse_align_value(tokens, i, "justify-content"),
        Property::AlignItems => parse_align_value(tokens, i, "align-items"),
        Property::Color
        | Property::Background
        | Property::BackgroundColor
        | Property::BorderColor => parse_color(tokens, i),
        Property::ZIndex => parse_integer(tokens, i),
        Property::PointerEvents => {
            parse_ident_value(tokens, i, &["none", "auto"], "pointer-events")
        }
    }
}

fn is_open_brace(tokens: &[Token], i: usize) -> bool {
    matches!(
        tokens.get(i),
        Some(Token {
            kind: TokenKind::OpenBrace,
            ..
        })
    )
}

fn is_close_brace(tokens: &[Token], i: usize) -> bool {
    matches!(
        tokens.get(i),
        Some(Token {
            kind: TokenKind::CloseBrace,
            ..
        })
    )
}

fn is_colon(tokens: &[Token], i: usize) -> bool {
    matches!(
        tokens.get(i),
        Some(Token {
            kind: TokenKind::Colon,
            ..
        })
    )
}

fn is_semicolon(tokens: &[Token], i: usize) -> bool {
    matches!(
        tokens.get(i),
        Some(Token {
            kind: TokenKind::Semicolon,
            ..
        })
    )
}

fn is_bang(tokens: &[Token], i: usize) -> bool {
    matches!(
        tokens.get(i),
        Some(Token {
            kind: TokenKind::Bang,
            ..
        })
    )
}

/// Пропускает токены до `;` (которая потребляется) или до следующего
/// блока `{ ... }` (который пропускается целиком).
///
/// Используется при синхронизации после ошибки в селекторе: сломанный
/// участок выбрасывается без разбора его содержимого (без лишних ошибок),
/// а последующие валидные правила сохраняются. Останавливается на `Eof`
/// и не выходит за конец массива токенов.
fn skip_to_semicolon_or_block(tokens: &[Token], i: &mut usize) {
    while *i < tokens.len() {
        match &tokens[*i].kind {
            TokenKind::Semicolon => {
                *i += 1;
                return;
            }
            TokenKind::OpenBrace => {
                // `i` указывает на `{` — `skip_block` потребляет его и
                // закрывающую скобку.
                skip_block(tokens, i);
                return;
            }
            TokenKind::CloseBrace | TokenKind::Eof => return,
            _ => *i += 1,
        }
    }
}

/// Пропускает токены до `;` (которая потребляется) или `}`.
///
/// Останавливается на `Eof` и не выходит за конец массива токенов.
fn skip_to_semicolon_or_brace(tokens: &[Token], i: &mut usize) {
    while *i < tokens.len() {
        match &tokens[*i].kind {
            TokenKind::Semicolon => {
                *i += 1;
                return;
            }
            TokenKind::CloseBrace => return,
            TokenKind::Eof => return,
            _ => *i += 1,
        }
    }
}

/// Пропускает токены до любой скобки.
///
/// Останавливается на `Eof` и не выходит за конец массива токенов.
fn skip_to_brace(tokens: &[Token], i: &mut usize) {
    while *i < tokens.len() {
        match &tokens[*i].kind {
            TokenKind::OpenBrace | TokenKind::CloseBrace => return,
            TokenKind::Eof => return,
            _ => *i += 1,
        }
    }
}

/// Пропускает at-rule.
///
/// Если at-rule имеет блок (`{ ... }`) — пропускаем его целиком, включая
/// вложенные блоки; иначе — до `;` (граница at-rule без блока).
fn skip_at_rule(tokens: &[Token], i: &mut usize) {
    let mut j = *i;
    while j < tokens.len() {
        match &tokens[j].kind {
            TokenKind::OpenBrace => {
                // `j` указывает на `{` — `skip_block` потребляет его и
                // закрывающую скобку.
                skip_block(tokens, &mut j);
                *i = j;
                return;
            }
            TokenKind::Semicolon => {
                *i = j + 1;
                return;
            }
            TokenKind::Eof => {
                *i = j;
                return;
            }
            _ => j += 1,
        }
    }
}

/// Пропускает блок `{ ... }` целиком; `i` указывает на открывающую скобку.
///
/// Каждый проход цикла обязательно продвигает индекс вперёд, поэтому
/// зацикливание невозможно.
fn skip_block(tokens: &[Token], i: &mut usize) {
    let mut depth = 0usize;
    while *i < tokens.len() {
        match &tokens[*i].kind {
            TokenKind::OpenBrace => {
                depth += 1;
                *i += 1;
            }
            TokenKind::CloseBrace => {
                depth = depth.saturating_sub(1);
                *i += 1;
                if depth == 0 {
                    return;
                }
            }
            TokenKind::Eof => return,
            _ => *i += 1,
        }
    }
}
