//! Компилирование статических выражений `{{ … }}`, `v-if` и `:attr` (S1, 0.24.0).
//!
//! Выражение разбирается через [`syn::Expr`] и переводится в разрешённый белый
//! список: литералы, пути/цепочки полей, `!`, унарные `-`, арифметика и
//! сравнения, `&&`/`||`, скобки, вызовы методов и тернарник. Всё остальное —
//! замыкания, блоки, присваивания, циклы, макросы, явный `self`, свободные
//! функции, `?`, `await`, turbofish — ошибка с позицией (если известна).
//!
//! Тернарник `a ? b : c` не существует в синтаксисе Rust, поэтому он выделяется
//! вручную по верхнему уровню (с учётом скобок и стрковых литералов) и
//! переводится в ленивое `if a { b } else { c }`.
//!
//! `null` → `None`: в тексте — пустая строка, в `:attr` — атрибут пропущен.

use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::{BinOp, Expr, ExprPath, Member, UnOp};

use super::parser::Generator;
use super::tokens::to_ident;
use light_fw_html::Position;

/// Компилирует статическое выражение в токены.
///
/// Возвращает `Ok(None)` для `null` и `Ok(Some(tokens))` для компилируемого
/// выражения. `position` — позиция интерполяции (для `{{ … }}`), `None` для
/// `v-if`/`:attr`, где позиция в источнике неизвестна.
pub(super) fn compile_expression(
    generator: &Generator,
    raw: &str,
    position: Option<&Position>,
) -> syn::Result<Option<TokenStream>> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(expr_error(position, "пустое выражение"));
    }
    // `null` — не путь (иначе стал бы `self.null()`), а литерал: в тексте —
    // пустая строка, в `:attr` — атрибут пропущен.
    if raw == "null" {
        return Ok(None);
    }
    // Тернарник `a ? b : c`: Rust не имеет такого оператора, делим вручную по
    // верхнему уровню и рекурсируем на ветки (правосторонняя ассоциативность).
    if let Some((q, c)) = top_level_ternary(raw) {
        let cond = compile_expression(generator, &raw[..q], position)?;
        let then = compile_expression(generator, &raw[q + 1..c], position)?;
        let else_ = compile_expression(generator, &raw[c + 1..], position)?;
        return match (cond, then, else_) {
            (Some(cond), Some(then), Some(else_)) => {
                Ok(Some(quote!(if #cond { #then } else { #else_ })))
            }
            _ => Err(expr_error(
                position,
                "`null` в ветке тернарника не поддерживается",
            )),
        };
    }
    let expr: Expr = syn::parse_str(raw).map_err(|error| {
        expr_error(
            position,
            &format!("неверное выражение «{}»: {}", raw, error),
        )
    })?;
    let tokens = compile_expr(generator, &expr, position)?;
    Ok(Some(tokens))
}

/// Ошибка выражения с позицией (если известна).
fn expr_error(position: Option<&Position>, message: &str) -> syn::Error {
    let prefix = match position {
        Some(position) => format!("строка {}: колонка {}: ", position.line, position.col),
        None => String::new(),
    };
    syn::Error::new(Span::call_site(), format!("{prefix}{message}"))
}

/// Расположение верхнеуровневого тернарника `cond ? then : else` в строке:
/// пара индексов (`?`, `:`), оба на глубине скобок 0 и вне стркового
/// литерала. `None`, если тернарника нет.
fn top_level_ternary(raw: &str) -> Option<(usize, usize)> {
    let bytes = raw.as_bytes();
    let mut depth = 0usize;
    let mut in_str = false;
    let mut q_pos: Option<usize> = None;
    let mut colon_pos: Option<usize> = None;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_str = false;
            }
        } else {
            match b {
                b'"' => in_str = true,
                b'(' => depth += 1,
                b')' => depth = depth.saturating_sub(1),
                b'?' if depth == 0 && q_pos.is_none() => q_pos = Some(i),
                b':' if depth == 0 && q_pos.is_some() && colon_pos.is_none() => colon_pos = Some(i),
                _ => {}
            }
        }
        i += 1;
    }
    match (q_pos, colon_pos) {
        (Some(q), Some(c)) if q < c => Some((q, c)),
        _ => None,
    }
}

/// Рекурсивный перевод выражения в токены (белый список).
fn compile_expr(
    generator: &Generator,
    expr: &Expr,
    position: Option<&Position>,
) -> syn::Result<TokenStream> {
    match expr {
        Expr::Lit(lit) => Ok(quote!(#lit)),
        Expr::Path(path) => compile_path(generator, path, position),
        Expr::Field(field) => {
            // Доступ к полю (`state.count`, `a.b.c`): строим полный путь.
            let base = extract_path_str(&field.base, position)?;
            let Member::Named(ident) = &field.member else {
                return Err(expr_error(
                    position,
                    "индексация в выражении не поддерживается",
                ));
            };
            let mut segments: Vec<String> = base.split('.').map(|s| s.to_string()).collect();
            segments.push(ident.to_string());
            compile_call(generator, segments, Vec::new(), position)
        }
        Expr::MethodCall(method) => {
            // Вызов метода с точкой (`state.count()`, `item.name()`).
            let base = extract_path_str(&method.receiver, position)?;
            let mut segments: Vec<String> = base.split('.').map(|s| s.to_string()).collect();
            segments.push(method.method.to_string());
            let args: Vec<TokenStream> = method
                .args
                .iter()
                .map(|arg| compile_expr(generator, arg, position))
                .collect::<syn::Result<_>>()?;
            compile_call(generator, segments, args, position)
        }
        Expr::Call(call) => {
            // Вызов метода без точки (`quantity(count)`).
            let Expr::Path(expr_path) = &*call.func else {
                return Err(expr_error(position, "не поддерживается вызов метода"));
            };
            let segments: Vec<String> = expr_path
                .path
                .segments
                .iter()
                .map(|segment| segment.ident.to_string())
                .collect();
            let args: Vec<TokenStream> = call
                .args
                .iter()
                .map(|arg| compile_expr(generator, arg, position))
                .collect::<syn::Result<_>>()?;
            compile_call(generator, segments, args, position)
        }
        Expr::Unary(unary) => match unary.op {
            UnOp::Not(_) => {
                let inner = compile_expr(generator, &unary.expr, position)?;
                Ok(quote!(!#inner))
            }
            UnOp::Neg(_) => {
                let inner = compile_expr(generator, &unary.expr, position)?;
                Ok(quote!(-#inner))
            }
            _ => Err(expr_error(position, "не поддержанный унарный оператор")),
        },
        Expr::Binary(bin) => {
            let left = compile_expr(generator, &bin.left, position)?;
            let right = compile_expr(generator, &bin.right, position)?;
            match bin.op {
                BinOp::Add(_) => Ok(quote!(#left + #right)),
                BinOp::Sub(_) => Ok(quote!(#left - #right)),
                BinOp::Mul(_) => Ok(quote!(#left * #right)),
                BinOp::Div(_) => Ok(quote!(#left / #right)),
                BinOp::Rem(_) => Ok(quote!(#left % #right)),
                BinOp::Eq(_) => Ok(quote!(#left == #right)),
                BinOp::Ne(_) => Ok(quote!(#left != #right)),
                BinOp::Lt(_) => Ok(quote!(#left < #right)),
                BinOp::Gt(_) => Ok(quote!(#left > #right)),
                BinOp::Le(_) => Ok(quote!(#left <= #right)),
                BinOp::Ge(_) => Ok(quote!(#left >= #right)),
                BinOp::And(_) => Ok(quote!(#left && #right)),
                BinOp::Or(_) => Ok(quote!(#left || #right)),
                _ => Err(expr_error(position, "не поддержанный бинарный оператор")),
            }
        }
        Expr::Paren(paren) => {
            // Скобки обязательны: без них меняется приоритет (`(a + b) * c`).
            let inner = compile_expr(generator, &paren.expr, position)?;
            Ok(quote!((#inner)))
        }
        _ => Err(expr_error(position, "не поддержанное выражение")),
    }
}

/// Путь/цепочка полей: `self.count()`, `self.state().count()`. Явный `self`
/// запрещён.
fn compile_path(
    generator: &Generator,
    expr_path: &ExprPath,
    position: Option<&Position>,
) -> syn::Result<TokenStream> {
    let segments: Vec<String> = expr_path
        .path
        .segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect();
    if segments.first().is_some_and(|first| *first == "self") {
        return Err(expr_error(position, "явный `self` в выражении запрещён"));
    }
    generator.path_expr(&segments.join("."))
}

/// Вызов по пути: `self.state().method(args)` (или локальный
/// `item.method(args)`). `segments` — путь, последний сегмент — метод;
/// `args` — аргументы (пусто для доступа к полю).
fn compile_call(
    generator: &Generator,
    segments: Vec<String>,
    args: Vec<TokenStream>,
    position: Option<&Position>,
) -> syn::Result<TokenStream> {
    if segments.first().is_some_and(|first| *first == "self") {
        return Err(expr_error(position, "явный `self` в выражении запрещён"));
    }
    let is_local = segments
        .first()
        .is_some_and(|first| generator.scopes.iter().any(|name| name == first));
    let mut expr = if is_local {
        let ident = to_ident(&segments[0])?;
        quote!(#ident)
    } else {
        quote!(self)
    };
    // Сегменты между приёмником и методом — вызовы методов.
    let end = segments.len().saturating_sub(1);
    for segment in &segments[(if is_local { 1 } else { 0 }).min(end)..end] {
        let ident = to_ident(segment)?;
        expr = quote!(#expr.#ident());
    }
    let method_ident = to_ident(&segments[segments.len() - 1])?;
    Ok(quote!(#expr.#method_ident(#(#args),*)))
}

/// Полный путь полей (цепочка `a.b.c`) из выражения; явный `self` запрещён.
fn extract_path_str(expr: &Expr, position: Option<&Position>) -> syn::Result<String> {
    match expr {
        Expr::Path(path) => {
            let segments: Vec<String> = path
                .path
                .segments
                .iter()
                .map(|segment| segment.ident.to_string())
                .collect();
            if segments.first().is_some_and(|first| *first == "self") {
                return Err(expr_error(position, "явный `self` в выражении запрещён"));
            }
            Ok(segments.join("."))
        }
        Expr::Field(field) => {
            let base = extract_path_str(&field.base, position)?;
            let Member::Named(ident) = &field.member else {
                return Err(expr_error(
                    position,
                    "индексация в выражении не поддерживается",
                ));
            };
            Ok(format!("{base}.{ident}"))
        }
        _ => Err(expr_error(position, "не поддержанная форма пути")),
    }
}

/// Имена односегментных путей в выражении (`count`, `item` в `{{ count + 1 }}`),
/// чтобы runtime-рендер (`eval_field`) знал о полях/методах, используемых в
/// статических выражениях.
///
/// Возвращает `None` для `null` и не распавшегося выражения. Имена методов
/// вызова (последние сегменты) и корни цепочек полей не включаются — это
/// согласуется с фильтром по точкам в `collect_interpolations`. v-for-локалы
/// отфильтровывается вызовом.
pub(super) fn expression_field_names(raw: &str) -> Option<std::collections::HashSet<String>> {
    let raw = raw.trim();
    if raw.is_empty() || raw == "null" {
        return None;
    }
    // Тернарник: имена собираем по трём веткам.
    if let Some((q, c)) = top_level_ternary(raw) {
        let mut out = std::collections::HashSet::new();
        for part in [&raw[..q], &raw[q + 1..c], &raw[c + 1..]] {
            if let Some(fields) = expression_field_names(part) {
                out.extend(fields);
            }
        }
        return Some(out);
    }
    let expr: Expr = syn::parse_str(raw).ok()?;
    let mut out = std::collections::HashSet::new();
    collect_expr_field_names(&expr, &mut out);
    Some(out)
}

fn collect_expr_field_names(expr: &Expr, out: &mut std::collections::HashSet<String>) {
    match expr {
        Expr::Path(path) => {
            let segments: Vec<String> = path
                .path
                .segments
                .iter()
                .map(|segment| segment.ident.to_string())
                .collect();
            // Только односегментные пути — как фильтр по точкам в
            // `collect_interpolations`; многосегментные и явный `self` пропускаем.
            if segments.len() == 1 && segments[0] != "self" {
                out.insert(segments[0].clone());
            }
        }
        Expr::Call(call) => {
            // Имя метода (func path) не собираем; собираем аргументы.
            for arg in &call.args {
                collect_expr_field_names(arg, out);
            }
        }
        Expr::MethodCall(method) => {
            // Рецептор и имя метода — цепочка полей: пропускаем, собираем аргументы.
            for arg in &method.args {
                collect_expr_field_names(arg, out);
            }
        }
        // Цепочка полей: корень не собираем (фильтр по точкам).
        Expr::Field(_) => {}
        Expr::Binary(bin) => {
            collect_expr_field_names(&bin.left, out);
            collect_expr_field_names(&bin.right, out);
        }
        Expr::Unary(unary) => {
            collect_expr_field_names(&unary.expr, out);
        }
        Expr::Paren(paren) => {
            collect_expr_field_names(&paren.expr, out);
        }
        Expr::Lit(_) => {}
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::super::parser::Generator;
    use super::compile_expression;
    use light_fw_html::Position;
    use proc_macro2::TokenStream;
    use quote::quote;

    /// Нормализация пробела в токенов (обходит форматирование `Display`).
    fn norm(tokens: &TokenStream) -> String {
        tokens
            .to_string()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn default_generator() -> Generator {
        Generator::default()
    }

    #[test]
    fn simple_path() {
        let tokens = compile_expression(&default_generator(), "count", None)
            .unwrap()
            .unwrap();
        assert_eq!(norm(&tokens), norm(&quote!(self.count())));
    }

    #[test]
    fn dotted_path() {
        let tokens = compile_expression(&default_generator(), "state.count", None)
            .unwrap()
            .unwrap();
        assert_eq!(norm(&tokens), norm(&quote!(self.state().count())));
    }

    #[test]
    fn field_chain() {
        let tokens = compile_expression(&default_generator(), "a.b.c", None)
            .unwrap()
            .unwrap();
        assert_eq!(norm(&tokens), norm(&quote!(self.a().b().c())));
    }

    #[test]
    fn arithmetic() {
        let tokens = compile_expression(&default_generator(), "count + 1", None)
            .unwrap()
            .unwrap();
        assert_eq!(norm(&tokens), norm(&quote!(self.count() + 1)));
    }

    #[test]
    fn comparison() {
        let tokens = compile_expression(&default_generator(), "count > 5", None)
            .unwrap()
            .unwrap();
        assert_eq!(norm(&tokens), norm(&quote!(self.count() > 5)));
    }

    #[test]
    fn logical_and() {
        let tokens = compile_expression(&default_generator(), "a && b", None)
            .unwrap()
            .unwrap();
        assert_eq!(norm(&tokens), norm(&quote!(self.a() && self.b())));
    }

    #[test]
    fn logical_or() {
        let tokens = compile_expression(&default_generator(), "a || b", None)
            .unwrap()
            .unwrap();
        assert_eq!(norm(&tokens), norm(&quote!(self.a() || self.b())));
    }

    #[test]
    fn unary_not() {
        let tokens = compile_expression(&default_generator(), "!show", None)
            .unwrap()
            .unwrap();
        assert_eq!(norm(&tokens), norm(&quote!(!self.show())));
    }

    #[test]
    fn unary_minus() {
        let tokens = compile_expression(&default_generator(), "-count", None)
            .unwrap()
            .unwrap();
        assert_eq!(norm(&tokens), norm(&quote!(-self.count())));
    }

    #[test]
    fn parens() {
        let tokens = compile_expression(&default_generator(), "(a + b) * c", None)
            .unwrap()
            .unwrap();
        assert_eq!(
            norm(&tokens),
            norm(&quote!((self.a() + self.b()) * self.c()))
        );
    }

    #[test]
    fn method_call() {
        let tokens = compile_expression(&default_generator(), "quantity(count)", None)
            .unwrap()
            .unwrap();
        assert_eq!(norm(&tokens), norm(&quote!(self.quantity(self.count()))));
    }

    #[test]
    fn dotted_method_call() {
        let tokens = compile_expression(&default_generator(), "state.count()", None)
            .unwrap()
            .unwrap();
        assert_eq!(norm(&tokens), norm(&quote!(self.state().count())));
    }

    #[test]
    fn ternary() {
        let tokens = compile_expression(&default_generator(), "a ? b : c", None)
            .unwrap()
            .unwrap();
        assert_eq!(
            norm(&tokens),
            norm(&quote!(if self.a() { self.b() } else { self.c() }))
        );
    }

    #[test]
    fn ternary_right_associative() {
        let tokens = compile_expression(&default_generator(), "a ? b : c ? d : e", None)
            .unwrap()
            .unwrap();
        assert_eq!(
            norm(&tokens),
            norm(&quote!(if self.a() {
                self.b()
            } else {
                if self.c() { self.d() } else { self.e() }
            }))
        );
    }

    #[test]
    fn null_returns_none() {
        let result = compile_expression(&default_generator(), "null", None).unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn v_for_local() {
        let mut g = default_generator();
        g.scopes.push("item".to_owned());
        let tokens = compile_expression(&g, "item.count", None).unwrap().unwrap();
        assert_eq!(norm(&tokens), norm(&quote!(item.count())));
    }

    #[test]
    fn v_for_local_method() {
        let mut g = default_generator();
        g.scopes.push("item".to_owned());
        let tokens = compile_expression(&g, "item.name()", None)
            .unwrap()
            .unwrap();
        assert_eq!(norm(&tokens), norm(&quote!(item.name())));
    }

    #[test]
    fn explicit_self_forbidden() {
        assert!(compile_expression(&default_generator(), "self.count", None).is_err());
    }

    #[test]
    fn closure_forbidden() {
        assert!(compile_expression(&default_generator(), "|| x", None).is_err());
    }

    #[test]
    fn assignment_forbidden() {
        assert!(compile_expression(&default_generator(), "x = 1", None).is_err());
    }

    #[test]
    fn error_includes_position() {
        let pos = Position {
            byte_offset: 6,
            line: 1,
            col: 7,
        };
        let err = compile_expression(&default_generator(), "count +", Some(&pos)).unwrap_err();
        assert!(
            err.to_string().contains("строка 1: колонка 7"),
            "ошибка без позиции: {}",
            err
        );
    }
}
