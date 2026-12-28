//! Оконная обвязка поверх `winit` и сменного бэкенда рендеринга.
//!
//! Создаёт безрамочное окно (параметры берутся из [`Component::window_config`]),
//! рисует интерфейс программным растеризатором в RGBA-буфер, обрабатывает
//! ввод, перетаскивание за `<titlebar>` и команды управления окном
//! (`close()`, `minimize()`, `maximize()`, …).
//!
//! Бэкенд поддерживает несколько окон: главное окно и дочерние модальные
//! (`Component::modal`). Команда адресуется окну по [`WindowToken`], который
//! запоминается перед обработкой события.

mod a11y_bridge;
mod app;
mod cursor;
mod devtools;
mod events;
pub mod font;
mod geometry;
mod icon;
#[cfg(feature = "image-support")]
mod image;
mod interaction;
mod keyboard;
mod keys;
mod open_windows;
pub(crate) mod paint;
mod render_loop;
mod scrollbar;
#[cfg(feature = "devtools")]
mod snapshot;
mod state;
mod text;
pub(crate) mod tree_patch;
mod wheel;
mod windows;

// 0.20.0 (Этап 5): `run` заменён на `run_with_backend` — бэкенд передаётся
// фабрикой из фасада `light-fw`. Сигнатура фабрики использует `crate::window::Window`
// (re-экспорт winit), чтобы вызывающий код (`light-core`) не зависел от `winit`.
pub use app::run_with_backend;
#[cfg(feature = "window")]
pub use winit::window::Window;
// Курсоры: тесты light-core/tests/cursor.rs и публичный API
// `light_fw::window::{cursor_for, default_cursor_for, resolve_cursor}`.
pub use cursor::{cursor_for, default_cursor_for, resolve_cursor};
