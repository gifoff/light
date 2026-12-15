#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use example_data_table::ExampleDataTable;
use light_fw::watch;
use light_fw_ui as _;
use light_fw_ui::widgets::data::{ListHandle, Row, TableHandle, TextItem, TextRow}; // linkme-регистрация <table>/<list>

/// Строки таблицы: `i` — 1-based, `1..=10000`.
/// Клетки: `[id, name, city, amount]`.
fn generate_rows() -> Vec<TextRow> {
    (1..=10_000)
        .map(|i| {
            let id = format!("r{:04}", i);
            let name = format!("User {:04}", i);
            let city = format!("city-{:02}", (i % 20) + 1);
            let amount = (i * 37) % 1000;
            // Клетки: [id, name, city, amount] (4 колонки — как в шапке).
            TextRow::new(id.clone(), vec![id, name, city, format!("{}", amount)])
        })
        .collect()
}

/// Начальные элементы списка (по `n` шт.).
fn generate_items(n: usize) -> Vec<TextItem> {
    (0..n)
        .map(|i| TextItem::new(format!("i{i:04}"), format!("item {i}")))
        .collect()
}

fn main() -> light_fw::Result<()> {
    let app = ExampleDataTable::new();

    // Все строки (для фильтрации; handle хранит свои копии).
    let full_rows = generate_rows();

    // Виртуальная таблица (users) — 10000 строк.
    let users = TableHandle::new("users", full_rows.clone());
    // Таблица по страницам (users2) — те же данные, page_size 20.
    let users2 = TableHandle::new("users2", full_rows.clone());
    // Бесконечный список (feed) — начальные 50 элементов.
    let feed = ListHandle::new("feed", generate_items(50));

    // Клик по строке: `selected` + `clicks`.
    let selected_prop = app.selected_property().clone();
    let clicks_prop = app.clicks_property().clone();
    let users_for_click = users.clone();
    users_for_click.set_on_row_click(move |id| {
        selected_prop.set(id.to_string());
        clicks_prop.update(|c| *c += 1);
    });

    // Смена страницы: `page` (0-индексированная).
    let page_prop = app.page_property().clone();
    let users2_for_page = users2.clone();
    users2_for_page.set_on_page(move |page| {
        page_prop.set(page as i64);
    });

    // Бесконечная подгрузка списка: добавляем 50 элементов, обновляем
    // `list_loaded`.
    let list_loaded_prop = app.list_loaded_property().clone();
    let feed_for_load = feed.clone();
    feed.set_on_load_more(move |count| {
        let new_items: Vec<TextItem> = (count..count + 50)
            .map(|i| TextItem::new(format!("i{i:04}"), format!("item {i}")))
            .collect();
        feed_for_load.append_items(new_items);
        list_loaded_prop.set(feed_for_load.len() as i64);
    });

    // Фильтрация: watch(query) → set_rows + filtered.
    // Чтение через `.get()` фиксирует зависимость на свойстве `query`.
    let query_prop = app.query_property().clone();
    let filtered_prop = app.filtered_property().clone();
    let users_for_filter = users.clone();
    let full = full_rows;
    let _watcher = watch(move || {
        let q = query_prop.clone().get();
        let filtered: Vec<TextRow> = full
            .iter()
            .filter(|row| row.cells().iter().any(|c| c.contains(q.as_str())))
            .cloned()
            .collect();
        let n = filtered.len();
        users_for_filter.set_rows(filtered);
        filtered_prop.set(n as i64);
    });

    // Начальный `list_loaded` — количество загруженных элементов.
    app.set_list_loaded(50);

    light_fw::run_with_config("light.config.json", app)
}
