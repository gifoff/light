//! Ядро CLI `light`: работа с манифестами, реестром, зависимостями и
//! шаблонами проектов без привязки к терминальному интерфейсу.

#![deny(missing_docs)]

pub mod add;
pub mod backup;
/// Сборка приложения: `cargo build --release` и поиск бинарного файла.
pub mod build;
/// ТЗ 0.25.0 S2.1: возможности CLI (`light capabilities`).
pub mod capabilities;
pub mod cargo;
/// Автоматическая проверка недостающих компонентов перед dev/build.
pub mod check;
/// ТЗ 0.25.0 S2.6a (C4): проверка совместимости компонентов до скачивания.
pub mod compatibility;
/// ТЗ 0.25.0 S2.6b-1: метаданные компонента (`light info`, `light search`).
pub mod component_info;
/// Супервизор `light dev`: горячая перезагрузка приложения с восстановлением
/// состояния.
pub mod dev;
/// ТЗ 0.16.0: клиент DevTools по TCP (TREE/LAYOUT/FIND/TYPE/KEY/SHOT и др.).
pub mod devtools;
/// ТЗ 0.25.0 S2.6a (C4): единая диагностика «что → почему → что делать».
pub mod diagnostics;
pub mod doctor;
pub mod edit;
/// Типы ошибок CLI.
pub mod error;
pub mod fetch;
pub mod init;
pub mod lockfile;
/// Метаданные компонентов и разбор `Cargo.toml`.
pub mod manifest;
/// Метаданные и валидация скачанного `.crate`.
pub mod metadata;
/// ТЗ 0.25.0 S2.1: коды возврата процесса и машиночитаемый JSON-ошибка.
pub mod output;
/// ТЗ 0.25.0 S3.2: signed deterministic component packs (`.lightpack`).
#[cfg(feature = "archive")]
pub mod pack;
pub mod process;
/// Анализ проекта: зависимости, шаблоны и рекомендации.
pub mod project;
pub mod publish;
/// Встроенный реестр компонентов Light.
pub mod registry;
/// Конфигурация реестра (`registry` в `light.config.json`).
pub mod registry_config;
pub mod remove;
/// Формирование отчёта о состоянии проекта.
pub mod report;
/// Подбор компонентов, необходимых для шаблонов проекта.
pub mod resolve;
/// Сканирование HTML-шаблонов проекта.
pub mod scan;
pub mod search;
/// ТЗ 0.16.0: Session Recorder — журнал действий агента в `.light/agent-sessions/`.
pub mod session;
/// ТЗ 0.25.0 S3.3: local content-addressed store.
#[cfg(feature = "archive")]
pub mod store;
pub mod update;
pub mod vendor;
/// ТЗ 0.25.0 S2.3: чистые условия ожидания `light devtools wait`.
pub mod wait;

pub use error::{Error, Result};

/// Перекрёстная зависимость: `semver` — часть публичного контракта
/// [`fetch::RemoteRegistry`] (`latest_version_with`, [`fetch::RegistryVersion`]).
pub use semver;
