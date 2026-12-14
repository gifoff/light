//! E2E-контракт runtime-templates (0.22.0): каждое событие из таблицы
//! `docs/guide.md` доставляется обработчику по имени, без явного `key`.
//!
//! Компонент — макросный (`#[template]` + `#[proxy]`), шаблон
//! `tests/templates/runtime_events.html` (корень — `<div>`, как в
//! `counter_no_key.html`). Все тесты идут через полный путь
//! `dispatch` → `invoke_handler`/`dispatch_vmodel`, то есть ровно тот код,
//! который исполняет реальный `light dev`.
//!
//! `tests/template.rs` (статический путь) отключён при
//! `runtime-templates`, поэтому до этого файла события через макрос в
//! runtime-режиме не проверялись.

#![cfg(feature = "runtime-templates")]

extern crate light_fw_core as light_fw;

use light_fw::prelude::*;
use light_fw::vdom::ScrollInfo;

/// Компонент с обработчиками всех 9 событий таблицы (см. `docs/guide.md`).
/// Поля: `mouse`/`key` — строки для проверки, `clicked`/`agree`/`seen` — bool.
#[template("tests/templates/runtime_events.html")]
#[proxy]
struct RuntimeEventsApp {
    mouse: String,
    key: String,
    typed: String,
    clicked: bool,
    agree: bool,
    plan: String,
    seen: bool,
    scroll_y: f32,
}

impl RuntimeEventsApp {
    fn on_dbl(&self) {
        self.set_mouse("dbl".into());
    }

    fn on_dbl_btn(&self) {
        self.set_mouse("dbl-btn".into());
    }

    fn on_down(&self, button: MouseButton) {
        self.set_mouse(format!("down:{button:?}"));
    }

    fn on_up(&self, button: MouseButton) {
        self.set_mouse(format!("up:{button:?}"));
    }

    fn on_move(&self, x: f32, y: f32) {
        self.set_mouse(format!("move:{x},{y}"));
    }

    fn on_enter(&self) {
        self.set_mouse("enter".into());
    }

    fn on_leave(&self) {
        self.set_mouse("leave".into());
    }

    fn on_keydown(&self, info: KeyInfo) {
        self.set_key(format!("down:{}", info.key));
    }

    fn on_keyup(&self, info: KeyInfo) {
        self.set_key(format!("up:{}", info.key));
    }

    fn on_click(&self) {
        self.set_clicked(true);
    }

    fn on_cb_enter(&self) {
        self.set_mouse("cb-enter".into());
    }

    /// `@click` у checkbox «agree click» (PHASE5-03: v-model + @click).
    fn on_cb_click(&self) {
        self.set_clicked(true);
    }

    /// `@click` у radio «radio x» (PHASE5-03: v-model + @click).
    fn on_radio_click(&self) {
        self.set_clicked(true);
    }

    /// `@click` у checkbox «agree seen» (D4, PHASE5-03-FIX2): читает `agree` —
    /// фиксирует, какое значение модели видит обработчик в runtime-режиме.
    fn on_agree_seen(&self) {
        self.set_seen(self.agree());
    }

    /// `@scroll` у «scroll pane»: сохраняет `y` из `ScrollInfo`.
    fn on_scroll(&self, info: ScrollInfo) {
        self.set_scroll_y(info.y);
    }

    /// `@scroll` на узле, чей ключ — имя @keyup-обработчика (`on_keyup`):
    /// сохраняет `y` из `ScrollInfo`.
    fn on_scroll_keyup(&self, info: ScrollInfo) {
        self.set_scroll_y(info.y);
    }
}

/// `<div>` без `key` и с `@dblclick="on_dbl"` получает runtime-ключ
/// `"on_dbl"` (имя обработчика, а не позиционный `.0`).
#[test]
fn runtime_key_uses_handler_name_for_dblclick() {
    let app = RuntimeEventsApp::new();
    let tree = app.render();
    assert!(
        tree.get("on_dbl").is_some(),
        "ключ узла должен быть именем обработчика"
    );
}

/// При нескольких обработчиках ключ — первый по приоритету: у `<button>` с
/// `@click` + `@dblclick` ключ `"on_click"`, а `"on_dbl_btn"` ключом не
/// является.
#[test]
fn runtime_key_priority_click_before_dblclick() {
    let app = RuntimeEventsApp::new();
    let tree = app.render();
    assert!(tree.get("on_click").is_some(), "ключ — имя @click");
    assert!(
        tree.get("on_dbl_btn").is_none(),
        "второй обработчик не является ключом"
    );
}

/// В узлах хранятся атрибуты `data-event-*` для каждого обработчика.
#[test]
fn data_event_attrs_for_every_event() {
    let app = RuntimeEventsApp::new();
    let tree = app.render();

    // Узел «area»: dblclick + mousedown + mouseenter + mouseleave.
    let area = tree.get("on_dbl").expect("узел area");
    assert_eq!(area.attr("data-event-dblclick"), Some("on_dbl"));
    assert_eq!(area.attr("data-event-mousedown"), Some("on_down"));
    assert_eq!(area.attr("data-event-enter"), Some("on_enter"));
    assert_eq!(area.attr("data-event-leave"), Some("on_leave"));

    // Узел «buttons»: mousedown + mouseup + mousemove.
    let buttons = tree.get("on_down").expect("узел buttons");
    assert_eq!(buttons.attr("data-event-mousedown"), Some("on_down"));
    assert_eq!(buttons.attr("data-event-mouseup"), Some("on_up"));
    assert_eq!(buttons.attr("data-event-move"), Some("on_move"));

    // Узел `<text>`: keydown + keyup.
    let text = tree.get("on_keydown").expect("текстовое поле");
    assert_eq!(text.attr("data-event-keydown"), Some("on_keydown"));
    assert_eq!(text.attr("data-event-keyup"), Some("on_keyup"));
}

/// `Dblclick` доставляется обработчику по имени (как `@click`).
#[test]
fn dblclick_by_handler_name() {
    let app = RuntimeEventsApp::new();
    assert!(app.dispatch("on_dbl", Event::Dblclick));
    assert_eq!(app.mouse(), "dbl");
}

/// `Mousedown` доставляет кнопку мыши.
#[test]
fn mousedown_delivers_button() {
    let app = RuntimeEventsApp::new();
    assert!(app.dispatch("on_down", Event::Mousedown(MouseButton::Left)));
    assert_eq!(app.mouse(), "down:Left");
}

/// `Mouseup` доставляет кнопку мыши (узел `on_down` несёт и `@mouseup`).
#[test]
fn mouseup_delivers_button() {
    let app = RuntimeEventsApp::new();
    assert!(app.dispatch("on_down", Event::Mouseup(MouseButton::Right)));
    assert_eq!(app.mouse(), "up:Right");
}

/// `Mousemove` доставляет координаты.
#[test]
fn mousemove_delivers_coords() {
    let app = RuntimeEventsApp::new();
    assert!(app.dispatch("on_down", Event::Mousemove { x: 3.0, y: 4.0 }));
    assert_eq!(app.mouse(), "move:3,4");
}

/// Регрессия 0.21.0: mouseenter/mouseleave на узле, чей ключ — имя другого
/// обработчика (`on_dbl`), доставляются своим обработчикам.
#[test]
fn mouseenter_mouseleave_still_work() {
    let app = RuntimeEventsApp::new();
    assert!(app.dispatch("on_dbl", Event::Mouseenter));
    assert_eq!(app.mouse(), "enter");
    assert!(app.dispatch("on_dbl", Event::Mouseleave));
    assert_eq!(app.mouse(), "leave");
}

/// `Keydown`/`Keyup` доставляют `KeyInfo`.
#[test]
fn keydown_keyup_deliver_info() {
    let app = RuntimeEventsApp::new();
    assert!(app.dispatch(
        "on_keydown",
        Event::Keydown(KeyInfo::new("Enter", false, false, false))
    ));
    assert_eq!(app.key(), "down:Enter");
    assert!(app.dispatch(
        "on_keydown",
        Event::Keyup(KeyInfo::new("Escape", true, false, false))
    ));
    assert_eq!(app.key(), "up:Escape");
}

/// Guard: `Mouseenter` не вызывает `@click`-обработчик (иначе `move` по узлу
/// с `@click` тайно кликнул бы).
#[test]
fn click_not_fired_by_mouseenter() {
    let app = RuntimeEventsApp::new();
    assert!(
        !app.invoke_handler("on_click", Event::Mouseenter),
        "mouseenter не должен запускать @click"
    );
    assert!(!app.clicked(), "состояние не изменилось");
}

/// Второй обработчик на том же узле: узел `on_dbl` несёт
/// `data-event-mousedown="on_down"`, ветка ищет узел по ключу и сверяет свой
/// атрибут — `on_down` вызывается.
#[test]
fn second_handler_on_same_node() {
    let app = RuntimeEventsApp::new();
    assert!(app.dispatch("on_dbl", Event::Mousedown(MouseButton::Left)));
    assert_eq!(app.mouse(), "down:Left");
}

/// Событие без обработчика — `false`, состояние не изменилось.
#[test]
fn unknown_event_for_handler_returns_false() {
    let app = RuntimeEventsApp::new();
    assert!(
        !app.dispatch("on_dbl", Event::TextChange("x".into())),
        "TextChange на div без @mousemove не обрабатывается"
    );
    assert_eq!(app.mouse(), "", "состояние не изменилось");
}

/// Form-элемент (`<checkbox>`) получает runtime-обработчики (§3.5).
#[test]
fn form_element_gets_runtime_handlers() {
    let app = RuntimeEventsApp::new();
    assert!(app.dispatch("on_cb_enter", Event::Mouseenter));
    assert_eq!(app.mouse(), "cb-enter");

    let tree = app.render();
    let cb = tree.get("on_cb_enter").expect("узел checkbox");
    assert_eq!(cb.attr("data-event-enter"), Some("on_cb_enter"));
}

/// Клик по checkbox всё ещё переключает `v-model` (регистрация
/// runtime-обработчиков не сломала `dispatch_vmodel`).
#[test]
fn checkbox_click_still_toggles_vmodel() {
    let app = RuntimeEventsApp::new();
    assert!(app.dispatch("on_cb_enter", Event::Click));
    assert!(app.agree(), "клик переключил checkbox");
}

/// PHASE5-03: `v-model` + `@click` на checkbox в runtime-режиме — клик
/// переключает `v-model` **и** вызывает обработчик (обработчик не «съедает»
/// writeback).
#[test]
fn checkbox_click_with_handler_updates_both() {
    let app = RuntimeEventsApp::new();
    assert!(app.dispatch("on_cb_click", Event::Click));
    assert!(app.agree(), "v-model переключил флаг");
    assert!(app.clicked(), "@click вызван");
}

/// PHASE5-03: `v-model` + `@click` на radio в runtime-режиме — клик записывает
/// `value` в `v-model` **и** вызывает обработчик.
#[test]
fn radio_click_with_handler_updates_both() {
    let app = RuntimeEventsApp::new();
    assert!(app.dispatch("on_radio_click", Event::Click));
    assert_eq!(app.plan(), "x", "v-model записал value");
    assert!(app.clicked(), "@click вызван");
}

/// D4 (PHASE5-03-FIX2): в runtime `@click` видит **новое** значение `v-model`
/// (writeback выполняется до обработчика, как в static/DOM) — `seen` получает
/// значение из `agree` уже после переключения.
#[test]
fn checkbox_click_with_handler_sees_new_model_value() {
    let app = RuntimeEventsApp::new();
    assert!(app.dispatch("on_agree_seen", Event::Click));
    assert!(app.agree(), "v-model переключил флаг");
    assert!(app.seen(), "@click видит новое значение v-model");
}

/// ТЗ 0.23.0: `Scroll` доставляется обработчику по имени (как `@click`): узел
/// с `@scroll="on_scroll"` имеет runtime-ключ `"on_scroll"`, и обработчик
/// получает `ScrollInfo`.
#[test]
fn scroll_delivered_by_handler_name() {
    let app = RuntimeEventsApp::new();
    assert!(app.dispatch(
        "on_scroll",
        Event::Scroll(ScrollInfo {
            x: 10.0,
            y: 40.0,
            max_x: 50.0,
            max_y: 100.0,
        })
    ));
    assert_eq!(
        app.scroll_y(),
        40.0,
        "@scroll вызван с payload `ScrollInfo`"
    );
}

/// ТЗ 0.23.0: узел с `@scroll` получает runtime-ключ — имя обработчика
/// (`@scroll` в списке ключевых событий после `@keyup`), атрибут
/// `data-event-scroll` сохранён.
#[test]
fn scroll_node_key_is_handler_name() {
    let app = RuntimeEventsApp::new();
    let tree = app.render();
    let node = tree.get("on_scroll").expect("узел со scroll-обработчиком");
    assert_eq!(
        node.attr("data-event-scroll"),
        Some("on_scroll"),
        "атрибут data-event-scroll обязан сохраниться"
    );
}

/// ТЗ 0.23.0: один узел несёт `@keyup` и `@scroll` — ключ узла = имя
/// @keyup-обработчика (приоритет выше `@scroll`), но оба обработчика
/// доставляются независимо по своим `data-event-*` атрибутам.
#[test]
fn keyup_and_scroll_share_node_priority() {
    let app = RuntimeEventsApp::new();
    let tree = app.render();
    // Ключ узла — имя @keyup-обработчика (выше @scroll в приоритете).
    assert!(
        tree.get("on_keyup").is_some(),
        "ключ — имя @keyup-обработчика"
    );
    assert!(
        tree.get("on_scroll_keyup").is_none(),
        "@scroll не выигрывает у @keyup в приоритете ключа"
    );

    // Keyup доставляется `on_keyup` (через `data-event-keyup`).
    assert!(app.dispatch(
        "on_keyup",
        Event::Keyup(KeyInfo::new("Enter", false, false, false))
    ));
    assert_eq!(app.key(), "up:Enter");

    // Scroll доставляется `on_scroll_keyup` на том же узле (через
    // `data-event-scroll`), хотя ключ узла — имя @keyup-обработчика.
    assert!(app.dispatch(
        "on_keyup",
        Event::Scroll(ScrollInfo {
            x: 5.0,
            y: 25.0,
            max_x: 10.0,
            max_y: 50.0,
        })
    ));
    assert_eq!(
        app.scroll_y(),
        25.0,
        "@scroll вызван на узле с ключом @keyup"
    );
}

/// ТЗ 0.23.0: `Scroll` не вызывает `@click`-обработчик — у `<button>` есть
/// только `@click`, поэтому scroll не обработан, а `clicked` не меняется.
#[test]
fn scroll_does_not_invoke_click_handler() {
    let app = RuntimeEventsApp::new();
    assert!(
        !app.dispatch(
            "on_click",
            Event::Scroll(ScrollInfo {
                x: 10.0,
                y: 40.0,
                max_x: 50.0,
                max_y: 100.0,
            })
        ),
        "scroll на узле без @scroll не обработан"
    );
    assert!(!app.clicked(), "@click не вызван при доставке Scroll");
}
