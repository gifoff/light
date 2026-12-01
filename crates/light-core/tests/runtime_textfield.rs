//! Сквозной тест v-model текстового поля в режиме runtime-templates.
//!
//! Проверяет, что макрос `#[template]` с фичей `runtime-templates`
//! генерирует рабочий `dispatch_vmodel`: ввод текста в `<text>` в
//! runtime-дереве (позиционные ключи) записывает новое значение в
//! reactive-поле через `data-v-model` атрибут, а статические ключи
//! по-прежнему работают.

#![cfg(all(feature = "elements-basic", feature = "runtime-templates"))]

extern crate light_fw_core as light_fw;

use light_fw::prelude::*;
use light_fw::vdom::{Event, NodeKind};

/// Компонент с одним текстовым полем.
#[template("tests/templates/runtime_textfield.html")]
#[proxy]
struct FormApp {
    name: String,
}

// Компонент использует макросную реализацию; дополнительные методы не нужны.

#[test]
fn text_field_rendered_and_textchange_writes_back() {
    let app = FormApp::new();
    assert_eq!(app.name(), "", "начальное значение — пустая строка");

    // Рендер возвращает дерево с текстовым полем.
    let tree = app.render();
    let field = tree.find_by_tag("text").expect("текстовое поле в дереве");
    let NodeKind::TextField { value, .. } = &field.kind else {
        panic!("ожидался NodeKind::TextField");
    };
    assert_eq!(value, "", "начальное значение поля — пустая строка");

    // data-v-model атрибут присутствует.
    assert_eq!(
        field.attr("data-v-model"),
        Some("name"),
        "data-v-model хранит имя поля"
    );

    // Ввод текста (через позиционный ключ из runtime-дерева).
    let key = field.key;
    let handled = app.dispatch(key, Event::TextChange("Hello".into()));
    assert!(handled, "ввод обработан dispatch_vmodel");
    assert_eq!(app.name(), "Hello", "после ввода name = Hello");
}

/// ТЗ FIX12: devtools TEXT fallback — прямой вызов `dispatch_vmodel`
/// с позиционным ключом работает, даже если статические ветки `dispatch`
/// не совпали (имитирует поведение `handle_devtools_command`).
#[test]
fn dispatch_vmodel_fallback_with_positional_key() {
    let app = FormApp::new();
    assert_eq!(app.name(), "");

    // Получаем позиционный ключ из дерева (авто-ключ `.0.1`).
    let tree = app.render();
    let field = tree.find_by_tag("text").expect("текстовое поле");
    let key = field.key;
    assert!(
        key.starts_with('.'),
        "ожидался позиционный (auto) ключ, получен: {key}"
    );

    // Имитируем fallback: `dispatch` + `dispatch_vmodel`.
    // Если статическая ветка уже обработала событие — тоже ок.
    let event = Event::TextChange("Fallback".into());
    let handled = app.dispatch(key, event.clone()) || app.dispatch_vmodel(key, &event);
    assert!(
        handled,
        "fallback dispatch_vmodel обработал ввод по auto-ключу {key}"
    );
    assert_eq!(app.name(), "Fallback", "состояние обновилось");
}

/// Статический путь writeback не должен сломаться: статические ветки
/// `dispatch` работают по статическому ключу (`div` = "0", текст — второй
/// ребёнок → "0.1") независимо от режима runtime-templates.
#[test]
fn static_key_still_dispatches_textchange() {
    let app = FormApp::new();
    assert_eq!(app.name(), "");

    let handled = app.dispatch("0.1", Event::TextChange("World".into()));
    assert!(handled, "статический ключ обрабатывает TextChange");
    assert_eq!(app.name(), "World", "статический путь записал значение");
}
