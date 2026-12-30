//! Формат и управление `light.lock`.
//!
//! `light.lock` фиксирует установленные компоненты и их версии (по аналогии с
//! `Cargo.lock`), обеспечивая воспроизводимость сборки. Файл генерируется
//! автоматически командами `light add`/`remove`/`update`/`lock` — вручную
//! редактировать его не нужно.

/// Сбор и анализ проекта для построения lock-файла.
pub mod project;
#[cfg(test)]
mod tests;
/// Типы данных и основные функции для работы с lock-файлом.
pub mod types;
/// Shared verification: `verify_project_lock` + typed `LockIssue`.
pub mod verify;

pub use project::*;
pub use types::*;
pub use verify::*;
