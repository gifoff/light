//! Лексика выражений: токенизация, переполнение чисел на этапе лексики и
//! разрешённые строковые экранирований.

use std::str::FromStr;

use super::ExprError;

/// Тип токена выражения.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Token {
    Ident(String),
    /// Целое число (уже парсено; переполнение — ошибка лексика).
    Number(i64),
    /// Строка (экранирования уже разрешены).
    Str(String),
    LParen,
    RParen,
    Comma,
    Dot,
    Plus,
    Minus,
    Mul,
    Div,
    Rem,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    Not,
    Question,
    Colon,
}

/// Разбивает выражение на токены. Любое неизвестное символ — [`ExprError::Malformed`].
pub(super) fn lex(raw: &str) -> Result<Vec<Token>, ExprError> {
    let chars: Vec<char> = raw.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            ' ' | '\t' | '\n' | '\r' => i += 1,
            '"' => {
                let (s, next) = lex_string(&chars, i)?;
                tokens.push(Token::Str(s));
                i = next;
            }
            '0'..='9' => {
                let start = i;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
                let text: String = chars[start..i].iter().collect();
                let n = i64::from_str(&text).map_err(|_| ExprError::Overflow)?;
                tokens.push(Token::Number(n));
            }
            'a'..='z' | 'A'..='Z' | '_' => {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                tokens.push(Token::Ident(chars[start..i].iter().collect()));
            }
            '(' => {
                tokens.push(Token::LParen);
                i += 1;
            }
            ')' => {
                tokens.push(Token::RParen);
                i += 1;
            }
            ',' => {
                tokens.push(Token::Comma);
                i += 1;
            }
            '.' => {
                tokens.push(Token::Dot);
                i += 1;
            }
            '+' => {
                tokens.push(Token::Plus);
                i += 1;
            }
            '-' => {
                tokens.push(Token::Minus);
                i += 1;
            }
            '*' => {
                tokens.push(Token::Mul);
                i += 1;
            }
            '/' => {
                tokens.push(Token::Div);
                i += 1;
            }
            '%' => {
                tokens.push(Token::Rem);
                i += 1;
            }
            '=' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token::Eq);
                    i += 2;
                } else {
                    return Err(ExprError::Malformed("'=' должен быть '=='".to_owned()));
                }
            }
            '!' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token::Ne);
                    i += 2;
                } else {
                    tokens.push(Token::Not);
                    i += 1;
                }
            }
            '<' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token::Le);
                    i += 2;
                } else {
                    tokens.push(Token::Lt);
                    i += 1;
                }
            }
            '>' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token::Ge);
                    i += 2;
                } else {
                    tokens.push(Token::Gt);
                    i += 1;
                }
            }
            '&' => {
                if i + 1 < chars.len() && chars[i + 1] == '&' {
                    tokens.push(Token::And);
                    i += 2;
                } else {
                    return Err(ExprError::Malformed("'&' должен быть '&&'".to_owned()));
                }
            }
            '|' => {
                if i + 1 < chars.len() && chars[i + 1] == '|' {
                    tokens.push(Token::Or);
                    i += 2;
                } else {
                    return Err(ExprError::Malformed("'|' должен быть '||'".to_owned()));
                }
            }
            '?' => {
                tokens.push(Token::Question);
                i += 1;
            }
            ':' => {
                tokens.push(Token::Colon);
                i += 1;
            }
            _ => return Err(ExprError::Malformed(format!("неожиданный символ '{}'", c))),
        }
    }
    Ok(tokens)
}

/// Читаем строковый литерал, начинающийся с кавычки на индексе `i`.
fn lex_string(chars: &[char], i: usize) -> Result<(String, usize), ExprError> {
    let mut s = String::new();
    let mut j = i + 1;
    while j < chars.len() {
        let c = chars[j];
        if c == '\\' {
            j += 1;
            if j >= chars.len() {
                return Err(ExprError::Malformed(
                    "незавершенная экранирующая последовательность".to_owned(),
                ));
            }
            let e = chars[j];
            match e {
                'n' => s.push('\n'),
                't' => s.push('\t'),
                'r' => s.push('\r'),
                '0' => s.push('\0'),
                '"' => s.push('"'),
                '\\' => s.push('\\'),
                'u' => {
                    // `\u{...}`
                    let mut k = j + 1;
                    if k < chars.len() && chars[k] == '{' {
                        k += 1;
                        let start = k;
                        while k < chars.len() && chars[k] != '}' {
                            k += 1;
                        }
                        if k >= chars.len() {
                            return Err(ExprError::Malformed("незавершенный \\u{...}".to_owned()));
                        }
                        let hex: String = chars[start..k].iter().collect();
                        let cp = u32::from_str_radix(&hex, 16).ok().ok_or_else(|| {
                            ExprError::Malformed("невалидный \\u{...}".to_owned())
                        })?;
                        let ch = char::from_u32(cp).ok_or_else(|| {
                            ExprError::Malformed("невалидный \\u{...}".to_owned())
                        })?;
                        s.push(ch);
                        j = k;
                    } else {
                        return Err(ExprError::Malformed(
                            "невалидная экранирующая последовательность".to_owned(),
                        ));
                    }
                }
                _ => {
                    return Err(ExprError::Malformed(format!(
                        "невалидная экранирующая последовательность '\\{e}'"
                    )));
                }
            }
            j += 1;
        } else if c == '"' {
            return Ok((s, j + 1));
        } else {
            s.push(c);
            j += 1;
        }
    }
    Err(ExprError::Malformed("незавершенная строка".to_owned()))
}
