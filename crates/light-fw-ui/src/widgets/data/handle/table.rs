//! Handle виджета `<table>`: владеет строками, смещением прокрутки, страницей
//! (режим `pages`) и колбэками `on_row_click` / `on_load_more` / `on_page` /
//! `on_sort`.
//!
//! Виджет получает handle по `source` через thread-local реестр
//! ([`super::super::registry::table`]).
//!
//! Сильная ссылка `Rc` должна удерживаться приложением: реестр хранит
//! только `Weak`, и после освобождения приложения handle удаляется.

use std::cell::RefCell;
use std::rc::Rc;

use super::super::math::VirtualWindow;
use super::super::model::Row;
use super::super::registry;
use super::OnLoadMore;
use light_fw_core::reactive::request_repaint;

/// Стирает тип значения в `Rc<dyn Row>` (coercion не работает с обобщённым
/// итератором, поэтому через функцию с явным типом возврата).
fn rc_row<T: Row>(row: T) -> Rc<dyn Row> {
    Rc::new(row)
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
type OnPage = RefCell<Option<Rc<dyn Fn(usize)>>>;
type OnSort = RefCell<Option<Rc<dyn Fn(usize, SortDirection)>>>;

/// Handle виджета `<table>`: владеет строками, смещением прокрутки, страницей
/// (режим `pages`) и колбэками `on_row_click` / `on_load_more` / `on_page` /
/// `on_sort`.
///
/// Виджет получает handle по `source` через thread-local реестр
/// ([`super::super::registry::table`]).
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
        // page_size >= 1 гарантируется `set_config`; `.max(1)` — защита на
        // случай, если конфиг получен напрямую.
        let last = total.div_ceil(config.page_size.max(1)).saturating_sub(1);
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
        // page_size >= 1 гарантируется `set_config`; `.max(1)` — защита на
        // случай, если конфиг получен напрямую.
        let total_pages = total.div_ceil(config.page_size.max(1));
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
    ///
    /// `page_size` клампится в `max(1)`: с нулевой страницей деление в
    /// пагинации (`div_ceil`) упало бы в панику.
    pub fn set_config(&self, config: TableConfig) {
        let mut config = config;
        config.page_size = config.page_size.max(1);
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
        // page_size >= 1 гарантируется `set_config`; `.max(1)` — защита на
        // случай, если конфиг получен напрямую.
        let total_pages = total.div_ceil(config.page_size.max(1));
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

#[cfg(test)]
mod tests;
