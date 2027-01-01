//! Команда `light init`: создание скелета нового проекта Light.
//!
//! Модуль генерирует минимальный проект: `Cargo.toml` с зависимостью `light-fw`,
//! самодостаточный `src/main.rs` (окно с текстом «Hello, Light!»), `.gitignore`
//! и `light.lock`. Внешние эффекты (проверка `cargo`) идут через трейт
//! [`CommandRunner`], поэтому логика тестируется без запуска процессов.

/// Константы конфигурации и версии.
pub mod config;
/// Генерация файлов: `validate_name`, `project_dir`, `cargo_toml`, `main_rs`.
pub mod generate;
/// Применение плана: `plan`, `require_cargo`, `scaffold`, `apply`.
pub mod run;
/// Маркер `AGENTS.md`, фингерпринт шаблонов и `update_agents`.
pub mod sync;
/// Типы данных для планирования и отчёта.
pub mod types;

pub use config::*;
pub use generate::*;
pub use run::*;
pub use sync::*;
pub use types::*;

#[cfg(test)]
mod tests;
/// Тесты `AGENTS.md`, генерируемого `light init` (ТЗ AGENTS-BUILD-01).
#[cfg(test)]
mod tests_agents;
/// Тесты маркера/статуса/`update_agents` (ТЗ 0.25.0 S2.7a).
#[cfg(test)]
mod tests_sync;
