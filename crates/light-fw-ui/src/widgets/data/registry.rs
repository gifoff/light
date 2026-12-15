//! Thread-local реестр handle'ов по `source` (0.23.0).
//!
//! Реестр хранит только `Weak`-ссылки: сильная `Rc` удерживается приложением
//! (например, локальная переменная в `main`), поэтому handle удаляется вместе
//! с приложением. Виджет каждый рендер находит handle по `source` и работает
//! через `Rc`.
//!
//! Реестр thread-local: один handle на `source` в пределах UI-потока (ограничение
//! v1 из ТЗ 0.23.0: «source уникален в пределах UI-потока, multi-window —
//! разные id»).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

#[cfg(feature = "widget-table")]
use super::handle::TableHandle;

#[cfg(feature = "widget-list")]
use super::handle::ListHandle;

thread_local! {
    #[cfg(feature = "widget-table")]
    static TABLES: RefCell<HashMap<String, Weak<TableHandle>>> = RefCell::new(HashMap::new());
    #[cfg(feature = "widget-list")]
    static LISTS: RefCell<HashMap<String, Weak<ListHandle>>> = RefCell::new(HashMap::new());
}

/// Регистрирует table handle по `source` (вызывается из [`TableHandle::new`]).
#[cfg(feature = "widget-table")]
pub(crate) fn register_table(source: &str, handle: Weak<TableHandle>) {
    TABLES.with(|maps| maps.borrow_mut().insert(source.to_owned(), handle));
}

/// Регистрирует list handle по `source` (вызывается из [`ListHandle::new`]).
#[cfg(feature = "widget-list")]
pub(crate) fn register_list(source: &str, handle: Weak<ListHandle>) {
    LISTS.with(|maps| maps.borrow_mut().insert(source.to_owned(), handle));
}

/// Ищет table handle по `source`.
///
/// Возвращает `None`, если handle не зарегистрирован или уже освобождён
/// (сильная `Rc` упущена приложением).
#[cfg(feature = "widget-table")]
pub fn table(source: &str) -> Option<Rc<TableHandle>> {
    TABLES.with(|maps| {
        maps.borrow()
            .get(source)
            .and_then(|handle| handle.upgrade())
    })
}

/// Ищет list handle по `source`.
///
/// Возвращает `None`, если handle не зарегистрирован или уже освобождён
/// (сильная `Rc` упущена приложением).
#[cfg(feature = "widget-list")]
pub fn list(source: &str) -> Option<Rc<ListHandle>> {
    LISTS.with(|maps| {
        maps.borrow()
            .get(source)
            .and_then(|handle| handle.upgrade())
    })
}

#[cfg(test)]
mod tests {
    #[cfg(all(feature = "widget-table", feature = "widget-list"))]
    use super::super::model::TextItem;
    #[cfg(feature = "widget-table")]
    use super::super::model::TextRow;
    #[cfg(feature = "widget-table")]
    use super::*;

    /// Handle находится в реестре; после освобождения сильной ссылки — нет.
    #[test]
    #[cfg(feature = "widget-table")]
    fn registry_weak_semantics() {
        let handle = TableHandle::new("t-weak", vec![TextRow::new("r0", vec!["a".to_string()])]);
        assert!(table("t-weak").is_some());
        drop(handle);
        assert!(
            table("t-weak").is_none(),
            "после drop Rc handle должен исчезнуть из реестра"
        );
    }

    /// Таблицы и списки хранятся в отдельных реестрах.
    #[test]
    #[cfg(all(feature = "widget-table", feature = "widget-list"))]
    fn registry_separate_tables_and_lists() {
        let table_handle =
            TableHandle::new("t-both", vec![TextRow::new("r0", vec!["a".to_string()])]);
        let list_handle = ListHandle::new("l-both", vec![TextItem::new("i0", "a".to_string())]);
        assert!(table("t-both").is_some());
        assert!(list("l-both").is_some());
        assert!(list("t-both").is_none());
        assert!(table("l-both").is_none());
        drop(table_handle);
        drop(list_handle);
    }
}
