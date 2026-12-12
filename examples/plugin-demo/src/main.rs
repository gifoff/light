#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use light_fw::prelude::*;
// Привязываем собственную lib-цель: фабрика `<datepicker>` регистрируется в
// `REGISTERED_COMPONENTS` через linkme, поэтому бинарник обязан линковать
// библиотеку. Иначе статический путь не найдёт плагин и отрендерит пустой
// `Custom("datepicker")`.
use example_plugin_demo as _;

#[template("templates/app.html")]
#[proxy]
struct App {
    #[default(0)]
    count: i64,
}

fn main() -> light_fw::Result<()> {
    light_fw::run(App::new())
}
