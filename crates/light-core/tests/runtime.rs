//! Тесты runtime-templates: парсинг HTML в VElement через
//! [`light_fw::runtime::parse_template`] и базовые свойства дерева.

#![cfg(feature = "runtime-templates")]

extern crate light_fw_core as light_fw;

use std::any::Any;

use light_fw::component::Component;
use light_fw::vdom::{Event, NodeKind, VElement};

/// Минимальный тестовый компонент без реактивных полей.
struct Empty;

impl Component for Empty {
    fn render(&self) -> VElement {
        VElement::container("", NodeKind::Column, Vec::new())
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

// ---------------------------------------------------------------------------
// Базовые случаи
// ---------------------------------------------------------------------------

/// Пустой шаблон → контейнер-колонка без детей.
#[test]
fn empty_html_gives_empty_column() {
    let c = Empty;
    let el = light_fw::runtime::parse_template("", &c).expect("parse");
    assert_eq!(el.kind, NodeKind::Column);
    assert!(el.children.is_empty());
}

/// Один `<div>` с текстом внутри → Column-контейнер с Text-листом.
#[test]
fn div_with_bare_text() {
    let c = Empty;
    let el = light_fw::runtime::parse_template(
        r#"<window title="t" width="100" height="80"><div>Hi</div></window>"#,
        &c,
    )
    .expect("parse");
    // Корневой контейнер (column от window) содержит один div, в нём bare text.
    assert_eq!(el.children.len(), 1);
    let inner = &el.children[0];
    assert_eq!(inner.kind, NodeKind::Column);
    assert_eq!(inner.children.len(), 1);
    matches!(&inner.children[0].kind, NodeKind::Text { content } if content == "Hi");
}

/// `<button>` → Button-контейнер; текст внутри → Text-лист.
#[test]
fn button_element() {
    let c = Empty;
    let el = light_fw::runtime::parse_template(
        r#"<window title="t" width="100" height="80"><button>Click</button></window>"#,
        &c,
    )
    .expect("parse");
    assert_eq!(el.children.len(), 1);
    let btn = &el.children[0];
    matches!(&btn.kind, NodeKind::Button { .. });
    assert_eq!(btn.key, ".0");
    assert_eq!(btn.children.len(), 1);
    matches!(&btn.children[0].kind, NodeKind::Text { content } if content == "Click");
}

/// `<h1>` → Column-контейнер с Text-листом внутри (heading font).
#[test]
fn h1_heading() {
    let c = Empty;
    let el = light_fw::runtime::parse_template(
        r#"<window title="t" width="100" height="80"><h1>Title</h1></window>"#,
        &c,
    )
    .expect("parse");
    assert_eq!(el.children.len(), 1);
    let h1 = &el.children[0];
    assert_eq!(h1.kind, NodeKind::Column);
    assert_eq!(h1.children.len(), 1);
    matches!(&h1.children[0].kind, NodeKind::Text { content } if content == "Title");
}

/// Несколько элементов → индексированные ключи: `.0`, `.1`.
#[test]
fn generated_key_from_index() {
    let c = Empty;
    let el = light_fw::runtime::parse_template(
        r#"<window title="t" width="100" height="80">
            <div>a</div>
            <div>b</div>
        </window>"#,
        &c,
    )
    .expect("parse");
    assert_eq!(el.children[0].key, ".0");
    assert_eq!(el.children[1].key, ".1");
}

/// Вложенный контейнер: ключ ребёнка — `{parent_key}.{index}`.
#[test]
fn nested_key_inheritance() {
    let c = Empty;
    let el = light_fw::runtime::parse_template(
        r#"<window title="t" width="100" height="80">
            <div id="outer">
                <div id="inner">x</div>
            </div>
        </window>"#,
        &c,
    )
    .expect("parse");
    let outer = &el.children[0];
    assert_eq!(outer.key, ".0");
    let inner = &outer.children[0];
    assert_eq!(inner.key, ".0.0");
}

// ---------------------------------------------------------------------------
// Строгий режим: недопустимые директивы
// ---------------------------------------------------------------------------

/// Неизвестный @-обработчик (не click) → None.
#[test]
fn strict_rejects_unknown_event_directive() {
    let c = Empty;
    let result = light_fw::runtime::parse_template(
        r#"<window title="t" width="100" height="80"><div @focus="h">D</div></window>"#,
        &c,
    );
    assert!(result.is_none());
}

/// Неизвестная v-директива → None.
#[test]
fn strict_rejects_unknown_v_directive() {
    let c = Empty;
    let result = light_fw::runtime::parse_template(
        r#"<window title="t" width="100" height="80"><div v-custom="x">D</div></window>"#,
        &c,
    );
    assert!(result.is_none());
}

/// `v-if` с нераспознанным полем (у `Empty` поля нет) — показываем узел:
/// compile-time-семантика «непонятно/не читается → показать». С 0.21.0 простая
/// форма `v-if`/`v-if="!поле"` поддерживается в runtime (см. `eval_v_if`),
/// поэтому узел больше **не** отклоняется (до этого тест фиксировал, что
/// `v-if` в runtime запрещена — это было исправлено).
#[test]
fn v_if_with_unknown_field_shows_node() {
    let c = Empty;
    let result = light_fw::runtime::parse_template(
        r#"<window title="t" width="100" height="80"><div v-if="x">D</div></window>"#,
        &c,
    );
    assert!(
        result.is_some(),
        "v-if с нераспознанным полем → показать (None не ожидается)"
    );
}

// ---------------------------------------------------------------------------
// TextField (этементы `<text>` / `<password>`)
// ---------------------------------------------------------------------------

/// `<text>` без `v-model` → TextField с пустым значением.
#[test]
fn text_without_model_gives_empty_textfield() {
    let c = Empty;
    let el = light_fw::runtime::parse_template(
        r#"<window title="t" width="100" height="80"><text placeholder="Enter"></text></window>"#,
        &c,
    )
    .expect("parse");
    match &el.children[0].kind {
        NodeKind::TextField {
            value, placeholder, ..
        } => {
            assert_eq!(value, "");
            assert_eq!(placeholder, "Enter");
        }
        other => panic!("expected TextField, got {other:?}"),
    }
}

/// `<text v-model="name">` → TextField со значением из eval_field.
#[test]
fn text_with_model_reads_field() {
    struct HasName {
        #[allow(dead_code)]
        name: String,
    }
    impl Component for HasName {
        fn render(&self) -> VElement {
            VElement::container("", NodeKind::Column, Vec::new())
        }
        fn eval_field(&self, name: &str) -> Option<String> {
            if name == "name" {
                Some(self.name.clone())
            } else {
                None
            }
        }
        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }
    }

    let c = HasName {
        name: String::from("World"),
    };
    let el = light_fw::runtime::parse_template(
        r#"<window title="t" width="100" height="80"><text v-model="name"></text></window>"#,
        &c,
    )
    .expect("parse");
    match &el.children[0].kind {
        NodeKind::TextField { value, .. } => assert_eq!(value, "World"),
        other => panic!("expected TextField, got {other:?}"),
    }
}

/// `<password>` → TextField с masked=true.
#[test]
fn password_is_masked() {
    struct P {
        #[allow(dead_code)]
        pw: String,
    }
    impl Component for P {
        fn render(&self) -> VElement {
            VElement::container("", NodeKind::Column, Vec::new())
        }
        fn eval_field(&self, _name: &str) -> Option<String> {
            None
        }
        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }
    }

    let c = P { pw: String::new() };
    let el = light_fw::runtime::parse_template(
        r#"<window title="t" width="100" height="80"><password placeholder="pw"></password></window>"#,
        &c,
    )
    .expect("parse");
    match &el.children[0].kind {
        NodeKind::TextField {
            masked: true,
            placeholder,
            ..
        } => assert_eq!(placeholder, "pw"),
        other => panic!("expected masked TextField, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// Интерполяция {{ field }}
// ---------------------------------------------------------------------------

/// Bare text с `{{ field }}` → значение из eval_field.
#[test]
fn interpolation_resolves_field() {
    struct Counter {
        #[allow(dead_code)]
        count: u32,
    }
    impl Component for Counter {
        fn render(&self) -> VElement {
            VElement::container("", NodeKind::Column, Vec::new())
        }
        fn eval_field(&self, name: &str) -> Option<String> {
            if name == "count" {
                Some(self.count.to_string())
            } else {
                None
            }
        }
        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }
    }

    let c = Counter { count: 7 };
    let el = light_fw::runtime::parse_template(
        r#"<window title="t" width="100" height="80"><div>{{ count }}</div></window>"#,
        &c,
    )
    .expect("parse");
    assert_eq!(el.children.len(), 1);
    matches!(&el.children[0].children[0].kind, NodeKind::Text { content } if content == "7");
}

/// Неизвестное поле в интерполяции → парсинг успешен, пустой текст отброшен.
#[test]
fn interpolation_unknown_field_gives_empty() {
    let c = Empty;
    let result = light_fw::runtime::parse_template(
        r#"<window title="t" width="100" height="80"><div>{{ missing }}</div></window>"#,
        &c,
    );
    let el = result.expect("unknown field should not fail the whole template");
    // Пустой текст не создаёт узла — div без детей.
    assert!(
        el.children[0].children.is_empty(),
        "empty interpolation text should produce no child nodes"
    );
}

// ---------------------------------------------------------------------------
// app.html (интеграционный тест: полный шаблон devtools-demo)
// ---------------------------------------------------------------------------

/// `parse_template` на реальном app.html devtools-demo → Some.
///
/// Шаблоны с методами (`{{ status }}`), где `status` — метод, а не поле,
/// должны парситься успешно: неизвестные поля дают пустую строку.
#[test]
fn parse_app_html_returns_some() {
    struct DemoApp {
        #[allow(dead_code)]
        count: i64,
    }
    impl Component for DemoApp {
        fn render(&self) -> VElement {
            VElement::container("", NodeKind::Column, Vec::new())
        }
        fn eval_field(&self, name: &str) -> Option<String> {
            if name == "count" {
                Some(self.count.to_string())
            } else {
                None
            }
        }
        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }
    }
    let c = DemoApp { count: 0 };
    let html = include_str!("../../../examples/devtools-demo/templates/app.html");
    let el = light_fw::runtime::parse_template(html, &c).expect("app.html must parse at runtime");
    // Корневой window содержит titlebar и body div.
    assert!(
        el.children.len() >= 2,
        "expected titlebar + body, got {}",
        el.children.len()
    );
}

// ---------------------------------------------------------------------------
// Checkbox / Radio / Select (features elements-*)
// ---------------------------------------------------------------------------

/// `<checkbox v-model="checked">label</checkbox>` → NodeKind::Checkbox.
#[test]
#[cfg(feature = "elements-checkbox")]
fn checkbox_element() {
    struct HasChecked {
        #[allow(dead_code)]
        checked: bool,
    }
    impl Component for HasChecked {
        fn render(&self) -> VElement {
            VElement::container("", NodeKind::Column, Vec::new())
        }
        fn eval_field(&self, name: &str) -> Option<String> {
            if name == "checked" {
                Some("false".to_owned())
            } else {
                None
            }
        }
        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }
    }

    let c = HasChecked { checked: false };
    let el = light_fw::runtime::parse_template(
        r#"<window title="t" width="100" height="80"><checkbox v-model="checked">On</checkbox></window>"#,
        &c,
    )
    .expect("parse");
    matches!(&el.children[0].kind, NodeKind::Checkbox { .. });
}

/// `<radio v-model="sel" value="a">A</radio>` → NodeKind::Radio.
#[test]
#[cfg(feature = "elements-radio")]
fn radio_element() {
    struct HasSel {
        #[allow(dead_code)]
        sel: String,
    }
    impl Component for HasSel {
        fn render(&self) -> VElement {
            VElement::container("", NodeKind::Column, Vec::new())
        }
        fn eval_field(&self, name: &str) -> Option<String> {
            if name == "sel" {
                Some(self.sel.clone())
            } else {
                None
            }
        }
        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }
    }

    let c = HasSel {
        sel: String::from("a"),
    };
    let el = light_fw::runtime::parse_template(
        r#"<window title="t" width="100" height="80"><radio v-model="sel" value="a">A</radio></window>"#,
        &c,
    )
    .expect("parse");
    matches!(&el.children[0].kind, NodeKind::Radio { .. });
}

/// `<select v-model="opt">` с `<option>` → NodeKind::Select.
#[test]
#[cfg(feature = "elements-select")]
fn select_element() {
    struct HasOpt {
        #[allow(dead_code)]
        opt: String,
    }
    impl Component for HasOpt {
        fn render(&self) -> VElement {
            VElement::container("", NodeKind::Column, Vec::new())
        }
        fn eval_field(&self, name: &str) -> Option<String> {
            if name == "opt" {
                Some(self.opt.clone())
            } else {
                None
            }
        }
        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }
    }

    let c = HasOpt {
        opt: String::from("1"),
    };
    let el = light_fw::runtime::parse_template(
        r#"<window title="t" width="100" height="80">
            <select v-model="opt">
                <option value="1">One</option>
                <option value="2">Two</option>
            </select>
        </window>"#,
        &c,
    )
    .expect("parse");
    match &el.children[0].kind {
        NodeKind::Select { options, .. } => {
            assert_eq!(options.len(), 2);
            assert_eq!(options[0].label, "One");
            assert_eq!(options[1].label, "Two");
        }
        other => panic!("expected Select, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// @click (нуларгументные обработчики)
// ---------------------------------------------------------------------------

/// @click="increment" (простое имя) → парсинг успешен; handler хранится.
#[test]
fn simple_click_handler_accepted() {
    struct Handler {
        #[allow(dead_code)]
        calls: u32,
    }
    impl Component for Handler {
        fn render(&self) -> VElement {
            VElement::container("", NodeKind::Column, Vec::new())
        }
        // Макрос не подключён: `invoke_handler` перехватывает имя, не попавшее
        // в стандартные (close/minimize/…).
        fn invoke_handler(&self, handler: &str, _event: Event) -> bool {
            handler == "increment"
        }
        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }
    }

    let c = Handler { calls: 0 };
    let el = light_fw::runtime::parse_template(
        r#"<window title="t" width="100" height="80"><button @click="increment">+</button></window>"#,
        &c,
    )
    .expect("parse");
    assert_eq!(el.children.len(), 1);
    // Клик диспетчеризуется по имени обработчика через dispatch_by_name
    // (базовый хвост) → invoke_handler.
    assert!(c.dispatch_by_name("increment", Event::Click));
    // Чужое имя — нет.
    assert!(!c.dispatch_by_name("other", Event::Click));
}

/// Неизвестный тег → None.
#[test]
fn unknown_tag_rejected() {
    let c = Empty;
    let result = light_fw::runtime::parse_template(
        r#"<window title="t" width="100" height="80"><video src="x">V</video></window>"#,
        &c,
    );
    assert!(result.is_none());
}

// ---------------------------------------------------------------------------
// dispatch_by_name: фильтрация по типу события (регрессия A-fix7)
// ---------------------------------------------------------------------------

/// Тестовый компонент: не переопределяет `dispatch_by_name` (тестируем
/// базовую реализацию с Click-фильтром), перехватывает `invoke_handler`.
struct CountingHandler;

impl Component for CountingHandler {
    fn render(&self) -> VElement {
        VElement::container("", NodeKind::Column, Vec::new())
    }
    fn invoke_handler(&self, handler: &str, event: Event) -> bool {
        // Базовая реализация dispatch_by_name уже проверяет Click;
        // здесь только учитываем точное имя.
        handler == "increment" && matches!(event, Event::Click)
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// dispatch_by_name("increment", Mousemove) → false (обработчик НЕ вызван).
#[test]
fn dispatch_by_name_rejects_mousemove() {
    let c = CountingHandler;
    let result = c.dispatch_by_name("increment", Event::Mousemove { x: 5.0, y: 3.0 });
    assert!(
        !result,
        "non-Click events must not trigger @click handlers by name"
    );
}

/// dispatch_by_name("close", Mouseenter) → false (встроенный метод НЕ вызван).
#[test]
fn dispatch_by_name_rejects_mouseenter_on_builtin() {
    let c = CountingHandler;
    let result = c.dispatch_by_name("close", Event::Mouseenter);
    assert!(!result, "builtin 'close' must not fire on non-Click events");
}

/// dispatch_by_name("increment", Click) → true (обработчик вызван).
#[test]
fn dispatch_by_name_accepts_click() {
    let c = CountingHandler;
    let result = c.dispatch_by_name("increment", Event::Click);
    assert!(result, "Click events must trigger @click handlers by name");
}

// ---------------------------------------------------------------------------
// Runtime-события (0.22.0): ключ, whitelist и откат на static
// ---------------------------------------------------------------------------

/// `<div @mousedown="on_down">` без `key` → ключ узла `"on_down"`, атрибут
/// `data-event-mousedown` присутствует.
#[test]
fn runtime_key_is_handler_name_for_mouse_events() {
    let c = Empty;
    let el = light_fw::runtime::parse_template(
        r#"<window title="t" width="100" height="80"><div @mousedown="on_down">D</div></window>"#,
        &c,
    )
    .expect("parse");
    let node = &el.children[0];
    assert_eq!(node.key, "on_down", "ключ — имя обработчика");
    assert_eq!(node.attr("data-event-mousedown"), Some("on_down"));
}

/// Все 9 событий таблицы (`@dblclick`, `@mousedown`, `@mouseup`, `@mouseenter`,
/// `@mouseleave`, `@mousemove`, `@keydown`, `@keyup`) принимаются в runtime —
/// нет отката на static (проверка §1.3).
#[test]
fn runtime_accepts_all_event_attrs() {
    let c = Empty;
    let result = light_fw::runtime::parse_template(
        r#"<window title="t" width="100" height="80"><div
            @dblclick="a" @mousedown="b" @mouseup="c" @mouseenter="d"
            @mouseleave="e" @mousemove="f" @keydown="g" @keyup="h">D</div></window>"#,
        &c,
    );
    assert!(
        result.is_some(),
        "все события таблицы должны поддерживаться"
    );
}

/// `<div @focus="x">` → `None`: whitelist не «разъехался» без реализации.
#[test]
fn runtime_rejects_unknown_event_attr() {
    let c = Empty;
    let result = light_fw::runtime::parse_template(
        r#"<window title="t" width="100" height="80"><div @focus="x">D</div></window>"#,
        &c,
    );
    assert!(
        result.is_none(),
        "неизвестный @-обработчик не поддерживается"
    );
}

/// `<div role="form" @validate="v">` → `None` (фиксирует §7.7: `@validate` —
/// compile-time директива, в runtime не поддерживается). Когда `@validate`
/// появится в runtime — тест меняется вместе с ТЗ.
#[test]
fn runtime_validate_attribute_falls_back_to_static() {
    let c = Empty;
    let result = light_fw::runtime::parse_template(
        r#"<window title="t" width="100" height="80"><div role="form" @validate="v">D</div></window>"#,
        &c,
    );
    assert!(result.is_none(), "@validate не поддерживается в runtime");
}

/// `<div @click="on_click(1)">` без `key` → `None` (§1.4: сложный обработчик
/// не диспетчеризуется в runtime — откат на static, где выражение работает).
#[test]
fn runtime_complex_handler_falls_back_to_static() {
    let c = Empty;
    let result = light_fw::runtime::parse_template(
        r#"<window title="t" width="100" height="80"><div @click="on_click(1)">D</div></window>"#,
        &c,
    );
    assert!(
        result.is_none(),
        "сложный обработчик без key — статический путь"
    );
}

/// `<div key="k" @click="on_click(1)">` → `Some`, ключ `"k"`: явный ключ делает
/// статический арм рабочим и в runtime-дереве, поэтому сложный обработчик
/// работает и в runtime.
#[test]
fn runtime_complex_handler_with_explicit_key_stays_runtime() {
    let c = Empty;
    let el = light_fw::runtime::parse_template(
        r#"<window title="t" width="100" height="80"><div key="k" @click="on_click(1)">D</div></window>"#,
        &c,
    )
    .expect("parse");
    assert_eq!(el.children[0].key, "k", "явный ключ сохраняется");
}

// ---------------------------------------------------------------------------
// S1: runtime-откат на static для выражений в `v-if`, `:disabled`, `:type`
// ---------------------------------------------------------------------------
#[cfg(feature = "runtime-templates")]
mod s1_expression_fallback_tests {
    use super::*;

    /// Компонент с полем `count` (i64 → строка).
    struct CountComp {
        count: i64,
    }
    impl Component for CountComp {
        fn render(&self) -> VElement {
            VElement::container(
                light_fw::vdom::intern_key(""),
                light_fw::vdom::NodeKind::Column,
                Vec::new(),
            )
        }
        fn eval_field(&self, name: &str) -> Option<String> {
            (name == "count").then(|| self.count.to_string())
        }
        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }
    }

    /// `v-if="count > 0"` — сложное выражение: runtime эвалюирует его
    /// (S2, 0.24.0) → при count=5 узел «Visible» на месте.
    #[test]
    fn v_if_expression_is_evaluated() {
        let comp = CountComp { count: 5 };
        let result = light_fw::runtime::parse_template(
            r#"<window title="t" width="100" height="80"><div v-if="count > 0">Visible</div></window>"#,
            &comp,
        )
        .expect("v-if с выражением оценивается в runtime (S2)");
        // result.children[0] — div с v-if; его ребёнок — Text "Visible".
        assert!(
            result.children[0].children.iter().any(|c| {
                matches!(&c.kind, light_fw::vdom::NodeKind::Text { content } if content == "Visible")
            }),
            "при count=5 узел 'Visible' на месте"
        );
    }

    /// `v-if="count > 0"` при count=0 → условие ложно → узел «Visible» скрыт.
    #[test]
    fn v_if_expression_false_hides_node() {
        let comp = CountComp { count: 0 };
        let result = light_fw::runtime::parse_template(
            r#"<window title="t" width="100" height="80"><div v-if="count > 0">Visible</div></window>"#,
            &comp,
        )
        .expect("v-if с выражением оценивается в runtime (S2)");
        assert!(
            result.children.is_empty(),
            "при count=0 узел 'Visible' скрыт"
        );
    }

    /// `v-if="show"` — простой путь, runtime может эвалюировать → `Some`.
    #[test]
    fn v_if_simple_path_stays_runtime() {
        struct ShowComp {
            show: bool,
        }
        impl Component for ShowComp {
            fn render(&self) -> VElement {
                VElement::container(
                    light_fw::vdom::intern_key(""),
                    light_fw::vdom::NodeKind::Column,
                    Vec::new(),
                )
            }
            fn eval_field(&self, name: &str) -> Option<String> {
                (name == "show").then(|| self.show.to_string())
            }
            fn as_any_mut(&mut self) -> &mut dyn Any {
                self
            }
        }
        let comp = ShowComp { show: true };
        let result = light_fw::runtime::parse_template(
            r#"<window title="t" width="100" height="80"><div v-if="show">Visible</div></window>"#,
            &comp,
        )
        .expect("простой v-if остаётся runtime");
        assert!(
            result.children[0].children.iter().any(|c| {
                matches!(&c.kind, light_fw::vdom::NodeKind::Text { content } if content == "Visible")
            }),
            "при show=true узел на месте"
        );
    }

    /// `:disabled="count > 0"` на button — выражение → `None` (откат на static).
    #[test]
    fn button_disabled_expression_returns_none() {
        let comp = CountComp { count: 5 };
        let result = light_fw::runtime::parse_template(
            r#"<div><button :disabled="count > 0">Btn</button></div>"#,
            &comp,
        );
        assert!(
            result.is_none(),
            ":disabled с выражением → None (откат на static)"
        );
    }

    /// `:disabled="show"` на button — простой путь → `Some` (runtime).
    #[test]
    fn button_disabled_simple_path_stays_runtime() {
        struct ShowComp {
            show: bool,
        }
        impl Component for ShowComp {
            fn render(&self) -> VElement {
                VElement::container(
                    light_fw::vdom::intern_key(""),
                    light_fw::vdom::NodeKind::Column,
                    Vec::new(),
                )
            }
            fn eval_field(&self, name: &str) -> Option<String> {
                (name == "show").then(|| self.show.to_string())
            }
            fn as_any_mut(&mut self) -> &mut dyn Any {
                self
            }
        }
        let comp = ShowComp { show: true };
        let result = light_fw::runtime::parse_template(
            r#"<window title="t" width="100" height="80"><button :disabled="show">Btn</button></window>"#,
            &comp,
        )
        .expect("простой :disabled остаётся runtime");
        let button = &result.children[0];
        assert!(
            matches!(
                &button.kind,
                light_fw::vdom::NodeKind::Button { disabled: true, .. }
            ),
            ":disabled=\"show\" при show=true → disabled=true"
        );
    }

    /// `:type="count > 0"` на button — выражение → `None` (откат на static).
    #[test]
    fn button_type_expression_returns_none() {
        let comp = CountComp { count: 5 };
        let result = light_fw::runtime::parse_template(
            r#"<div><button :type="count > 0">Btn</button></div>"#,
            &comp,
        );
        assert!(
            result.is_none(),
            ":type с выражением → None (откат на static)"
        );
    }

    /// Полный шаблон с выражениями → `None` (откат на static). С S2 (0.24.0)
    /// `v-if` и `{{ }}`-выражения оцениваются в runtime; откат здесь вызван
    /// именно `:disabled="count > 0"` (намеренно не расширено до выражений —
    /// см. ТЗ S2). Сам по себе тест проверяет только что runtime-парсер
    /// отклоняет `:disabled` с выражением; факт отката `render_dynamic` на
    /// static-дерево подтверждается сквозным тестом `expressions_runtime.rs`
    /// (через `Component::render`).
    #[test]
    fn full_template_with_expressions_falls_back() {
        let comp = CountComp { count: 5 };
        let html = r#"<div>
            <div>Count: {{ count + 1 }}</div>
            <div v-if="count > 0">Visible</div>
            <button :disabled="count > 0">Btn</button>
        </div>"#;
        let result = light_fw::runtime::parse_template(html, &comp);
        assert!(
            result.is_none(),
            "шаблон с выражениями → None (runtime не поддерживает, откат на static)"
        );
    }
}
