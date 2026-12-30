//! Каталог компонентов: где искать метаданные крейта-компонента.
//!
//! Разрешение идёт в порядке: **workspace** → **vendor** → **crates.io**.
//! Реальные сетевые запросы спрятаны за фичей `network`; без неё crates.io
//! заменяется встроенным реестром (`registry.toml`), поэтому ядро CLI
//! собирается и тестируется без сети.

/// Каталог разрешения компонентов для проекта.
pub mod catalog;
/// Транспортный загрузчик `.crate` (retry + sha256); сетевой транспорт —
/// под `network`. Без `network` модуль собирается только в тестах: до S3.4
/// production-код ядра его не вызывает (clippy `-D warnings` без
/// `--all-features` иначе считает все элементы мёртвым кодом).
#[cfg(any(feature = "network", test))]
pub(crate) mod download;
/// Вспомогательные функции и запись зависимостей.
pub mod helpers;
/// Сетевые запросы к crates.io (за фичей `network`).
#[cfg(feature = "network")]
pub mod http;
/// Structured stderr logs for source/download/install stages.
pub mod log;
/// Source chain (workspace -> vendor -> pack -> store -> crates.io).
pub mod sources;
/// Типы данных и источник разрешения.
pub mod types;

pub use catalog::*;
pub use helpers::*;
#[cfg(feature = "network")]
pub use http::*;
pub use log::*;
pub use sources::*;
pub use types::*;

#[cfg(test)]
mod tests;
