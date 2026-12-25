//! Автоматическая проверка недостающих компонентов перед `light dev` / `light build`.
//!
//! Сканирует шаблоны проекта, сопоставляет использованные теги/атрибуты с
//! реестром компонентов и, если что-то не установлено, выводит предупреждение
//! и спрашивает пользователя, установить ли компоненты автоматически
//! (в неинтерактивном режиме устанавливает их без вопроса).

/// Внутренние помощники: тег-сканер, сопоставление, префикс-атрибутов.
pub(crate) mod helpers;
/// Явная политика автоустановки (C2): `InteractionPolicy`, `decide_interaction`,
/// `ensure_components_present_with_policy`.
pub mod interaction;
/// Публичное API: `ensure_components_present`, `scan_used_tags`, `compare_tags`.
pub mod run;
/// Типы данных: `ComponentInfo`, `AvailableComponent`, `Conflict`, `CheckReport`.
pub mod types;

pub use interaction::*;
pub use run::*;
pub use types::*;

#[cfg(test)]
mod tests;
