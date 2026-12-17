//! Таблицы и списки (0.23.0): E2E-стенд для `<table>` (virtual/pages/
//! infinite) и `<list>` (infinite) — виртуализация, фильтрация, пагинация,
//! бесконечная подгрузка.
//!
//! Запуск: `light dev --agent --detach` из каталога примера.
use light_fw::prelude::*;
use light_fw::vdom::ScrollInfo;
use light_fw_ui as _;

#[template("templates/table.html")]
#[proxy]
pub struct ExampleDataTable {
    /// Запрос фильтра (связан с `<text v-model="query">`).
    query: String,
    /// id последней кликнутой строки.
    selected: String,
    /// Текущая страница таблицы `users2` (0-индексированная).
    page: i64,
    /// Количество строк после фильтрации.
    filtered: i64,
    /// Сколько элементов всего загружено в список `feed`.
    list_loaded: i64,
    /// Сколько кликов по строкам таблицы `users`.
    clicks: i64,
    /// Сколько событий `@scroll` получено от виртуальной таблицы.
    scroll_events: i64,
}

impl ExampleDataTable {
    /// Обработчик `@scroll` обёртки над виртуальной таблицей.
    fn on_scroll(&self, _info: ScrollInfo) {
        self.set_scroll_events(self.scroll_events() + 1);
    }
}
