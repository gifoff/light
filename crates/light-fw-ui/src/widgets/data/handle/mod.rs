//! Обработчики (handles) для виджетов `<table>` и `<list>` (0.23.0).
//!
//! Handle владеет данными (строки/элементы) в не-реактивном `RefCell`,
//! смещением прокрутки и колбэками приложения. Экземпляр виджета
//! пересоздаётся при каждом рендере, поэтому все постоянное состояние живёт
//! в handle.
//!
//! Handle создаётся через [`TableHandle::new`] / [`ListHandle::new`] — он
//! регистрирует себя в thread-local реестре по `source` ([`super::registry`]).
//! Сильная ссылка `Rc` должна удерживаться приложением (например, локальная
//! переменная в `main`): реестр хранит только `Weak`, и после освобождения
//! приложения handle удаляется.
//!
//! Данные — не реактивные свойства: `set_rows` / `set_items` / `append_*`
//! сами вызывают [`light_fw_core::reactive::request_repaint`], чтобы окно
//! перерисовалось после замены данных.
//!
//! Модуль разбит на подмодули [`table`] (`TableHandle`) и [`list`]
//! (`ListHandle`).

use std::cell::RefCell;
use std::rc::Rc;

#[cfg(feature = "widget-table")]
pub mod table;

#[cfg(feature = "widget-list")]
pub mod list;

#[cfg(feature = "widget-table")]
pub use table::{SortDirection, TableConfig, TableHandle, TableMode};

#[cfg(feature = "widget-list")]
pub use list::ListHandle;

/// Тип общего колбэка (используется и в `TableHandle`, и в `ListHandle`):
/// колбэк хранится в `Rc<dyn Fn>`: вызов идёт по клону `Rc`, поэтому заём
/// `RefCell` освобождён до вызова — колбэк может переприсваивать сам себя
/// (реэнтри).
type OnLoadMore = RefCell<Option<Rc<dyn Fn(usize)>>>;
