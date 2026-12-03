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

use crate::ast::*;
use crate::error::CssError;
use crate::property::{
    at_eof, parse_color, parse_edges_value, parse_flex_value, parse_full_length, parse_ident_value,
    parse_integer, parse_number, parse_px_length, skip_ws, unsupported_with_direction_hint,
};
use crate::selector::parse_selector_list;
use crate::tokenizer::{Token, TokenKind, tokenize};

/// Разбирает stylesheet.
///
/// Возвращает `Ok(Stylesheet)` без ошибок или `Err(Vec<CssError>)` со всеми
/// найденными ошибками (парсер не останавливается на первой ошибке, а
/// пытается синхронизироваться и продолжить сбор).
pub fn parse(input: &str) -> Result<Stylesheet, Vec<CssError>> {
    let tokens = tokenize(input);
    let mut errors: Vec<CssError> = Vec::new();
    let mut rules: Vec<Rule> = Vec::new();
    let mut i = 0usize;

    while i < tokens.len() {
        skip_ws(&tokens, &mut i);
        if at_eof(&tokens, i) {
            break;
        }

        let selectors = match parse_selector_list(&tokens, &mut i, &mut errors) {
            Some(selectors) => selectors,
            None => {
                let before = i;
                skip_to_brace(&tokens, &mut i);
                // Если не продвинулись (например, стоим сразу на скобке),
                // сдвигаем на один токен, чтобы не застрять в бесконечном цикле.
                if i == before {
                    i += 1;
                }
                continue;
            }
        };

        skip_ws(&tokens, &mut i);
        if !is_open_brace(&tokens, i) {
            errors.push(CssError::new(
                "ожидается '{'",
                tokens[i].line,
                tokens[i].column,
            ));
            skip_to_brace(&tokens, &mut i);
            continue;
        }
        i += 1;

        let declarations = parse_declarations(&tokens, &mut i, &mut errors);

        skip_ws(&tokens, &mut i);
        if !is_close_brace(&tokens, i) {
            errors.push(CssError::new(
                "ожидается '}'",
                tokens[i].line,
                tokens[i].column,
            ));
            skip_to_brace(&tokens, &mut i);
            continue;
        }
        i += 1;

        rules.push(Rule {
            selectors,
            declarations,
            order: rules.len() as u32,
        });
    }

    if errors.is_empty() {
        Ok(Stylesheet { rules })
    } else {
        Err(errors)
    }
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

        let property = match &tokens[*i].kind {
            TokenKind::Ident(name) => match Property::from_name(name) {
                Some(prop) => prop,
                None => {
                    let msg = if unsupported_with_direction_hint(name) {
                        format!(
                            "неизвестное свойство: {} (структура (Row/Column) задаётся атрибутом direction)",
                            name
                        )
                    } else {
                        format!("неизвестное свойство: {}", name)
                    };
                    errors.push(CssError::new(msg, tokens[*i].line, tokens[*i].column));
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
                TokenKind::Ident(name) if name == "important"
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
        Property::FlexGrow | Property::FlexShrink => parse_number(tokens, i),
        Property::Flex => parse_flex_value(tokens, i),
        Property::Padding => parse_edges_value(tokens, i, "padding"),
        Property::Margin => parse_edges_value(tokens, i, "margin"),
        Property::Position => parse_ident_value(tokens, i, &["static", "absolute"], "position"),
        Property::Overflow | Property::OverflowX | Property::OverflowY => parse_ident_value(
            tokens,
            i,
            &["visible", "hidden", "auto", "scroll"],
            "overflow",
        ),
        Property::WhiteSpace => parse_ident_value(tokens, i, &["normal", "nowrap"], "white-space"),
        Property::JustifyContent => {
            parse_ident_value(tokens, i, &["start", "center", "end"], "justify-content")
        }
        Property::AlignItems => {
            parse_ident_value(tokens, i, &["start", "center", "end"], "align-items")
        }
        Property::Color
        | Property::Background
        | Property::BackgroundColor
        | Property::BorderColor => parse_color(tokens, i),
        Property::ZIndex => parse_integer(tokens, i),
        Property::Visibility => parse_ident_value(tokens, i, &["visible", "hidden"], "visibility"),
        Property::PointerEvents => {
            parse_ident_value(tokens, i, &["visible", "hidden"], "pointer-events")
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

/// Пропускает токены до `;` (которая потребляется) или `}`.
fn skip_to_semicolon_or_brace(tokens: &[Token], i: &mut usize) {
    while *i < tokens.len() {
        match &tokens[*i].kind {
            TokenKind::Semicolon => {
                *i += 1;
                return;
            }
            TokenKind::CloseBrace => return,
            _ => *i += 1,
        }
    }
}

/// Пропускает токены до любой скобки.
fn skip_to_brace(tokens: &[Token], i: &mut usize) {
    while *i < tokens.len() {
        if matches!(
            &tokens[*i].kind,
            TokenKind::OpenBrace | TokenKind::CloseBrace
        ) {
            return;
        }
        *i += 1;
    }
}
