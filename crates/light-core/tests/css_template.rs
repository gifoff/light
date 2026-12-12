//! CSS-каскад в шаблонах (0.22.0): `<style>` и `<link rel="stylesheet">`
//! компилируются в стили VDOM-узлов.
//!
//! Приоритет значений (от низшего к высшему): значения по умолчанию →
//! CSS-каскад → инлайн-атрибуты Light.
//!
//! Эти тесты проверяют компиляционный путь макроса. При включённой фиче
//! `runtime-templates` рендер идёт через runtime-парсер (который тоже
//! поддерживает `<style>`/`<link>` — см. `runtime_css.rs`), но возвращает
//! дерево с другими ключами узлов (`.0` вместо `0`), поэтому assertions по
//! ключам здесь работают только для статического дерева — тесты отключаются
//! при `runtime-templates`.

#![cfg(not(feature = "runtime-templates"))]

extern crate light_fw_core as light_fw;

use light_fw::prelude::*;
use light_fw::vdom::{Edges, NodeKind, Size};

/// Компонент из `templates/css.html`: `<style>` с id, классом, тегами,
/// комбинатором детей, `!important` и сокращением `flex`.
#[template("tests/templates/css.html")]
#[proxy]
struct CssApp {}

#[test]
fn style_block_applies_cascade_to_nodes() {
    let tree = CssApp::new().render();
    assert_eq!(tree.children.len(), 1, "в окне один корневой контейнер");
    assert_eq!(tree.children[0].children.len(), 6, "в контейнере 6 детей");
    assert!(
        matches!(tree.children[0].kind, NodeKind::Column),
        "первый ребёнок — Column"
    );

    let main = tree.get("0").expect("div#main");
    assert_eq!(
        main.style.width,
        Size::Px(300.0),
        "width из правила #main (id > class > tag)"
    );
    assert_eq!(
        main.style.font_color,
        Some(0x00FF00FF),
        "color из правила .card"
    );
    assert_eq!(
        main.style.background,
        Some(0xFF0000FF),
        "background из правила #main"
    );
    assert_eq!(
        main.style.padding,
        Edges {
            top: 4.0,
            right: 4.0,
            bottom: 4.0,
            left: 4.0,
        },
        "padding: class (.card) побеждает правило div"
    );

    let fixed = tree.get("0.1").expect("div с width=50");
    assert_eq!(
        fixed.style.width,
        Size::Px(50.0),
        "инлайн-атрибут width выигрывает у CSS"
    );

    let flex = tree.get("0.2").expect("div.flex");
    assert_eq!(flex.style.flex_grow, 1.0, "flex-grow из сокращения flex");
    assert_eq!(
        flex.style.flex_shrink, 1.0,
        "flex-shrink из сокращения flex"
    );

    let spaced = tree.get("0.3").expect("div.spaced");
    assert_eq!(
        spaced.style.margin,
        Edges {
            top: 1.0,
            right: 2.0,
            bottom: 3.0,
            left: 4.0,
        },
        "margin из правила .spaced"
    );

    let span = tree.get("0.4.0").expect("span внутри div");
    assert_eq!(
        span.style.height,
        Size::Percent(50.0),
        "height из селектора `div > span`"
    );

    let h1 = tree.get("0.5.0").expect("h1");
    assert_eq!(
        h1.style.font_size,
        Some(50.0),
        "font-size h1 из CSS сильнее дефолтного"
    );

    let h2 = tree.get("0.5.2").expect("второй h2");
    assert_eq!(h2.style.font_size, Some(11.0), "font-size h2 из CSS");
}

/// Компонент из `templates/css_link.html`: внешний stylesheet через `<link>`.
#[template("tests/templates/css_link.html")]
#[proxy]
struct CssLinkApp {}

#[test]
fn link_stylesheet_applies_to_nodes() {
    let tree = CssLinkApp::new().render();
    let span = tree.get("0.0").expect("span.linked");
    assert_eq!(span.style.height, Size::Px(25.0), "height из внешнего CSS");
    assert_eq!(
        span.style.font_color,
        Some(0x123456FF),
        "color из внешнего CSS"
    );
}

/// Компонент из `templates/pages/css_main.html`: stylesheet внутри
/// файла, подгруженного через `<include>`.
#[template("tests/templates/pages/css_main.html")]
#[proxy]
struct CssIncludeApp {}

#[test]
fn include_scopes_external_stylesheet() {
    let tree = CssIncludeApp::new().render();
    let span = tree.get("0").expect("span.section");
    assert_eq!(
        span.style.width,
        Size::Px(33.0),
        "width из stylesheet включённого через <include>"
    );
}

/// Компонент из `templates/css_dynamic.html`: динамический атрибут
/// переопределяет CSS-каскад.
#[template("tests/templates/css_dynamic.html")]
#[proxy]
struct CssDynamicApp {
    w: i64,
}

#[test]
fn dynamic_attrs_beat_css_cascade() {
    let app = CssDynamicApp::new();
    app.set_w(75);
    let tree = app.render();
    let div = tree.get("0").expect("div.card");
    assert_eq!(
        div.style.width,
        Size::Px(75.0),
        "динамический :width выигрывает у CSS"
    );
    assert_eq!(div.style.height, Size::Px(200.0), "height остаётся из CSS");
}

/// Компонент из `templates/css_pointer_events.html`: `pointer-events` из
/// CSS-каскада, инлайнового атрибута и динамической привязки.
#[template("tests/templates/css_pointer_events.html")]
#[proxy]
struct CssPointerEventsApp {
    pe: bool,
}

#[test]
fn pointer_events_from_css_and_attrs() {
    let app = CssPointerEventsApp::new();
    let tree = app.render();
    let css_none = tree.get("0").expect("div.no-mouse");
    assert_eq!(
        css_none.style.pointer_events,
        Some(false),
        "pointer-events: none из CSS"
    );
    let attr_none = tree.get("1").expect("div pointer-events=\"none\"");
    assert_eq!(
        attr_none.style.pointer_events,
        Some(false),
        "pointer-events=\"none\" → Some(false)"
    );
    let attr_auto = tree.get("2").expect("div pointer-events=\"auto\"");
    assert_eq!(
        attr_auto.style.pointer_events,
        Some(true),
        "pointer-events=\"auto\" → Some(true)"
    );
    let dynamic = tree.get("3").expect("div :pointer-events");
    assert_eq!(
        dynamic.style.pointer_events,
        Some(false),
        "динамический :pointer-events с pe=false → Some(false)"
    );

    let app = CssPointerEventsApp::new();
    app.set_pe(true);
    let tree = app.render();
    let dynamic = tree.get("3").expect("div :pointer-events");
    assert_eq!(
        dynamic.style.pointer_events,
        Some(true),
        "динамический :pointer-events с pe=true → Some(true)"
    );
}

/// Компонент из `templates/css_dynamic_id.html`: динамические `:id`/`:class`
/// исключают элемент из матчинга CSS-селекторов.
#[template("tests/templates/css_dynamic_id.html")]
#[proxy]
struct CssDynamicIdApp {
    dyn_id: String,
    dyn_class: String,
}

#[test]
fn dynamic_id_and_class_skip_css_matching() {
    let app = CssDynamicIdApp::new();
    let tree = app.render();
    let a = tree.get("0").expect("div A");
    assert_eq!(
        a.style.width,
        Size::Auto,
        "динамический :id → селектор #stat не матчится"
    );
    let b = tree.get("1").expect("div B");
    assert_eq!(
        b.style.height,
        Size::Auto,
        "динамический :class → селектор .card не матчится"
    );
    let c = tree.get("2").expect("div C");
    assert_eq!(
        c.style.width,
        Size::Px(44.0),
        "статический id по-прежнему матчит селектор #stat"
    );
}
