//! AST и парсер выражений: рекурсивное снижение, приоритеты как в Rust,
//! тернарник только на верхнем уровне (как в макросе).

use super::{ExprError, ExprValue, lexer::Token};

/// Бинарный оператор выражения.
#[derive(PartialEq)]
pub(super) enum BinOp {
    Add,
    Sub,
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
}

/// Унарный оператор выражения.
pub(super) enum UnaryOp {
    Not,
    Neg,
}

/// AST выражения.
pub(super) enum Ast {
    Lit(ExprValue),
    Path(String),
    /// Вызов метода/функции: распознаётся, но не исполняется в runtime (S2).
    /// Поля заполняются для future-регистрации `eval_method`.
    #[allow(dead_code)]
    Call {
        receiver: Option<String>,
        method: String,
        args: Vec<Ast>,
    },
    BinOp {
        op: BinOp,
        left: Box<Ast>,
        right: Box<Ast>,
    },
    Unary {
        op: UnaryOp,
        expr: Box<Ast>,
    },
    Ternary {
        cond: Box<Ast>,
        then: Box<Ast>,
        else_: Box<Ast>,
    },
}

/// Рекурсивный-снижением парсер выражений.
pub(super) struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    pub(super) fn new(tokens: Vec<Token>) -> Self {
        Parser { tokens, pos: 0 }
    }

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn peek_is(&self, tok: &Token) -> bool {
        matches!(self.peek(), Some(t) if t == tok)
    }

    fn advance(&mut self) -> Option<Token> {
        let t = self.tokens.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    fn expect(&mut self, expected: &Token) -> Result<(), ExprError> {
        match self.advance() {
            Some(t) if t == *expected => Ok(()),
            _ => Err(ExprError::Malformed("неожиданный токен".to_owned())),
        }
    }

    /// Разбирает полное выражение (верхний уровень — разрешается тернарник).
    pub(super) fn parse_expression(&mut self) -> Result<Ast, ExprError> {
        let ast = self.parse_ternary()?;
        if self.pos != self.tokens.len() {
            return Err(ExprError::Malformed(
                "лишние токены после выражения".to_owned(),
            ));
        }
        Ok(ast)
    }

    /// Тернарник `cond ? then : else_` — правосторонне ассоциативен.
    /// Внутри скобок и аргументов тернарник запрещен (как в макросе).
    fn parse_ternary(&mut self) -> Result<Ast, ExprError> {
        let cond = self.parse_or()?;
        if self.peek_is(&Token::Question) {
            self.advance();
            let then = self.parse_ternary()?;
            self.expect(&Token::Colon)?;
            let else_ = self.parse_ternary()?;
            Ok(Ast::Ternary {
                cond: Box::new(cond),
                then: Box::new(then),
                else_: Box::new(else_),
            })
        } else {
            Ok(cond)
        }
    }

    fn parse_or(&mut self) -> Result<Ast, ExprError> {
        let mut left = self.parse_and()?;
        while self.peek_is(&Token::Or) {
            self.advance();
            let right = self.parse_and()?;
            left = Ast::BinOp {
                op: BinOp::Or,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<Ast, ExprError> {
        let mut left = self.parse_cmp()?;
        while self.peek_is(&Token::And) {
            self.advance();
            let right = self.parse_cmp()?;
            left = Ast::BinOp {
                op: BinOp::And,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_cmp(&mut self) -> Result<Ast, ExprError> {
        let mut left = self.parse_add()?;
        loop {
            let op = match self.peek() {
                Some(Token::Eq) => BinOp::Eq,
                Some(Token::Ne) => BinOp::Ne,
                Some(Token::Lt) => BinOp::Lt,
                Some(Token::Le) => BinOp::Le,
                Some(Token::Gt) => BinOp::Gt,
                Some(Token::Ge) => BinOp::Ge,
                _ => break,
            };
            self.advance();
            let right = self.parse_add()?;
            left = Ast::BinOp {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_add(&mut self) -> Result<Ast, ExprError> {
        let mut left = self.parse_mul()?;
        loop {
            let op = match self.peek() {
                Some(Token::Plus) => BinOp::Add,
                Some(Token::Minus) => BinOp::Sub,
                _ => break,
            };
            self.advance();
            let right = self.parse_mul()?;
            left = Ast::BinOp {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_mul(&mut self) -> Result<Ast, ExprError> {
        let mut left = self.parse_unary()?;
        loop {
            let op = match self.peek() {
                Some(Token::Mul) => BinOp::Mul,
                Some(Token::Div) => BinOp::Div,
                Some(Token::Rem) => BinOp::Rem,
                _ => break,
            };
            self.advance();
            let right = self.parse_unary()?;
            left = Ast::BinOp {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Ast, ExprError> {
        match self.peek().cloned() {
            Some(Token::Not) => {
                self.advance();
                Ok(Ast::Unary {
                    op: UnaryOp::Not,
                    expr: Box::new(self.parse_unary()?),
                })
            }
            Some(Token::Minus) => {
                self.advance();
                Ok(Ast::Unary {
                    op: UnaryOp::Neg,
                    expr: Box::new(self.parse_unary()?),
                })
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Result<Ast, ExprError> {
        match self.peek().cloned() {
            Some(Token::Number(n)) => {
                self.advance();
                Ok(Ast::Lit(ExprValue::Number(n)))
            }
            Some(Token::Str(s)) => {
                self.advance();
                Ok(Ast::Lit(ExprValue::String(s)))
            }
            Some(Token::Ident(name)) => {
                self.advance();
                if name == "self" {
                    return Err(ExprError::Malformed(
                        "явный `self` в выражении запрещён".to_owned(),
                    ));
                }
                if name == "null" {
                    return Ok(Ast::Lit(ExprValue::Null));
                }
                if name == "true" {
                    return Ok(Ast::Lit(ExprValue::Bool(true)));
                }
                if name == "false" {
                    return Ok(Ast::Lit(ExprValue::Bool(false)));
                }
                let mut path = name.clone();
                while self.peek_is(&Token::Dot) {
                    self.advance();
                    match self.peek().cloned() {
                        Some(Token::Ident(seg)) => {
                            self.advance();
                            path.push_str(&format!(".{seg}"));
                        }
                        _ => {
                            return Err(ExprError::Malformed(
                                "ожидался идентификатор после `.`".to_owned(),
                            ));
                        }
                    }
                }
                // Вызов: после (возможного) пути идёт `(`.
                if self.peek_is(&Token::LParen) {
                    self.advance();
                    let mut args = Vec::new();
                    if !self.peek_is(&Token::RParen) {
                        args.push(self.parse_or()?);
                        while self.peek_is(&Token::Comma) {
                            self.advance();
                            args.push(self.parse_or()?);
                        }
                    }
                    self.expect(&Token::RParen)?;
                    let (receiver, method) = match path.rsplit_once('.') {
                        Some((receiver, method)) => (Some(receiver.to_owned()), method.to_owned()),
                        None => (None, path),
                    };
                    return Ok(Ast::Call {
                        receiver,
                        method,
                        args,
                    });
                }
                Ok(Ast::Path(path))
            }
            Some(Token::LParen) => {
                self.advance();
                let inner = self.parse_or()?;
                self.expect(&Token::RParen)?;
                Ok(inner)
            }
            _ => Err(ExprError::Malformed("неожиданный токен".to_owned())),
        }
    }
}
