//! Логика команды `light add`: план и применение добавления компонента.
//!
//! Разделение на [`plan_add`] (только чтение) и [`apply_add`] (мутации) даёт
//! `--dry-run` «бесплатно» и делает проверки тестируемыми без записи на диск.
//! Перед мутациями создаётся резервная копия; при любой ошибке (включая провал
//! `cargo check`) проект восстанавливается.

/// Применение плана: мутации проекта и проверка сборки.
pub mod apply;
/// Вспомогательные функции: строки зависимостей, выбор фичи, разбор требований.
pub mod helpers;
/// Планирование: построение [`AddPlan`] без записи на диск.
pub mod plan;
/// Политика подтверждения до resolve: [`confirm_policy`].
pub mod policy;
/// Типы данных: [`AddOptions`], [`AddPlan`], [`AddOutcome`], [`RequiredComponent`].
pub mod types;

#[cfg(test)]
mod tests;

pub use apply::*;
pub use helpers::*;
pub use plan::*;
pub use policy::*;
pub use types::*;
