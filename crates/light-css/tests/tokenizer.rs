//! Токенизатор: проверка последовательности токенов и их позиций.

use light_css::tokenizer::{Token, TokenKind, tokenize};

fn kinds(tokens: Vec<Token>) -> Vec<TokenKind> {
    tokens.into_iter().map(|t| t.kind).collect()
}

#[test]
fn tokenize_simple_rule() {
    let tokens = tokenize("div { color: #fff; }");
    assert_eq!(
        kinds(tokens),
        vec![
            TokenKind::Ident("div".into()),
            TokenKind::Ws,
            TokenKind::OpenBrace,
            TokenKind::Ws,
            TokenKind::Ident("color".into()),
            TokenKind::Colon,
            TokenKind::Ws,
            TokenKind::Hash("fff".into()),
            TokenKind::Semicolon,
            TokenKind::Ws,
            TokenKind::CloseBrace,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn tokenize_comments_are_skipped() {
    let tokens = tokenize("div {/* c1 */ color: #000; /* c2 */ }");
    assert!(
        tokens
            .iter()
            .all(|t| !matches!(t.kind, TokenKind::Unknown(_)))
    );
    assert_eq!(
        kinds(tokens),
        vec![
            TokenKind::Ident("div".into()),
            TokenKind::Ws,
            TokenKind::OpenBrace,
            TokenKind::Ws,
            TokenKind::Ident("color".into()),
            TokenKind::Colon,
            TokenKind::Ws,
            TokenKind::Hash("000".into()),
            TokenKind::Semicolon,
            TokenKind::Ws,
            TokenKind::CloseBrace,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn tokenize_comment_between_tokens() {
    // Комментарий между токенами считается белым пространством.
    assert_eq!(
        kinds(tokenize("div/* c */span")),
        vec![
            TokenKind::Ident("div".into()),
            TokenKind::Ws,
            TokenKind::Ident("span".into()),
            TokenKind::Eof,
        ]
    );
}

#[test]
fn tokenize_ws_coalesced() {
    let tokens = tokenize("div   \n\t span");
    assert_eq!(
        kinds(tokens),
        vec![
            TokenKind::Ident("div".into()),
            TokenKind::Ws,
            TokenKind::Ident("span".into()),
            TokenKind::Eof,
        ]
    );
}

#[test]
fn tokenize_hash_and_class() {
    let tokens = tokenize("#main .card");
    assert_eq!(
        kinds(tokens),
        vec![
            TokenKind::Hash("main".into()),
            TokenKind::Ws,
            TokenKind::Class("card".into()),
            TokenKind::Eof,
        ]
    );
}

#[test]
fn tokenize_numbers() {
    assert_eq!(
        kinds(tokenize("1.5 .5 -3 4")),
        vec![
            TokenKind::Number("1.5".into()),
            TokenKind::Ws,
            TokenKind::Number(".5".into()),
            TokenKind::Ws,
            TokenKind::Number("-3".into()),
            TokenKind::Ws,
            TokenKind::Number("4".into()),
            TokenKind::Eof,
        ]
    );
}

#[test]
fn tokenize_percent_and_units() {
    assert_eq!(
        kinds(tokenize("50% 10px auto")),
        vec![
            TokenKind::Number("50".into()),
            TokenKind::Percent,
            TokenKind::Ws,
            TokenKind::Number("10".into()),
            TokenKind::Ident("px".into()),
            TokenKind::Ws,
            TokenKind::Ident("auto".into()),
            TokenKind::Eof,
        ]
    );
}

#[test]
fn tokenize_line_column() {
    let tokens = tokenize("a {\n  color: #000;\n}");
    // "color" — строка 2, столбец 3
    let color = tokens
        .iter()
        .find(|t| matches!(&t.kind, TokenKind::Ident(s) if s == "color"))
        .unwrap();
    assert_eq!((color.line, color.column), (2, 3));
    // "}" — строка 3, столбец 1
    let close = tokens
        .iter()
        .find(|t| t.kind == TokenKind::CloseBrace)
        .unwrap();
    assert_eq!((close.line, close.column), (3, 1));
}

#[test]
fn tokenize_unterminated_comment_and_string() {
    let tokens = tokenize("div { color: \"abc");
    assert!(matches!(
        tokens[tokens.len() - 2].kind,
        TokenKind::String(ref s) if s == "abc"
    ));
    assert!(matches!(tokens.last().unwrap().kind, TokenKind::Eof));
}

#[test]
fn tokenize_strings() {
    // Завершённая строка: содержимое без кавычек.
    let tokens = tokenize("\"abc\"");
    assert_eq!(
        kinds(tokens),
        vec![TokenKind::String("abc".into()), TokenKind::Eof]
    );
    // Пустая строка.
    let tokens = tokenize("\"\"");
    assert_eq!(
        kinds(tokens),
        vec![TokenKind::String("".into()), TokenKind::Eof]
    );
    // Пространство внутри строки сохраняется.
    let tokens = tokenize("'a b'");
    assert_eq!(
        kinds(tokens),
        vec![TokenKind::String("a b".into()), TokenKind::Eof]
    );
    // Незавершённая строка: до конца входа.
    let tokens = tokenize("\"abc");
    assert_eq!(
        kinds(tokens),
        vec![TokenKind::String("abc".into()), TokenKind::Eof]
    );
}

#[test]
fn tokenize_bom_stripped() {
    // BOM (U+FEFF) в начале текста срезается: токены начинаются с `div`.
    let tokens = tokenize("\u{FEFF}div { color: #000; }");
    assert_eq!(
        kinds(tokens),
        vec![
            TokenKind::Ident("div".into()),
            TokenKind::Ws,
            TokenKind::OpenBrace,
            TokenKind::Ws,
            TokenKind::Ident("color".into()),
            TokenKind::Colon,
            TokenKind::Ws,
            TokenKind::Hash("000".into()),
            TokenKind::Semicolon,
            TokenKind::Ws,
            TokenKind::CloseBrace,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn tokenize_unknown_chars() {
    let tokens = tokenize("div + span");
    assert_eq!(
        kinds(tokens),
        vec![
            TokenKind::Ident("div".into()),
            TokenKind::Ws,
            TokenKind::Unknown('+'),
            TokenKind::Ws,
            TokenKind::Ident("span".into()),
            TokenKind::Eof,
        ]
    );
}
