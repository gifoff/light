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

use std::cell::RefCell;
use std::rc::Rc;

use super::math::VirtualWindow;
use super::model::{ListItem, Row};
use super::registry;
use light_fw_core::reactive::request_repaint;

/// Стирает тип значения в `Rc<dyn Row>` (coercion не работает с обобщённым
/// итератором, поэтому через функцию с явным типом возврата).
fn rc_row<T: Row>(row: T) -> Rc<dyn Row> {
    Rc::new(row)
}

/// Стирает тип значения в `Rc<dyn ListItem>`.
fn rc_item<T: ListItem>(item: T) -> Rc<dyn ListItem> {
    Rc::new(item)
}

/// Направление сортировки.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDirection {
    /// По возрастанию.
    Ascending,
    /// По убыванию.
    Descending,
}

/// Режим отображения таблицы.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableMode {
    /// Виртуальная прокрутка: отрисовываются только видимые строки (+ буфер).
    Virtual,
    /// Пагинация: фиксированная страница из `page_size` строк.
    Pages,
    /// Бесконечная подгрузка: новые строки подгружаются у дна.
    Infinite,
}

/// Конфигурация виджета `<table>` (задаётся виджетом из атрибутов при рендере).
///
/// Хранится в handle, потому что экземпляр виджета пересоздаётся при каждом
/// рендере, а события (`on_event`) приходят на тот же экземпляр — виджету
/// нужна конфигурация и во время рендера, и во время событий.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TableConfig {
    /// Режим отображения.
    pub mode: TableMode,
    /// Высота одной строки (пиксели).
    pub row_height: f32,
    /// Высота видимой области скроллера (пиксели).
    pub height: f32,
    /// Дополнительное количество строк, отрисовываемых за границами видимой
    /// области (защита от мерцания).
    pub buffer: usize,
    /// Количество строк на страницу (режим `Pages`).
    pub page_size: usize,
}

impl Default for TableConfig {
    fn default() -> Self {
        Self {
            mode: TableMode::Virtual,
            row_height: 32.0,
            height: 300.0,
            buffer: 3,
            page_size: 20,
        }
    }
}

/// Типы хранения колбэков (alias, чтобы не нарушать `clippy::type_complexity`).
///
/// Колбэки хранятся в `Rc<dyn Fn>`: вызов идёт по клону `Rc`, поэтому заём
/// `RefCell` освобождён до вызова — колбэк может переприсваивать сам себя
/// (реэнтри).
type OnRowClick = RefCell<Option<Rc<dyn Fn(&str)>>>;
type OnLoadMore = RefCell<Option<Rc<dyn Fn(usize)>>>;
type OnPage = RefCell<Option<Rc<dyn Fn(usize)>>>;
type OnSort = RefCell<Option<Rc<dyn Fn(usize, SortDirection)>>>;

/// Handle виджета `<table>`: владеет строками, смещением прокрутки, страницей
/// (режим `pages`) и колбэками `on_row_click` / `on_load_more` / `on_page` /
/// `on_sort`.
///
/// Виджет получает handle по `source` через thread-local реестр
/// ([`super::registry::table`]).
///
/// Сильная ссылка `Rc` должна удерживаться приложением: реестр хранит
/// только `Weak`, и после освобождения приложения handle удаляется.
pub struct TableHandle {
    /// Ключ handle (`source` атрибута).
    source: String,
    /// Строки (обобщённый вид, общая ссылка).
    rows: RefCell<Vec<Rc<dyn Row>>>,
    /// Текущее смещение прокрутки (пиксели); виджет записывает его при
    /// `Event::Scroll`. Клампится виджетом при рендере.
    scroll_offset: RefCell<f32>,
    /// Колбэк: клик по строке (идентификатор строки).
    on_row_click: OnRowClick,
    /// Колбэк: бесконечная подгрузка (текущее количество строк).
    on_load_more: OnLoadMore,
    /// Колбэк: смена страницы (номер страницы, 0-индексированная).
    on_page: OnPage,
    /// Колбэк: сортировка (индекс колонки + направление).
    on_sort: OnSort,
    /// Последняя сортировка (для переключения направления).
    last_sort: RefCell<Option<(usize, SortDirection)>>,
    /// Текущая страница (режим `pages`), 0-индексированная.
    page: RefCell<usize>,
    /// Конфигурация виджета (задаётся виджетом при рендере).
    config: RefCell<TableConfig>,
}

impl TableHandle {
    /// Создаёт handle с начальными строками и регистрирует его в реестре
    /// по `source`.
    ///
    /// `rows` — итерируемое множество значений, реализующих [`Row`].
    pub fn new<I, T>(source: impl Into<String>, rows: I) -> Rc<Self>
    where
        I: IntoIterator<Item = T>,
        T: Row,
    {
        let handle = Rc::new(Self {
            source: source.into(),
            rows: RefCell::new(rows.into_iter().map(rc_row).collect()),
            scroll_offset: RefCell::new(0.0),
            on_row_click: RefCell::new(None),
            on_load_more: RefCell::new(None),
            on_page: RefCell::new(None),
            on_sort: RefCell::new(None),
            last_sort: RefCell::new(None),
            page: RefCell::new(0),
            config: RefCell::new(TableConfig::default()),
        });
        registry::register_table(&handle.source, Rc::downgrade(&handle));
        handle
    }

    /// Ключ handle (`source` атрибута).
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Количество строк.
    pub fn len(&self) -> usize {
        self.rows.borrow().len()
    }

    /// Пусто ли (нет строк).
    pub fn is_empty(&self) -> bool {
        self.rows.borrow().is_empty()
    }

    /// Строка по индексу (общая ссылка `Rc`) или `None` за границей.
    pub fn row_at(&self, index: usize) -> Option<Rc<dyn Row>> {
        self.rows.borrow().get(index).cloned()
    }

    /// Заменяет все строки. Страница клампится к новому количеству строк
    /// (если текущая страница больше нет — ставится последняя, смещение
    /// сбрасывается); смещение прокрутки сохраняется, виджет клампит его к
    /// новому содержимому при рендере (по ТЗ: при смене фильтра скролл
    /// клампится, а не сбрасывается).
    ///
    /// Вызывает [`request_repaint`] — данные не реактивные.
    pub fn set_rows<I, T>(&self, rows: I)
    where
        I: IntoIterator<Item = T>,
        T: Row,
    {
        let rows: Vec<Rc<dyn Row>> = rows.into_iter().map(rc_row).collect();
        {
            let mut borrowed = self.rows.borrow_mut();
            borrowed.clear();
            borrowed.extend(rows);
        }
        self.clamp_page();
        request_repaint();
    }

    /// Клампит страницу в последнюю после изменения количества строк; при
    /// клампите сбрасывает смещение прокрутки (оно локально для страницы).
    fn clamp_page(&self) {
        let total = self.rows.borrow().len();
        let config = self.config();
        let last = total.div_ceil(config.page_size).saturating_sub(1);
        if self.current_page() > last {
            *self.page.borrow_mut() = last;
            *self.scroll_offset.borrow_mut() = 0.0;
        }
    }

    /// Добавляет строки (режим `infinite`).
    ///
    /// Вызывает [`request_repaint`] — данные не реактивные.
    pub fn append_rows<I, T>(&self, rows: I)
    where
        I: IntoIterator<Item = T>,
        T: Row,
    {
        let rows: Vec<Rc<dyn Row>> = rows.into_iter().map(rc_row).collect();
        self.rows.borrow_mut().extend(rows);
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

    /// Устанавливает колбэк клика по строке (заменяет предыдущий).
    pub fn set_on_row_click(&self, callback: impl Fn(&str) + 'static) {
        *self.on_row_click.borrow_mut() = Some(Rc::new(callback));
    }

    /// Устанавливает колбэк бесконечной подгрузки (заменяет предыдущий).
    pub fn set_on_load_more(&self, callback: impl Fn(usize) + 'static) {
        *self.on_load_more.borrow_mut() = Some(Rc::new(callback));
    }

    /// Устанавливает колбэк смены страницы (заменяет предыдущий).
    pub fn set_on_page(&self, callback: impl Fn(usize) + 'static) {
        *self.on_page.borrow_mut() = Some(Rc::new(callback));
    }

    /// Устанавливает колбэк сортировки (заменяет предыдущий).
    pub fn set_on_sort(&self, callback: impl Fn(usize, SortDirection) + 'static) {
        *self.on_sort.borrow_mut() = Some(Rc::new(callback));
    }

    /// Вызывает колбэк клика по строке (no-op, если колбэк не задан).
    ///
    /// Колбэк вызывается по клону `Rc`: заём `RefCell` освобождён до вызова,
    /// поэтому из колбэка безопасно переприсваивать `on_row_click`.
    pub fn click_row(&self, row_id: &str) {
        // Явный `let`: заём `RefCell` должен освободиться до вызова колбэка.
        let callback = self.on_row_click.borrow().clone();
        if let Some(callback) = callback {
            (callback)(row_id);
        }
    }

    /// Вызывает колбэк бесконечной подгрузки с текущим количеством строк
    /// (no-op, если колбэк не задан).
    ///
    /// Колбэк вызывается по клону `Rc`: заём `RefCell` освобождён до вызова,
    /// поэтому из колбэка безопасно переприсваивать `on_load_more`.
    pub fn load_more(&self) {
        let count = self.rows.borrow().len();
        // Явный `let`: заём `RefCell` должен освободиться до вызова колбэка.
        let callback = self.on_load_more.borrow().clone();
        if let Some(callback) = callback {
            (callback)(count);
        }
    }

    /// Текущий номер страницы (режим `pages`), 0-индексированный.
    pub fn current_page(&self) -> usize {
        *self.page.borrow()
    }

    /// Устанавливает номер страницы (режим `pages`) и сбрасывает смещение
    /// прокрутки в нуль: смещение локально для страницы (при смене страницы
    /// скроллер рисуется с начала страницы). Страница клампится в последнюю.
    ///
    /// Вызывает колбэк `on_page` (no-op, если колбэк не задан) и
    /// [`request_repaint`] — данные не реактивные.
    pub fn set_page(&self, page: usize) {
        let total = self.rows.borrow().len();
        let config = self.config();
        let total_pages = total.div_ceil(config.page_size);
        let page = page.min(total_pages.saturating_sub(1));
        *self.page.borrow_mut() = page;
        *self.scroll_offset.borrow_mut() = 0.0;
        // Явный `let`: заём `RefCell` должен освободиться до вызова колбэка.
        let callback = self.on_page.borrow().clone();
        if let Some(callback) = callback {
            (callback)(page);
        }
        request_repaint();
    }

    /// Устанавливает конфигурацию виджета (вызывается виджетом при рендере).
    pub fn set_config(&self, config: TableConfig) {
        *self.config.borrow_mut() = config;
    }

    /// Текущая конфигурация виджета.
    pub fn config(&self) -> TableConfig {
        *self.config.borrow()
    }

    /// Переход на следующую страницу (режим `pages`): клампит в последнюю
    /// страницу, устанавливает страницу и вызывает колбэк `on_page`.
    pub fn next_page(&self) {
        let config = self.config();
        let total = self.rows.borrow().len();
        // page_size гарантированно > 0: виджет клампит его к 1 при парсинге.
        let total_pages = total.div_ceil(config.page_size);
        let new_page = (self.current_page() + 1).min(total_pages.saturating_sub(1));
        self.set_page(new_page);
    }

    /// Переход на предыдущую страницу (режим `pages`): клампит в первую
    /// страницу, устанавливает страницу и вызывает колбэк `on_page`.
    pub fn prev_page(&self) {
        let new_page = self.current_page().saturating_sub(1);
        self.set_page(new_page);
    }

    /// Нужно ли подгрузить больше строк (режим `infinite`): смещение `offset`
    /// в пределах `threshold` пикселей от дна содержимого.
    ///
    /// В режимах `virtual`/`pages` всегда `false`.
    pub fn should_load_more(&self, offset: f32, threshold: f32) -> bool {
        let config = self.config();
        if config.mode != TableMode::Infinite {
            return false;
        }
        let total = self.rows.borrow().len();
        let window = VirtualWindow::new(total, config.row_height, config.height, config.buffer);
        window.near_bottom(offset, threshold)
    }

    /// Вызывает колбэк сортировки: первая сортировка колонки — по возрастанию,
    /// повторная — с переключением направления (no-op, если колбэк не задан).
    pub fn sort(&self, column: usize) {
        let direction = match *self.last_sort.borrow() {
            Some((last_column, last_direction)) if last_column == column => match last_direction {
                SortDirection::Ascending => SortDirection::Descending,
                SortDirection::Descending => SortDirection::Ascending,
            },
            _ => SortDirection::Ascending,
        };
        *self.last_sort.borrow_mut() = Some((column, direction));
        // Явный `let`: заём `RefCell` должен освободиться до вызова колбэка.
        let callback = self.on_sort.borrow().clone();
        if let Some(callback) = callback {
            (callback)(column, direction);
        }
    }
}

/// Handle виджета `<list>`: владеет элементами, смещением прокрутки и
/// колбэком `on_load_more` (бесконечная подгрузка).
///
/// Виджет получает handle по `source` через thread-local реестр
/// ([`super::registry::list`]).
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
    pub fn set_items<I, T>(&self, items: I)
    where
        I: IntoIterator<Item = T>,
        T: ListItem,
    {
        let items: Vec<Rc<dyn ListItem>> = items.into_iter().map(rc_item).collect();
        let mut borrowed = self.items.borrow_mut();
        borrowed.clear();
        borrowed.extend(items);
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
    use super::super::model::{ListItem, Row, TextItem, TextRow};
    use super::*;

    /// Создаёт handle с 3 строками.
    fn three_rows() -> Vec<TextRow> {
        (0..3)
            .map(|i| TextRow::new(format!("r{i}"), vec![format!("cell {i}").to_string()]))
            .collect()
    }

    /// `new` регистрирует handle в реестре; поиск по `source` находит его.
    #[test]
    fn handle_registered_in_registry() {
        let handle = TableHandle::new("t-test", three_rows());
        assert_eq!(handle.len(), 3);
        let found = super::registry::table("t-test");
        assert!(found.is_some(), "handle должен быть найден в реестре");
        assert_eq!(found.unwrap().len(), 3);
    }

    /// `set_rows` заменяет строки.
    #[test]
    fn set_rows_replaces() {
        let handle = TableHandle::new("t-rows", three_rows());
        let new_rows: Vec<TextRow> = vec![TextRow::new("n0", vec!["a".to_string()])];
        handle.set_rows(new_rows);
        assert_eq!(handle.len(), 1);
        assert_eq!(handle.row_at(0).unwrap().row_id(), "n0");
    }

    /// `append_rows` добавляет строки к существующим.
    #[test]
    fn append_rows_appends() {
        let handle = TableHandle::new("t-append", three_rows());
        handle.append_rows(vec![TextRow::new("r3", vec!["d".to_string()])]);
        assert_eq!(handle.len(), 4);
        assert_eq!(handle.row_at(3).unwrap().row_id(), "r3");
    }

    /// B3.6: рекурсивность — `set_rows` из колбэка handle не приводит к
    /// панике `RefCell already borrowed` и применяет новые строки.
    #[test]
    fn set_rows_is_reentrant_from_callback() {
        let handle = TableHandle::new("t-reentrant", three_rows());
        let handle_for_cb = handle.clone();
        handle.set_on_load_more(move |_| {
            let new_rows: Vec<TextRow> = (0..5)
                .map(|i| TextRow::new(format!("n{i}"), vec!["x".to_string()]))
                .collect();
            handle_for_cb.set_rows(new_rows);
        });
        handle.load_more();
        assert_eq!(handle.len(), 5, "set_rows из колбэка должен примениться");
        assert_eq!(handle.row_at(0).unwrap().row_id(), "n0");
    }

    /// B3.6: рекурсивность — `append_rows` из колбэка не приводит к панике.
    #[test]
    fn append_rows_is_reentrant_from_callback() {
        let handle = TableHandle::new("t-reentrant-append", three_rows());
        let handle_for_cb = handle.clone();
        handle.set_on_load_more(move |_| {
            handle_for_cb.append_rows(vec![TextRow::new("r3", vec!["d".to_string()])]);
        });
        handle.load_more();
        assert_eq!(handle.len(), 4);
    }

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

    /// Смещение прокрутки записывается и читается.
    #[test]
    fn scroll_offset_roundtrip() {
        let handle = TableHandle::new("t-offset", three_rows());
        assert_eq!(handle.scroll_offset(), 0.0);
        handle.set_scroll_offset(123.5);
        assert_eq!(handle.scroll_offset(), 123.5);
    }

    /// `next_page` переходит на следующую страницу и клемпит в последнюю.
    #[test]
    fn next_page_advances_and_clamps() {
        let handle = TableHandle::new(
            "t-next-page",
            (0..10).map(|_| TextRow::new("r", vec!["x".to_string()])),
        );
        handle.set_config(TableConfig {
            page_size: 4,
            ..TableConfig::default()
        });
        // 10 строк / page_size 4 = ceil(10/4) = 3 страницы (0, 1, 2).
        assert_eq!(handle.current_page(), 0);
        handle.next_page();
        assert_eq!(handle.current_page(), 1);
        handle.next_page();
        assert_eq!(handle.current_page(), 2);
        handle.next_page();
        assert_eq!(handle.current_page(), 2, "не уходит за последнюю страницу");
    }

    /// `prev_page` переходит на предыдущую страницу и клемпит в первую.
    #[test]
    fn prev_page_advances_and_clamps() {
        let handle = TableHandle::new(
            "t-prev-page",
            (0..10).map(|_| TextRow::new("r", vec!["x".to_string()])),
        );
        handle.set_config(TableConfig {
            page_size: 4,
            ..TableConfig::default()
        });
        handle.set_page(2);
        handle.prev_page();
        assert_eq!(handle.current_page(), 1);
        handle.prev_page();
        assert_eq!(handle.current_page(), 0);
        handle.prev_page();
        assert_eq!(handle.current_page(), 0, "не уходит ниже первой страницы");
    }

    /// `set_page` сдвигает смещение прокрутки в нуль: смещение локально для
    /// страницы (при смене страницы скроллер рисуется с начала страницы).
    #[test]
    fn set_page_moves_offset_to_zero_within_page() {
        let handle = TableHandle::new(
            "t-page-offset",
            (0..100).map(|_| TextRow::new("r", vec!["x".to_string()])),
        );
        handle.set_config(TableConfig {
            page_size: 20,
            ..TableConfig::default()
        });
        handle.set_page(1);
        // Смещение локально для страницы: после смены страницы оно всегда 0.
        assert_eq!(handle.scroll_offset(), 0.0);
        handle.set_page(0);
        assert_eq!(handle.scroll_offset(), 0.0);
    }

    /// `set_page` клампит в последнюю страницу (не уходит за неё).
    #[test]
    fn set_page_clamps_to_last_page() {
        let handle = TableHandle::new(
            "t-page-clamp",
            (0..10).map(|_| TextRow::new("r", vec!["x".to_string()])),
        );
        handle.set_config(TableConfig {
            page_size: 4,
            ..TableConfig::default()
        });
        // 10 строк / page_size 4 = 3 страницы (0, 1, 2).
        handle.set_page(999);
        assert_eq!(handle.current_page(), 2, "страница клампится в последнюю");
        assert_eq!(handle.scroll_offset(), 0.0);
    }

    /// `set_rows`: при сокращении строк страница клампится, смещение сбрасывается.
    #[test]
    fn set_rows_clamps_page() {
        let handle = TableHandle::new(
            "t-rows-page",
            (0..100).map(|_| TextRow::new("r", vec!["x".to_string()])),
        );
        handle.set_config(TableConfig {
            page_size: 20,
            ..TableConfig::default()
        });
        handle.set_page(4);
        assert_eq!(handle.current_page(), 4);
        // 15 строк → 1 страница → страница клампится в 0, смещение сбрасывается.
        handle.set_rows((0..15).map(|_| TextRow::new("r", vec!["x".to_string()])));
        assert_eq!(handle.current_page(), 0, "страница клампится после set_rows");
        assert_eq!(handle.scroll_offset(), 0.0);
    }

    /// `set_page` запрашивает перерисовку (данные не реактивные).
    #[test]
    fn set_page_requests_repaint() {
        let handle = TableHandle::new("t-repaint", three_rows());
        let count = Rc::new(RefCell::new(0usize));
        let c = count.clone();
        light_fw_core::reactive::set_repaint_requester(move || *c.borrow_mut() += 1);
        handle.set_page(0);
        assert_eq!(*count.borrow(), 1, "set_page запрашивает перерисовку");
    }

    /// `set_rows` с читающим запросчиком перерисовки: заём `rows` должен
    /// освободиться до `request_repaint`, иначе читатель паникует
    /// `RefCell already borrowed`.
    #[test]
    fn set_rows_with_reading_requester() {
        let handle = TableHandle::new("t-rows-reading", three_rows());
        let handle_for_cb = handle.clone();
        let count = Rc::new(RefCell::new(0usize));
        let c = count.clone();
        light_fw_core::reactive::set_repaint_requester(move || {
            *c.borrow_mut() += 1;
            // Чтение во время запроса перерисовки — безопасно только если
            // заём released до вызова обработчика.
            assert!(handle_for_cb.row_at(0).is_some(), "row_at доступен из обработчика");
        });
        handle.set_rows(three_rows());
        assert_eq!(*count.borrow(), 1, "set_rows запрашивает перерисовку");
    }

    /// Рекурсивность: переприсваивание `on_row_click` из самого колбэка не
    /// должно паниковать — колбэк вызывается по клону `Rc`, заём `RefCell`
    /// освобождён до вызова.
    #[test]
    fn on_row_click_rebind_inside_callback() {
        let handle = TableHandle::new("t-rebind-row", three_rows());
        let handle_cb = handle.clone();
        let calls = Rc::new(RefCell::new(0usize));
        let calls_cb = calls.clone();
        handle.set_on_row_click(move |_id| {
            let calls_inner = calls_cb.clone();
            handle_cb.set_on_row_click(move |_| {
                *calls_inner.borrow_mut() += 1;
            });
        });
        handle.click_row("r0");
        assert_eq!(*calls.borrow(), 0, "до ребинда вызывается старый колбэк");
        handle.click_row("r0");
        assert_eq!(*calls.borrow(), 1, "после ребинда вызывается новый колбэк");
    }

    /// Рекурсивность: переприсваивание `on_load_more` из самого колбэка.
    #[test]
    fn on_load_more_rebind_inside_callback() {
        let handle = TableHandle::new("t-rebind-load", three_rows());
        let handle_cb = handle.clone();
        let calls = Rc::new(RefCell::new(0usize));
        let calls_cb = calls.clone();
        handle.set_on_load_more(move |count| {
            assert_eq!(count, 3);
            let calls_inner = calls_cb.clone();
            handle_cb.set_on_load_more(move |count| {
                *calls_inner.borrow_mut() = count;
            });
        });
        handle.load_more();
        assert_eq!(*calls.borrow(), 0, "до ребинда вызывается старый колбэк");
        handle.load_more();
        assert_eq!(*calls.borrow(), 3, "после ребинда вызывается новый колбэк");
    }

    /// Рекурсивность: переприсваивание `on_page` из самого колбэка.
    #[test]
    fn on_page_rebind_inside_callback() {
        let handle = TableHandle::new("t-rebind-page", three_rows());
        let handle_cb = handle.clone();
        let calls = Rc::new(RefCell::new(0usize));
        let calls_cb = calls.clone();
        // page_size 1 → 3 страницы, чтобы `set_page(1)` не клампился.
        handle.set_config(TableConfig {
            page_size: 1,
            ..TableConfig::default()
        });
        handle.set_on_page(move |page| {
            assert_eq!(page, 1);
            let calls_inner = calls_cb.clone();
            handle_cb.set_on_page(move |page| {
                *calls_inner.borrow_mut() = page;
            });
        });
        handle.set_page(1);
        assert_eq!(*calls.borrow(), 0, "до ребинда вызывается старый колбэк");
        handle.set_page(1);
        assert_eq!(*calls.borrow(), 1, "после ребинда вызывается новый колбэк");
    }

    /// Рекурсивность: переприсваивание `on_sort` из самого колбэка.
    #[test]
    fn on_sort_rebind_inside_callback() {
        let handle = TableHandle::new("t-rebind-sort", three_rows());
        let handle_cb = handle.clone();
        let calls = Rc::new(RefCell::new(0usize));
        let calls_cb = calls.clone();
        handle.set_on_sort(move |column, _direction| {
            assert_eq!(column, 0);
            let calls_inner = calls_cb.clone();
            handle_cb.set_on_sort(move |column, _direction| {
                *calls_inner.borrow_mut() = column;
            });
        });
        handle.sort(0);
        assert_eq!(*calls.borrow(), 0, "до ребинда вызывается старый колбэк");
        handle.sort(1);
        assert_eq!(*calls.borrow(), 1, "после ребинда вызывается новый колбэк");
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

    /// `row_at` возвращает общую `Rc<dyn Row>`: повторное чтение даёт тот же
    /// экземпляр (копирование не требуется).
    #[test]
    fn row_at_returns_shared_rc() {
        let handle = TableHandle::new("t-row-rc", three_rows());
        let first: Rc<dyn Row> = handle.row_at(0).expect("строка 0 существует");
        let second: Rc<dyn Row> = handle.row_at(0).expect("строка 0 существует");
        assert_eq!(first.row_id(), "r0");
        assert!(
            std::ptr::eq(&*first as *const dyn Row, &*second as *const dyn Row),
            "row_at возвращает общую ссылку на один экземпляр"
        );
    }

    /// `item_at` возвращает общую `Rc<dyn ListItem>` (см. `row_at_returns_shared_rc`).
    #[test]
    fn item_at_returns_shared_rc() {
        let handle = ListHandle::new("l-item-rc", vec![TextItem::new("i0", "a".to_string())]);
        let first: Rc<dyn ListItem> = handle.item_at(0).expect("элемент 0 существует");
        let second: Rc<dyn ListItem> = handle.item_at(0).expect("элемент 0 существует");
        assert_eq!(first.item_id(), "i0");
        assert!(
            std::ptr::eq(&*first as *const dyn ListItem, &*second as *const dyn ListItem),
            "item_at возвращает общую ссылку на один экземпляр"
        );
    }

    /// `should_load_more`: `true` только в режиме `infinite` и у дна.
    #[test]
    fn should_load_more_infinite_only_near_bottom() {
        let handle = TableHandle::new(
            "t-load-more",
            (0..100).map(|_| TextRow::new("r", vec!["x".to_string()])),
        );
        // 100 строк * 32px = 3200px; viewport 300px; max_scroll = 2900px.
        let config = TableConfig::default();
        handle.set_config(config);
        // Не в infinite — всегда false.
        assert!(!handle.should_load_more(2900.0, 100.0));
        // В infinite, вверху — false.
        handle.set_config(TableConfig {
            mode: TableMode::Infinite,
            ..config
        });
        assert!(!handle.should_load_more(0.0, 100.0));
        // В infinite, у дна (max_scroll - 50) — true.
        assert!(handle.should_load_more(2850.0, 100.0));
        assert!(handle.should_load_more(2900.0, 100.0));
    }

    /// Колбэки вызваны с правильными аргументами.
    #[test]
    fn callbacks_invoked() {
        let handle = TableHandle::new("t-callbacks", three_rows());
        let clicked = Rc::new(RefCell::new(String::new()));
        let loaded = Rc::new(RefCell::new(0usize));
        let page = Rc::new(RefCell::new(usize::MAX));
        let sorted = Rc::new(RefCell::new(Option::<(usize, SortDirection)>::None));
        let clicked_cb = clicked.clone();
        let loaded_cb = loaded.clone();
        let page_cb = page.clone();
        let sorted_cb = sorted.clone();
        handle.set_on_row_click(move |id| clicked_cb.borrow_mut().push_str(id));
        handle.set_on_load_more(move |count| *loaded_cb.borrow_mut() = count);
        handle.set_on_page(move |p| *page_cb.borrow_mut() = p);
        handle.set_on_sort(move |c, d| *sorted_cb.borrow_mut() = Some((c, d)));
        // page_size 1 → 3 страницы, чтобы `set_page(2)` не клампился.
        handle.set_config(TableConfig {
            page_size: 1,
            ..TableConfig::default()
        });
        handle.click_row("r0003");
        handle.load_more();
        handle.set_page(2);
        handle.sort(1);
        assert_eq!(*clicked.borrow(), "r0003");
        assert_eq!(*loaded.borrow(), 3);
        assert_eq!(*page.borrow(), 2);
        assert_eq!(*sorted.borrow(), Some((1, SortDirection::Ascending)));
        // Повторная сортировка той же колонки — переключение направления.
        handle.sort(1);
        assert_eq!(*sorted.borrow(), Some((1, SortDirection::Descending)));
    }

    /// Колбэки, не заданные, — no-op (не падает).
    #[test]
    fn unset_callbacks_are_noop() {
        let handle = TableHandle::new("t-noop", three_rows());
        handle.click_row("r0");
        handle.load_more();
        handle.set_page(0);
        handle.sort(0);
        assert_eq!(handle.len(), 3);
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
