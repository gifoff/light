//! Регрессионный тест BUG-01: строковый `v-model` (`<text v-model="…">`)
//! компилируется **без** фич форм (`elements-checkbox`/`elements-radio`/
//! `elements-select`).
//!
//! Макрос `#[template]` генерирует метод `dispatch_vmodel`. До фикса
//! `68b737a` генерация всегда ссылялась на варианты `NodeKind::Checkbox`/
//! `Radio`/`Select`, которые **не существуют**, когда соответствующие фичи
//! выключены (они гейтятся в `light-vdom`). Поэтому при
//! `cargo test -p light-fw --no-default-features --features elements-basic`
//! сгенерированный код не компилировался, хотя в шаблоне есть только
//! `<text>` (строковое поле).
//!
//! После фикса ветки по этим вариантам обёрнуты в `cfg!(feature = …)`, поэтому
//! этот тест компилируется и проходит при любом наборе фич, где есть только
//! `elements-basic`. Фичи форм в тестовый таргет не включаются (см. CI-джоб
//! `features/basic-elements`).

#![cfg(feature = "elements-basic")]

use light_fw::prelude::*;
use light_fw::vdom::{Event, NodeKind};

/// Компонент с одним текстовым полем (строковый `v-model`) — без `<checkbox>`,
/// `<radio>` и `<select>`.
#[template("tests/templates/vmodel_no_form_features.html")]
#[proxy]
struct FormApp {
    name: String,
}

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

    // Ввод текста: `dispatch` по ключу из дерева работает в обоих режимах
    // (статическом и runtime). В статическом режиме ветку обрабатывает
    // статический `dispatch`, в runtime — `dispatch_vmodel` по `data-v-model`.
    let key = field.key;
    let event = Event::TextChange("Hello".into());
    let handled = app.dispatch(key, event.clone()) || app.dispatch_vmodel(key, &event);
    assert!(handled, "ввод обработан (dispatch / dispatch_vmodel)");
    assert_eq!(app.name(), "Hello", "после ввода name = Hello");
}
