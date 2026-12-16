//! Инфраструктура данных для виджетов light-fw-ui (0.23.0): виртуальная
//! прокрутка, обработчики таблиц/списков и их модель.
//!
//! * [`math`] — математика виртуального окна: видимый диапазон строк,
//!   спейсеры, максимальное смещение.
//! * [`model`] — модели данных: трейты [`Row`] / [`ListItem`] и простые
//!   текстовые реализации [`TextRow`] / [`TextItem`].
//! * [`handle`] — [`TableHandle`] / [`ListHandle`]: данные в `RefCell`,
//!   смещение прокрутки, колбэки приложения.
//! * [`registry`] — thread-local реестр handle'ов по `source` (`Weak`).
//!
//! Публичный API: `use light_fw_ui::data::{TableHandle, ListHandle, Row,
//! ListItem, TextRow, TextItem, SortDirection};`

pub mod math;
pub mod model;
pub mod registry;

pub(crate) mod theme;

mod handle;

#[cfg(feature = "widget-table")]
pub use handle::{SortDirection, TableConfig, TableHandle, TableMode};

#[cfg(feature = "widget-list")]
pub use handle::ListHandle;

#[cfg(feature = "widget-table")]
pub use model::{Row, TextRow};

#[cfg(feature = "widget-list")]
pub use model::{ListItem, TextItem};
