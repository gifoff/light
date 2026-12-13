//! Прокрутка колесом мыши/трекпада и DevTools-протокол `wheel`.
//!
//! Знаковая конвенция: положительная дельта скроллит **вниз** (`dy`) и
//! **вправо** (`dx`). GUI-цикл событий инвертирует дельту winit в
//! [`super::render_loop::WindowState::on_wheel`], поэтому реальное колесо
//! ведёт себя 1:1.

#[cfg(all(feature = "devtools", feature = "async-runtime"))]
use light_vdom::layout::{Layout, PlacedNode};

/// Ошибка разрешения целевого узла колеса.
#[derive(Debug, PartialEq, Eq)]
#[cfg(all(feature = "devtools", feature = "async-runtime"))]
pub(super) enum WheelTargetError {
    /// Узел с ключом отсутствует в раскладке.
    UnknownKey,
    /// Ни сам узел, ни его предки прокручиваемы не являются.
    NotScrollable,
}

/// Резолвит узел, которому нужно применить дельту колеса для ключа `key`:
/// сам узел или ближайший прокручиваемый предок (корень не учитывается).
///
/// Используется только DevTools-командой `WHEEL` — поэтому gated на те же
/// фичи, что и модуль команд в `devtools.rs`.
#[cfg(all(feature = "devtools", feature = "async-runtime"))]
pub(super) fn resolve_wheel_target<'a>(
    layout: &'a Layout,
    key: &str,
) -> Result<&'a PlacedNode, WheelTargetError> {
    if layout.node(key).is_none() {
        return Err(WheelTargetError::UnknownKey);
    }
    layout
        .first_scrollable(key)
        .ok_or(WheelTargetError::NotScrollable)
}
