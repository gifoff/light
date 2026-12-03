//! Разбор селекторов: списки селекторов, сложные и составные селекторы.
//!
//! Грамматика:
//! ```text
//! selector_list -> complex (, complex)*
//! complex       -> compound (combinator compound)*
//! combinator    -> > | whitespace (потомок)
//! compound      -> (* | ident)? ( .ident | #ident )*
//! ```

use crate::ast::{Combinator, Compound, Selector, Specificity};
use crate::error::CssError;
use crate::property::skip_ws;
use crate::tokenizer::{Token, TokenKind};

/// Список селекторов: `complex (, complex)*`.
pub fn parse_selector_list(
    tokens: &[Token],
    i: &mut usize,
    errors: &mut Vec<CssError>,
) -> Option<Vec<Selector>> {
    let mut selectors = Vec::new();
    loop {
        let selector = parse_complex_selector(tokens, i, errors)?;
        selectors.push(selector);
        skip_ws(tokens, i);
        if is_comma(tokens, *i) {
            *i += 1;
            skip_ws(tokens, i);
        } else {
            break;
        }
    }
    Some(selectors)
}

/// Сложный селектор: `compound (combinator compound)*`.
fn parse_complex_selector(
    tokens: &[Token],
    i: &mut usize,
    errors: &mut Vec<CssError>,
) -> Option<Selector> {
    let mut parts: Vec<Compound> = Vec::new();
    let mut combinators: Vec<Combinator> = Vec::new();
    let mut specificity = Specificity::ZERO;

    loop {
        let (compound, spec) = parse_compound(tokens, i, errors)?;
        parts.push(compound);
        specificity.ids += spec.ids;
        specificity.classes += spec.classes;
        specificity.types += spec.types;

        match &tokens[*i].kind {
            TokenKind::Ws => {
                if *i + 1 < tokens.len() && matches!(tokens[*i + 1].kind, TokenKind::Greater) {
                    // Пробел перед `>` — лишь разделитель, комбинатор — child.
                    *i += 2;
                    combinators.push(Combinator::Child);
                } else if *i + 1 < tokens.len() && is_compound_start(&tokens[*i + 1]) {
                    // Пробел — комбинатор потомка.
                    *i += 1;
                    combinators.push(Combinator::Descendant);
                } else if *i + 1 < tokens.len() && is_sibling_combinator(&tokens[*i + 1]) {
                    // `+` или `~` после отступа — неподдерживаемый комбинатор.
                    errors.push(CssError::new(
                        "не поддерживаются комбинаторы + и ~",
                        tokens[*i + 1].line,
                        tokens[*i + 1].column,
                    ));
                    return None;
                } else {
                    // Пробел перед `,`, `{` и т.д. — просто отступ.
                    *i += 1;
                    break;
                }
            }
            TokenKind::Greater => {
                *i += 1;
                combinators.push(Combinator::Child);
            }
            TokenKind::Unknown(c) if *c == '+' || *c == '~' => {
                errors.push(CssError::new(
                    "не поддерживаются комбинаторы + и ~",
                    tokens[*i].line,
                    tokens[*i].column,
                ));
                return None;
            }
            _ => break,
        }
    }

    Some(Selector {
        parts,
        combinators,
        specificity,
    })
}

/// Составной селектор: `(* | ident)? (.ident | #ident)*`.
fn parse_compound(
    tokens: &[Token],
    i: &mut usize,
    errors: &mut Vec<CssError>,
) -> Option<(Compound, Specificity)> {
    skip_ws(tokens, i);
    let mut tag: Option<String> = None;
    let mut id: Option<String> = None;
    let mut classes: Vec<String> = Vec::new();
    let mut universal = false;
    let mut spec = Specificity::ZERO;

    loop {
        match &tokens[*i].kind {
            TokenKind::Asterisk => {
                if universal || tag.is_some() {
                    errors.push(CssError::new(
                        "универсальный селектор не может сочетаться с тегом",
                        tokens[*i].line,
                        tokens[*i].column,
                    ));
                    return None;
                }
                universal = true;
                // `*` не увеличивает специфичность: `*` → (0,0,0),
                // `*.a` → (0,1,0), `*#id` → (1,0,0).
                *i += 1;
            }
            TokenKind::Ident(name) => {
                if tag.is_some() {
                    errors.push(CssError::new(
                        "неверный селектор: ожидается класс или id после тега",
                        tokens[*i].line,
                        tokens[*i].column,
                    ));
                    return None;
                }
                if universal {
                    errors.push(CssError::new(
                        "универсальный селектор не может сочетаться с тегом",
                        tokens[*i].line,
                        tokens[*i].column,
                    ));
                    return None;
                }
                tag = Some(name.clone());
                spec.types += 1;
                *i += 1;
            }
            TokenKind::Class(name) => {
                classes.push(name.clone());
                spec.classes += 1;
                *i += 1;
            }
            TokenKind::Hash(name) => {
                if id.is_some() {
                    errors.push(CssError::new(
                        "неверный селектор: несколько id в одном составном селекторе",
                        tokens[*i].line,
                        tokens[*i].column,
                    ));
                    return None;
                }
                id = Some(name.clone());
                spec.ids += 1;
                *i += 1;
            }
            TokenKind::Colon => {
                errors.push(CssError::new(
                    "не поддерживаются псевдоклассы (например, :hover)",
                    tokens[*i].line,
                    tokens[*i].column,
                ));
                return None;
            }
            TokenKind::LBracket => {
                errors.push(CssError::new(
                    "не поддерживаются атрибутные селекторы (например, [type=...])",
                    tokens[*i].line,
                    tokens[*i].column,
                ));
                return None;
            }
            TokenKind::Unknown(c) if *c == '+' || *c == '~' => {
                errors.push(CssError::new(
                    "не поддерживаются комбинаторы + и ~",
                    tokens[*i].line,
                    tokens[*i].column,
                ));
                return None;
            }
            TokenKind::At => {
                errors.push(CssError::new(
                    "не поддерживаются at-правила (@media, @import)",
                    tokens[*i].line,
                    tokens[*i].column,
                ));
                return None;
            }
            _ => break,
        }
    }

    if tag.is_none() && id.is_none() && classes.is_empty() && !universal {
        errors.push(CssError::new(
            "ожидается селектор (тег, класс или id)",
            tokens[*i].line,
            tokens[*i].column,
        ));
        return None;
    }

    Some((
        Compound {
            tag,
            id,
            classes,
            universal,
        },
        spec,
    ))
}

fn is_comma(tokens: &[Token], i: usize) -> bool {
    matches!(
        tokens.get(i),
        Some(Token {
            kind: TokenKind::Comma,
            ..
        })
    )
}

fn is_compound_start(token: &Token) -> bool {
    matches!(
        token.kind,
        TokenKind::Asterisk | TokenKind::Ident(_) | TokenKind::Class(_) | TokenKind::Hash(_)
    )
}

fn is_sibling_combinator(token: &Token) -> bool {
    matches!(
        token.kind,
        TokenKind::Unknown('+') | TokenKind::Unknown('~')
    )
}
