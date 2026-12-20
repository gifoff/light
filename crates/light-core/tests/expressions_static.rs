//! С1-статические выражения в шаблонах (компиляционный путь).
//!
//! Эти тесты проверяют, что выразительные конструкции (`{{ expr }}`,
//! `v-if`/`v-else` с выражением, `:attr` с выражением, тернарник, `null`,
//! метод-вызов, `v-for` с локалом) **компилируются** макросом и **рендерятся**
//! в статическом дереве. Они работают только без фичи `runtime-templates`
//! (с ней рендер идёт через runtime-парсер — см. `expressions_runtime.rs`).

#![cfg(all(feature = "elements-basic", not(feature = "runtime-templates")))]

extern crate light_fw_core as light_fw;

use light_fw::prelude::*;
use light_fw::vdom::{NodeKind, Size, VElement};

/// Компонент из `templates/expressions.html`: арифметика, `null`, метод-вызов,
/// `v-if` с выражением, `:attr` с выражением и `v-for` с локалом.
#[template("tests/templates/expressions.html")]
#[proxy]
struct ExpressionsApp {
    #[default(5)]
    count: i64,
    items: Vec<String>,
}

impl ExpressionsApp {
    fn get_label(&self) -> String {
        format!("count={}", self.count())
    }
}

/// `{{ count + 1 }}` — арифметическое выражение в тексте: рендерит `6` при
/// `count=5`.
#[test]
fn expression_arithmetic_renders() {
    let app = ExpressionsApp::new();
    let tree = app.render();
    tree.find_by_content("Count: 6")
        .expect("арифметика count + 1 рендерится как 6");
}

/// `{{ null }}` — null-выражение рендерится как пустая строка (узел с пустым
/// текстом).
#[test]
fn expression_null_renders_empty() {
    let app = ExpressionsApp::new();
    let tree = app.render();
    fn walk(node: &VElement) -> bool {
        if matches!(&node.kind, NodeKind::Text { content } if content.is_empty()) {
            return true;
        }
        node.children.iter().any(walk)
    }
    assert!(walk(&tree), "null рендерится как пустая строка");
}

/// `{{ get_label() }}` — вызов метода в выражении: рендерит `count=5`.
#[test]
fn expression_method_call_renders() {
    let app = ExpressionsApp::new();
    let tree = app.render();
    tree.find_by_content("Label: count=5")
        .expect("метод-вызов get_label() рендерится");
}

/// `v-if="count > 0"` при `count=5` → узел «Visible» на месте, «Hidden» скрыт.
#[test]
fn v_if_expression_true_shows_node() {
    let app = ExpressionsApp::new();
    let tree = app.render();
    tree.find_by_content("Visible")
        .expect("v-if=\"count > 0\" при count=5 → Visible");
    assert!(
        tree.find_by_content("Hidden").is_none(),
        "v-else не должен быть виден"
    );
}

/// `v-if="count > 0"` при `count=0` → узел «Visible» скрыт, «Hidden» виден.
#[test]
fn v_if_expression_false_hides_node() {
    let app = ExpressionsApp::new();
    app.set_count(0);
    let tree = app.render();
    assert!(
        tree.find_by_content("Visible").is_none(),
        "v-if=\"count > 0\" при count=0 → Visible скрыт"
    );
    tree.find_by_content("Hidden")
        .expect("v-else виден при count=0");
}

/// `:width="count * 10"` — динамический атрибут с выражением: при `count=5`
/// ширина = 50px.
#[test]
fn dynamic_attr_expression_width() {
    let app = ExpressionsApp::new();
    let tree = app.render();
    fn find_by_width(node: &VElement, w: f32) -> Option<&VElement> {
        if matches!(&node.style.width, Size::Px(px) if *px == w) {
            return Some(node);
        }
        node.children.iter().find_map(|c| find_by_width(c, w))
    }
    assert!(
        find_by_width(&tree, 50.0).is_some(),
        ":width=\"count * 10\" при count=5 → width=50px"
    );
}

/// `:disabled="count > 0"` — кнопка заблокирована при `count=5`.
#[test]
fn dynamic_attr_expression_disabled() {
    let app = ExpressionsApp::new();
    let tree = app.render();
    let button = tree.find_by_tag("button").expect("кнопка");
    assert!(
        matches!(&button.kind, NodeKind::Button { disabled: true, .. }),
        ":disabled=\"count > 0\" при count=5 → disabled=true"
    );
}

/// `:disabled="count > 0"` при `count=0` — кнопка не заблокирована.
#[test]
fn dynamic_attr_expression_disabled_false() {
    let app = ExpressionsApp::new();
    app.set_count(0);
    let tree = app.render();
    let button = tree.find_by_tag("button").expect("кнопка");
    assert!(
        matches!(
            &button.kind,
            NodeKind::Button {
                disabled: false,
                ..
            }
        ),
        ":disabled=\"count > 0\" при count=0 → disabled=false"
    );
}

/// `v-for="item in items"` с локальной переменной: каждый элемент списка
/// рендерится со своим текстом.
#[test]
fn v_for_local_variable_renders() {
    let app = ExpressionsApp::new();
    app.set_items(vec!["A".to_owned(), "B".to_owned()]);
    let tree = app.render();
    tree.find_by_content("A")
        .expect("v-for: первый элемент списка рендерится");
    tree.find_by_content("B")
        .expect("v-for: второй элемент списка рендерится");
}
