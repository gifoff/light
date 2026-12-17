//! Handle виджета `<list>`: владеет элементами, смещением прокрутки и
//! колбэком `on_load_more` (бесконечная подгрузка).
//!
//! Виджет получает handle по `source` через thread-local реестр
//! ([`super::super::registry::list`]).
//!
//! Сильная ссылка `Rc` должна удерживаться приложением: реестр хранит
//! только `Weak`, и после освобождения приложения handle удаляется.

use std::cell::RefCell;
use std::rc::Rc;

use super::super::model::ListItem;
use super::super::registry;
use super::OnLoadMore;
use light_fw_core::reactive::request_repaint;

/// Стирает тип значения в `Rc<dyn ListItem>`.
fn rc_item<T: ListItem>(item: T) -> Rc<dyn ListItem> {
    Rc::new(item)
}

/// Handle виджета `<list>`: владеет элементами, смещением прокрутки и
/// колбэком `on_load_more` (бесконечная подгрузка).
///
/// Виджет получает handle по `source` через thread-local реестр
/// ([`super::super::registry::list`]).
///
/// Сильная ссылка `Rc` должна удерживаться приложением: реестр хранит
/// только `Weak`, и после освобождения приложения handle удаляется.
pub struct ListHandle {
    /// Ключ handle (`source` атрибута).
    source: String,
    /// Элементы (обобщённый вид, общая ссылка).
    items: RefCell<Vec<Rc<dyn ListItem>>>,
    /// Текущее смещение прокрутки (пиксели); виджет записывает его при
    /// `Event::Scroll`. Клампится виджетом при рендере.
    scroll_offset: RefCell<f32>,
    /// Колбэк: бесконечная подгрузка (текущее количество элементов).
    on_load_more: OnLoadMore,
}

impl ListHandle {
    /// Создаёт handle с начальными элементами и регистрирует его в реестре
    /// по `source`.
    ///
    /// `items` — итерируемое множество значений, реализующих
    /// [`ListItem`].
    pub fn new<I, T>(source: impl Into<String>, items: I) -> Rc<Self>
    where
        I: IntoIterator<Item = T>,
        T: ListItem,
    {
        let handle = Rc::new(Self {
            source: source.into(),
            items: RefCell::new(items.into_iter().map(rc_item).collect()),
            scroll_offset: RefCell::new(0.0),
            on_load_more: RefCell::new(None),
        });
        registry::register_list(&handle.source, Rc::downgrade(&handle));
        handle
    }

    /// Ключ handle (`source` атрибута).
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Количество элементов.
    pub fn len(&self) -> usize {
        self.items.borrow().len()
    }

    /// Пусто ли (нет элементов).
    pub fn is_empty(&self) -> bool {
        self.items.borrow().is_empty()
    }

    /// Элемент по индексу (общая ссылка `Rc`) или `None` за границей.
    pub fn item_at(&self, index: usize) -> Option<Rc<dyn ListItem>> {
        self.items.borrow().get(index).cloned()
    }

    /// Заменяет все элементы. Смещение прокрутки сохраняется; виджет
    /// клампит его к новому содержимому при рендере.
    ///
    /// Вызывает [`request_repaint`] — данные не реактивные.
    ///
    /// Заём `RefCell` освобождается **до** вызова [`request_repaint`]:
    /// обработчик запроса перерисовки может читать handle (например,
    /// `len()`), поэтому заём не должен удерживаться.
    pub fn set_items<I, T>(&self, items: I)
    where
        I: IntoIterator<Item = T>,
        T: ListItem,
    {
        let items: Vec<Rc<dyn ListItem>> = items.into_iter().map(rc_item).collect();
        {
            let mut borrowed = self.items.borrow_mut();
            borrowed.clear();
            borrowed.extend(items);
        }
        request_repaint();
    }

    /// Добавляет элементы (режим `infinite`).
    ///
    /// Вызывает [`request_repaint`] — данные не реактивные.
    pub fn append_items<I, T>(&self, items: I)
    where
        I: IntoIterator<Item = T>,
        T: ListItem,
    {
        let items: Vec<Rc<dyn ListItem>> = items.into_iter().map(rc_item).collect();
        self.items.borrow_mut().extend(items);
        request_repaint();
    }

    /// Текущее смещение прокрутки (пиксели).
    pub fn scroll_offset(&self) -> f32 {
        *self.scroll_offset.borrow()
    }

    /// Записывает смещение прокрутки (виджет вызывает его при `Event::Scroll`).
    pub fn set_scroll_offset(&self, offset: f32) {
        *self.scroll_offset.borrow_mut() = offset;
    }

    /// Устанавливает колбэк бесконечной подгрузки (заменяет предыдущий).
    pub fn set_on_load_more(&self, callback: impl Fn(usize) + 'static) {
        *self.on_load_more.borrow_mut() = Some(Rc::new(callback));
    }

    /// Вызывает колбэк бесконечной подгрузки с текущим количеством элементов
    /// (no-op, если колбэк не задан).
    ///
    /// Колбэк вызывается по клону `Rc`: заём `RefCell` освобождён до вызова,
    /// поэтому из колбэка безопасно переприсваивать `on_load_more`.
    pub fn load_more(&self) {
        let count = self.items.borrow().len();
        // Явный `let`: заём `RefCell` должен освободиться до вызова колбэка.
        let callback = self.on_load_more.borrow().clone();
        if let Some(callback) = callback {
            (callback)(count);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::model::{ListItem, TextItem};
    use super::*;

    /// B3.6: рекурсивность для `ListHandle` — `set_items` из колбэка.
    #[test]
    fn set_items_is_reentrant_from_callback() {
        let handle = ListHandle::new("l-reentrant", vec![TextItem::new("i0", "a".to_string())]);
        let handle_for_cb = handle.clone();
        handle.set_on_load_more(move |_| {
            let new_items: Vec<TextItem> = (0..3)
                .map(|i| TextItem::new(format!("n{i}"), "x".to_string()))
                .collect();
            handle_for_cb.set_items(new_items);
        });
        handle.load_more();
        assert_eq!(handle.len(), 3);
        assert_eq!(handle.item_at(0).unwrap().item_id(), "n0");
    }

    /// D1: `set_items` не должен держать заём `RefCell` при вызове
    /// [`request_repaint`] — обработчик запроса перерисовки может читать
    /// handle (`len()`); иначе `borrow()` упало бы в панику.
    #[test]
    fn list_set_items_with_reading_requester() {
        let handle = ListHandle::new("l-repaint", vec![TextItem::new("i0", "a".to_string())]);
        let handle_cb = handle.clone();
        let calls = Rc::new(RefCell::new(0usize));
        let calls_cb = calls.clone();
        light_fw_core::reactive::set_repaint_requester(move || {
            let _ = handle_cb.len();
            *calls_cb.borrow_mut() += 1;
        });
        handle.set_items(vec![TextItem::new("i1", "b".to_string())]);
        assert_eq!(*calls.borrow(), 1, "requester вызван один раз");
        assert_eq!(handle.len(), 1);
        assert_eq!(handle.item_at(0).unwrap().item_id(), "i1");
    }

    /// Рекурсивность для `ListHandle`: переприсваивание `on_load_more` из
    /// самого колбэка.
    #[test]
    fn list_load_more_rebind_inside_callback() {
        let handle = ListHandle::new("l-rebind-load", vec![TextItem::new("i0", "a".to_string())]);
        let handle_cb = handle.clone();
        let calls = Rc::new(RefCell::new(0usize));
        let calls_cb = calls.clone();
        handle.set_on_load_more(move |count| {
            assert_eq!(count, 1);
            let calls_inner = calls_cb.clone();
            handle_cb.set_on_load_more(move |count| {
                *calls_inner.borrow_mut() = count;
            });
        });
        handle.load_more();
        assert_eq!(*calls.borrow(), 0, "до ребинда вызывается старый колбэк");
        handle.load_more();
        assert_eq!(*calls.borrow(), 1, "после ребинда вызывается новый колбэк");
    }

    /// `item_at` возвращает общую `Rc<dyn ListItem>` (см. `row_at_returns_shared_rc`).
    #[test]
    fn item_at_returns_shared_rc() {
        let handle = ListHandle::new("l-item-rc", vec![TextItem::new("i0", "a".to_string())]);
        let first: Rc<dyn ListItem> = handle.item_at(0).expect("элемент 0 существует");
        let second: Rc<dyn ListItem> = handle.item_at(0).expect("элемент 0 существует");
        assert_eq!(first.item_id(), "i0");
        assert!(
            std::ptr::eq(
                &*first as *const dyn ListItem,
                &*second as *const dyn ListItem
            ),
            "item_at возвращает общую ссылку на один экземпляр"
        );
    }

    /// `ListHandle`: `set_items` / `append_items` / `load_more`.
    #[test]
    fn list_handle_set_and_append() {
        let handle = ListHandle::new("l-basic", vec![TextItem::new("i0", "a".to_string())]);
        handle.append_items(vec![TextItem::new("i1", "b".to_string())]);
        assert_eq!(handle.len(), 2);
        handle.set_items(vec![TextItem::new("i2", "c".to_string())]);
        assert_eq!(handle.len(), 1);
        assert_eq!(handle.item_at(0).unwrap().item_id(), "i2");
    }
}
