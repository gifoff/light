//! Оценка AST: арифметика (checked), сравнения, логические операторы с
//! коротким замыканием, ленивый тернарник.

use std::str::FromStr;

use crate::component::Component;

use super::{
    ExprError, ExprValue,
    parser::{Ast, BinOp, UnaryOp},
};

/// Конвертирует строковое значение поля в значение выражения:
/// `"true"`/`"false"` → `Bool`, каноническое целое (без ведущих нулей) →
/// `Number`, иначе → `String` (ведущие нули, например `"007"`, сохраняются —
/// parity со static `Display` для строковых полей).
fn string_to_value(s: &str) -> ExprValue {
    match s {
        "true" => ExprValue::Bool(true),
        "false" => ExprValue::Bool(false),
        _ => match i64::from_str(s) {
            Ok(n) if n.to_string() == s => ExprValue::Number(n),
            _ => ExprValue::String(s.to_owned()),
        },
    }
}

/// Рекурсивная оценка AST.
pub(super) fn eval<C: Component + ?Sized>(
    component: &C,
    ast: &Ast,
) -> Result<ExprValue, ExprError> {
    match ast {
        Ast::Lit(value) => Ok(value.clone()),
        Ast::Path(name) => component
            .eval_field(name)
            .map(|s| string_to_value(&s))
            .ok_or_else(|| ExprError::UnknownField(name.clone())),
        // Вызовы методов/функций не исполняются в runtime (S2): future
        // `eval_method`-регистр подключается именно сюда.
        Ast::Call { .. } => Err(ExprError::UnsupportedCall),
        Ast::Unary { op, expr } => {
            let value = eval(component, expr)?;
            match op {
                UnaryOp::Not => match value {
                    ExprValue::Bool(b) => Ok(ExprValue::Bool(!b)),
                    _ => Err(ExprError::TypeMismatch),
                },
                UnaryOp::Neg => match value {
                    ExprValue::Number(n) => Ok(ExprValue::Number(
                        n.checked_neg().ok_or(ExprError::Overflow)?,
                    )),
                    _ => Err(ExprError::TypeMismatch),
                },
            }
        }
        Ast::BinOp { op, left, right } => eval_binary(component, op, left, right),
        Ast::Ternary { cond, then, else_ } => {
            let cond = eval(component, cond)?;
            let b = match cond {
                ExprValue::Bool(b) => b,
                ExprValue::Null => return Err(ExprError::NullInConditional),
                _ => return Err(ExprError::TypeMismatch),
            };
            let branch = eval(component, if b { then } else { else_ })?;
            match branch {
                ExprValue::Null => Err(ExprError::NullInConditional),
                value => Ok(value),
            }
        }
    }
}

fn eval_binary<C: Component + ?Sized>(
    component: &C,
    op: &BinOp,
    left: &Ast,
    right: &Ast,
) -> Result<ExprValue, ExprError> {
    match op {
        // Короткое замыкание: правый операнд оценивается только если нужно.
        BinOp::And => {
            let left = eval(component, left)?;
            let l = match left {
                ExprValue::Bool(b) => b,
                _ => return Err(ExprError::TypeMismatch),
            };
            if !l {
                return Ok(ExprValue::Bool(false));
            }
            let right = eval(component, right)?;
            let r = match right {
                ExprValue::Bool(b) => b,
                _ => return Err(ExprError::TypeMismatch),
            };
            Ok(ExprValue::Bool(r))
        }
        BinOp::Or => {
            let left = eval(component, left)?;
            let l = match left {
                ExprValue::Bool(b) => b,
                _ => return Err(ExprError::TypeMismatch),
            };
            if l {
                return Ok(ExprValue::Bool(true));
            }
            let right = eval(component, right)?;
            let r = match right {
                ExprValue::Bool(b) => b,
                _ => return Err(ExprError::TypeMismatch),
            };
            Ok(ExprValue::Bool(r))
        }
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
            let (x, y) = match (eval(component, left)?, eval(component, right)?) {
                (ExprValue::Number(x), ExprValue::Number(y)) => (x, y),
                _ => return Err(ExprError::TypeMismatch),
            };
            let result = match op {
                BinOp::Add => x.checked_add(y),
                BinOp::Sub => x.checked_sub(y),
                BinOp::Mul => x.checked_mul(y),
                BinOp::Div => {
                    if y == 0 {
                        return Err(ExprError::DivisionByZero);
                    }
                    x.checked_div(y)
                }
                BinOp::Rem => {
                    if y == 0 {
                        return Err(ExprError::DivisionByZero);
                    }
                    x.checked_rem(y)
                }
                _ => unreachable!(),
            };
            result.ok_or(ExprError::Overflow).map(ExprValue::Number)
        }
        BinOp::Eq | BinOp::Ne => {
            let (l, r) = (eval(component, left)?, eval(component, right)?);
            let eq = match (&l, &r) {
                (ExprValue::Number(a), ExprValue::Number(b)) => a == b,
                (ExprValue::Bool(a), ExprValue::Bool(b)) => a == b,
                (ExprValue::String(a), ExprValue::String(b)) => a == b,
                _ => return Err(ExprError::TypeMismatch),
            };
            Ok(ExprValue::Bool(eq == (*op == BinOp::Eq)))
        }
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
            let (l, r) = (eval(component, left)?, eval(component, right)?);
            let (a, b) = match (&l, &r) {
                (ExprValue::Number(a), ExprValue::Number(b)) => (*a, *b),
                _ => return Err(ExprError::TypeMismatch),
            };
            let result = match op {
                BinOp::Lt => a < b,
                BinOp::Le => a <= b,
                BinOp::Gt => a > b,
                BinOp::Ge => a >= b,
                _ => unreachable!(),
            };
            Ok(ExprValue::Bool(result))
        }
    }
}
