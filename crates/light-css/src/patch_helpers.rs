//! Вспомогательные функции записи значений CSS в поля `StylePatch`.
//!
//! Каждая функция валидирует `CssValue` под конкретный тип поля и возвращает
//! ошибку с нейтральной позицией (0, 0), так как в момент `apply` позиция
//! в исходном CSS не сохраняется.

use crate::ast::{AlignKind, CssValue, Length};
use crate::error::CssError;

/// Записывает `Length` (px, % или auto) в целевое поле.
pub fn set_length(
    prop: &str,
    value: &CssValue,
    target: &mut Option<Length>,
) -> Result<(), CssError> {
    match value {
        CssValue::Length(l) => {
            *target = Some(*l);
            Ok(())
        }
        _ => Err(CssError::new(
            format!("неверное значение для {}: ожидается px, % или auto", prop),
            0,
            0,
        )),
    }
}

/// Записывает число (`f32`) в целевое поле.
pub fn set_number(prop: &str, value: &CssValue, target: &mut Option<f32>) -> Result<(), CssError> {
    match value {
        CssValue::Number(f) => {
            *target = Some(*f);
            Ok(())
        }
        _ => Err(CssError::new(
            format!("неверное значение для {}: ожидается число", prop),
            0,
            0,
        )),
    }
}

/// Записывает пиксельную длину в целевое поле.
pub fn set_px(prop: &str, value: &CssValue, target: &mut Option<f32>) -> Result<(), CssError> {
    match value {
        CssValue::Length(Length::Px(f)) => {
            *target = Some(*f);
            Ok(())
        }
        _ => Err(CssError::new(
            format!("неверное значение для {}: ожидается px", prop),
            0,
            0,
        )),
    }
}

/// Записывает hex-цвет в целевое поле.
pub fn set_color(prop: &str, value: &CssValue, target: &mut Option<u32>) -> Result<(), CssError> {
    match value {
        CssValue::Color(c) => {
            *target = Some(*c);
            Ok(())
        }
        _ => Err(CssError::new(
            format!("неверное значение для {}: ожидается hex-цвет", prop),
            0,
            0,
        )),
    }
}

/// Записывает целое число в целевое поле.
pub fn set_int(prop: &str, value: &CssValue, target: &mut Option<i32>) -> Result<(), CssError> {
    match value {
        CssValue::Integer(n) => {
            *target = Some(*n);
            Ok(())
        }
        _ => Err(CssError::new(
            format!("неверное значение для {}: ожидается целое число", prop),
            0,
            0,
        )),
    }
}

/// Записывает вид выравнивания в целевое поле.
pub fn set_align(
    prop: &str,
    value: &CssValue,
    target: &mut Option<AlignKind>,
) -> Result<(), CssError> {
    match value {
        CssValue::Ident(name) => match name.as_str() {
            "start" => {
                *target = Some(AlignKind::Start);
                Ok(())
            }
            "center" => {
                *target = Some(AlignKind::Center);
                Ok(())
            }
            "end" => {
                *target = Some(AlignKind::End);
                Ok(())
            }
            other => Err(CssError::new(
                format!("неверное значение для {}: {}", prop, other),
                0,
                0,
            )),
        },
        _ => Err(CssError::new(
            format!("неверное значение для {}", prop),
            0,
            0,
        )),
    }
}

/// Записывает булево значение (visible/hidden) в целевое поле.
pub fn set_bool(prop: &str, value: &CssValue, target: &mut Option<bool>) -> Result<(), CssError> {
    match value {
        CssValue::Ident(name) => match name.as_str() {
            "visible" => {
                *target = Some(true);
                Ok(())
            }
            "hidden" => {
                *target = Some(false);
                Ok(())
            }
            other => Err(CssError::new(
                format!("неверное значение для {}: {}", prop, other),
                0,
                0,
            )),
        },
        _ => Err(CssError::new(
            format!("неверное значение для {}", prop),
            0,
            0,
        )),
    }
}
