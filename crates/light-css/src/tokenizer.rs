//! CSS-токенизатор: превращает текст stylesheet в последовательность токенов
//! с позицией (1-based строка/столбец) первого символа каждого токена.
//!
//! Токенизатор контекстно-независим: решение, какой токен выдавать, зависит
//! только от текущего и следующего символа, а не от контекста разбора:
//! * `#` + идентификатор → `Hash` (парсер решает: id или цвет);
//! * `.` + цифра → число (`0.5`), `.` + имя → класс (`.card`);
//! * `-` + цифра → отрицательное число, иначе — начало identifier;
//! * пробелы и комментарии (`/* ... */`) не дают токенов, кроме одного
//!   свёрнутого `Ws` для белого пространства (комментарий считается
//!   белым пространством).

/// Тип токена CSS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    /// Белое пространство (все подряд идущие пробелы/переводы строк).
    Ws,
    /// Идентификатор (`div`, `color`, `min-width`, ...).
    Ident(String),
    /// `#` + идентификатор (`#main` или `#112233`); интерпретируется парсером.
    Hash(String),
    /// Класс-селектор без точки (`.card` → `Class("card")`).
    Class(String),
    /// Число в исходном виде (`1.5`, `0.5`, `-3`); конвертируется в `f32` парсером.
    Number(String),
    /// Свободный строковый литерал в кавычках (`"..."` / `'...'`).
    String(String),
    /// Проценты (`%`).
    Percent,
    /// Двоеточие (декларация `prop: value`; псевдоклассы — ошибка).
    Colon,
    /// Запятая (список селекторов).
    Comma,
    /// `{` — начало блока объявлений.
    OpenBrace,
    /// `}` — конец блока объявлений.
    CloseBrace,
    /// `;` — разделитель объявлений.
    Semicolon,
    /// `>` — комбинатор «дети».
    Greater,
    /// `*` — универсальный селектор.
    Asterisk,
    /// `!` (заказчик `!important`).
    Bang,
    /// `@` (at-правила — ошибка).
    At,
    /// `[` (атрибутные селекторы — ошибка).
    LBracket,
    /// `]`.
    RBracket,
    /// `(`.
    LParen,
    /// `)`.
    RParen,
    /// Конец входа.
    Eof,
    /// Незнанный символ.
    Unknown(char),
}

/// Токен с позицией начала в исходном тексте (1-based).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    /// Тип токена.
    pub kind: TokenKind,
    /// Строка начала токена (1-based).
    pub line: u32,
    /// Столбец начала токена (1-based).
    pub column: u32,
}

impl Token {
    /// Текст токена (для ошибок и канонических значений).
    pub fn text(&self) -> String {
        match &self.kind {
            TokenKind::Ident(s) => s.clone(),
            TokenKind::Hash(s) => format!("#{}", s),
            TokenKind::Class(s) => format!(".{}", s),
            TokenKind::Number(s) => s.clone(),
            TokenKind::String(s) => s.clone(),
            TokenKind::Percent => "%".to_string(),
            TokenKind::Colon => ":".to_string(),
            TokenKind::Comma => ",".to_string(),
            TokenKind::OpenBrace => "{".to_string(),
            TokenKind::CloseBrace => "}".to_string(),
            TokenKind::Semicolon => ";".to_string(),
            TokenKind::Greater => ">".to_string(),
            TokenKind::Asterisk => "*".to_string(),
            TokenKind::Bang => "!".to_string(),
            TokenKind::At => "@".to_string(),
            TokenKind::LBracket => "[".to_string(),
            TokenKind::RBracket => "]".to_string(),
            TokenKind::LParen => "(".to_string(),
            TokenKind::RParen => ")".to_string(),
            TokenKind::Eof => "<EOF>".to_string(),
            TokenKind::Unknown(c) => c.to_string(),
            TokenKind::Ws => "".to_string(),
        }
    }
}

/// Добавляет токен в поток.
fn push_token(tokens: &mut Vec<Token>, kind: TokenKind, line: u32, column: u32) {
    tokens.push(Token { kind, line, column });
}

/// Разбирает текст stylesheet в последовательность токенов.
pub fn tokenize(input: &str) -> Vec<Token> {
    // Срезаем BOM (U+FEFF) в начале текста, если он есть.
    let input = input.strip_prefix('\u{FEFF}').unwrap_or(input);
    let mut tokens: Vec<Token> = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let len = chars.len();

    // Позиция (1-based строка/столбец) каждого символа: `positions[i]` —
    // позиция `chars[i]`. Считается заранее, чтобы корректно отслеживать
    // строку/столбец независимо от типа токена.
    let mut positions: Vec<(u32, u32)> = Vec::with_capacity(len + 1);
    let mut line = 1u32;
    let mut column = 1u32;
    for &c in &chars {
        positions.push((line, column));
        if c == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    // Позиция после последнего символа (для Eof).
    let eof_pos = (line, column);

    let mut i = 0usize;

    while i < len {
        let c = chars[i];
        match c {
            c if c.is_whitespace() => {
                let start = positions[i];
                while i < len && chars[i].is_whitespace() {
                    i += 1;
                }
                // Не дублируем Ws, если предыдущий токен уже Ws (например,
                // комментарий между двумя отступами).
                if !matches!(tokens.last().map(|t| &t.kind), Some(TokenKind::Ws)) {
                    push_token(&mut tokens, TokenKind::Ws, start.0, start.1);
                }
            }
            '/' if i + 1 < len && chars[i + 1] == '*' => {
                // Комментарий `/* ... */` — пропускается целиком и
                // считается белым пространством.
                let start = positions[i];
                i += 2;
                loop {
                    if i >= len {
                        break;
                    }
                    if chars[i] == '*' && i + 1 < len && chars[i + 1] == '/' {
                        i += 2;
                        break;
                    }
                    i += 1;
                }
                // Если комментарий стоит между нон-пробельными токенами
                // (`div/* c */span`), выдаём Ws, чтобы селекторы разделялись.
                let prev_is_ws = matches!(tokens.last().map(|t| &t.kind), Some(TokenKind::Ws));
                if !prev_is_ws && i < len && !chars[i].is_whitespace() {
                    push_token(&mut tokens, TokenKind::Ws, start.0, start.1);
                }
            }
            '#' => {
                let start = positions[i];
                i += 1;
                let s = i;
                // `#` + идентификатор: id-селекторы (`#main`) не ограничены
                // hex-цифрами; в значение-контексте парсер проверит hex.
                while i < len
                    && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '-')
                {
                    i += 1;
                }
                if i == s {
                    push_token(&mut tokens, TokenKind::Unknown('#'), start.0, start.1);
                } else {
                    push_token(
                        &mut tokens,
                        TokenKind::Hash(chars[s..i].iter().collect()),
                        start.0,
                        start.1,
                    );
                }
            }
            '.' => {
                let start = positions[i];
                if i + 1 < len && chars[i + 1].is_ascii_digit() {
                    // Число вида `.5`.
                    let s = i;
                    i += 1;
                    while i < len && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                    push_token(
                        &mut tokens,
                        TokenKind::Number(chars[s..i].iter().collect()),
                        start.0,
                        start.1,
                    );
                } else if i + 1 < len
                    && (chars[i + 1].is_ascii_alphabetic()
                        || chars[i + 1] == '_'
                        || chars[i + 1] == '-')
                {
                    // Класс `.card`.
                    i += 1;
                    let s = i;
                    while i < len
                        && (chars[i].is_ascii_alphabetic()
                            || chars[i].is_ascii_digit()
                            || chars[i] == '_'
                            || chars[i] == '-')
                    {
                        i += 1;
                    }
                    push_token(
                        &mut tokens,
                        TokenKind::Class(chars[s..i].iter().collect()),
                        start.0,
                        start.1,
                    );
                } else {
                    push_token(&mut tokens, TokenKind::Unknown('.'), start.0, start.1);
                    i += 1;
                }
            }
            c if c.is_ascii_digit() => {
                let start = positions[i];
                let s = i;
                while i < len && chars[i].is_ascii_digit() {
                    i += 1;
                }
                if i < len && chars[i] == '.' && i + 1 < len && chars[i + 1].is_ascii_digit() {
                    i += 1;
                    while i < len && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                push_token(
                    &mut tokens,
                    TokenKind::Number(chars[s..i].iter().collect()),
                    start.0,
                    start.1,
                );
            }
            '-' if i + 1 < len && chars[i + 1].is_ascii_digit() => {
                // Отрицательное число `-5`.
                let start = positions[i];
                let s = i;
                i += 1;
                while i < len && chars[i].is_ascii_digit() {
                    i += 1;
                }
                if i < len && chars[i] == '.' && i + 1 < len && chars[i + 1].is_ascii_digit() {
                    i += 1;
                    while i < len && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                push_token(
                    &mut tokens,
                    TokenKind::Number(chars[s..i].iter().collect()),
                    start.0,
                    start.1,
                );
            }
            c if c.is_ascii_alphabetic() || c == '_' || c == '-' => {
                let start = positions[i];
                let s = i;
                while i < len
                    && (chars[i].is_ascii_alphabetic()
                        || chars[i].is_ascii_digit()
                        || chars[i] == '_'
                        || chars[i] == '-')
                {
                    i += 1;
                }
                push_token(
                    &mut tokens,
                    TokenKind::Ident(chars[s..i].iter().collect()),
                    start.0,
                    start.1,
                );
            }
            '%' => {
                let start = positions[i];
                push_token(&mut tokens, TokenKind::Percent, start.0, start.1);
                i += 1;
            }
            ':' => {
                let start = positions[i];
                push_token(&mut tokens, TokenKind::Colon, start.0, start.1);
                i += 1;
            }
            ',' => {
                let start = positions[i];
                push_token(&mut tokens, TokenKind::Comma, start.0, start.1);
                i += 1;
            }
            '{' => {
                let start = positions[i];
                push_token(&mut tokens, TokenKind::OpenBrace, start.0, start.1);
                i += 1;
            }
            '}' => {
                let start = positions[i];
                push_token(&mut tokens, TokenKind::CloseBrace, start.0, start.1);
                i += 1;
            }
            ';' => {
                let start = positions[i];
                push_token(&mut tokens, TokenKind::Semicolon, start.0, start.1);
                i += 1;
            }
            '>' => {
                let start = positions[i];
                push_token(&mut tokens, TokenKind::Greater, start.0, start.1);
                i += 1;
            }
            '*' => {
                let start = positions[i];
                push_token(&mut tokens, TokenKind::Asterisk, start.0, start.1);
                i += 1;
            }
            '!' => {
                let start = positions[i];
                push_token(&mut tokens, TokenKind::Bang, start.0, start.1);
                i += 1;
            }
            '@' => {
                let start = positions[i];
                push_token(&mut tokens, TokenKind::At, start.0, start.1);
                i += 1;
            }
            '[' => {
                let start = positions[i];
                push_token(&mut tokens, TokenKind::LBracket, start.0, start.1);
                i += 1;
            }
            ']' => {
                let start = positions[i];
                push_token(&mut tokens, TokenKind::RBracket, start.0, start.1);
                i += 1;
            }
            '(' => {
                let start = positions[i];
                push_token(&mut tokens, TokenKind::LParen, start.0, start.1);
                i += 1;
            }
            ')' => {
                let start = positions[i];
                push_token(&mut tokens, TokenKind::RParen, start.0, start.1);
                i += 1;
            }
            '"' | '\'' => {
                let start = positions[i];
                let quote = c;
                i += 1;
                let s = i;
                while i < len && chars[i] != quote {
                    i += 1;
                }
                // Контент строки — от открывающей до закрывающей кавычки
                // (не включая их). Незавершённая строка идёт до конца
                // входа; в обоих случаях срез `chars[s..end]`.
                let end = i;
                if i < len {
                    i += 1; // закрывающая кавычка
                }
                push_token(
                    &mut tokens,
                    TokenKind::String(chars[s..end].iter().collect()),
                    start.0,
                    start.1,
                );
            }
            c => {
                let start = positions[i];
                push_token(&mut tokens, TokenKind::Unknown(c), start.0, start.1);
                i += 1;
            }
        }
    }

    push_token(&mut tokens, TokenKind::Eof, eof_pos.0, eof_pos.1);
    tokens
}
