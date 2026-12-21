//! Runtime-интерпретатор выражений шаблона (S2, 0.24.0).
//!
//! Интерпретирует тот же подмножество выражений, которое принимает S1-макрос на
//! этапе компиляции: литералы (`null`, `true`, `false`, целые числа, строки),
//! пути к полям (разрешаются через [`Component::eval_field`]), арифметика
//! `+ - * / %`, сравнения `== != < <= > >=`, `!`, унарный минус,
//! короткозамыкающие `&&`/`||`, скобки, правосторонне-ассоциативный тернарник
//! `a ? b : c` (только на верхнем уровне — как в макросе).
//!
//! Вызовы методов/функций распознаются на этапе разбора, но **не**
//! исполняются: оценка вызова возвращает [`ExprError::UnsupportedCall`], а
//! вызовы-клиенты логируют это однократно и откатываются на статическое
//! дерево. Архитектура расширяема: будущая регистр-поддержка
//! `eval_method` подключается в ветку [`crate::runtime::expr::parser::Ast::Call`]
//! функции [`eval`] без изменения AST и мест вызова.
//!
//! Интерпретатор не падает: деление/остаток на ноль, переполнение и
//! некорректный ввод возвращаются как [`ExprError`].
//!
//! Подмодули: [`lexer`] — токенизация, [`parser`] — AST и разбор,
//! [`eval`] — оценка.

mod eval;
mod lexer;
mod parser;

use std::sync::atomic::{AtomicBool, Ordering};

use crate::component::Component;

/// Значение выражения во время выполнения.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ExprValue {
    /// `null`: в тексте — пустая строка, в `:attr` — атрибут отбрасывается.
    Null,
    Bool(bool),
    /// Целое (`i64`). Плавающие литералы (допускаемые макросом) runtime
    /// не поддерживает — откат на статическое дерево.
    Number(i64),
    String(String),
}

impl std::fmt::Display for ExprValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExprValue::Null => write!(f, ""),
            ExprValue::Bool(b) => write!(f, "{b}"),
            ExprValue::Number(n) => write!(f, "{n}"),
            ExprValue::String(s) => write!(f, "{s}"),
        }
    }
}

/// Ошибка оценки или разбора выражения.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ExprError {
    /// Путь не является полем, известным компоненту.
    UnknownField(String),
    /// Вызов метода/функции — runtime не исполняет его.
    UnsupportedCall,
    /// Деление или остаток от деления на ноль.
    DivisionByZero,
    /// Переполнение арифметического действия.
    Overflow,
    /// Действие над значениями несовместимых типов.
    TypeMismatch,
    /// `null` в условии или ветке тернарника.
    NullInConditional,
    /// Некорректный ввод (выражение не разбирается).
    Malformed(String),
}

/// Отмечен ли уже факт отката из-за метода-вызова (однократная диагностика).
static CALL_FALLBACK_LOGGED: AtomicBool = AtomicBool::new(false);

/// Записывает однократно, что runtime не смог исполнить метод-вызов в
/// выражении и используется статическое дерево из бинарника.
fn warn_call_fallback_once() {
    if CALL_FALLBACK_LOGGED
        .compare_exchange(false, true, Ordering::Relaxed, Ordering::Relaxed)
        .is_ok()
    {
        eprintln!(
            "light: runtime не может исполнить метод-вызов в выражении — используется статическое дерево из бинарника"
        );
    }
}

/// Оценивает выражение (из `{{ … }}`, `v-if="…"`, `:attr="…"`) по полям
/// компонента.
///
/// Ошибки (неизвестное поле, вызов, некорректный ввод, арифметические
/// ошибки) возвращаются как [`ExprError`]: вызовы-клиенты откатываются на
/// статическое дерево.
pub(crate) fn eval_expression<C: Component + ?Sized>(
    component: &C,
    raw: &str,
) -> Result<ExprValue, ExprError> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(ExprError::Malformed("пустое выражение".to_owned()));
    }
    let tokens = lexer::lex(raw)?;
    let ast = parser::Parser::new(tokens).parse_expression()?;
    let result = eval::eval(component, &ast);
    if matches!(&result, Err(ExprError::UnsupportedCall)) {
        warn_call_fallback_once();
    }
    result
}
