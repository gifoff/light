//! CSS-каскад и hot-reload `.css` в runtime-шаблонах (0.22.0).
//!
//! Проверяет runtime-парсер: `<style>` и `<link rel="stylesheet">`, матчинг
//! селекторов (id/класс/тег/комбинаторы/универсальный/списки), приоритет
//! (дефолт → CSS → инлайн-атрибуты), исключение из матчинга через
//! `:id`/`:class` и hot-reload CSS-файлов через
//! [`light_fw::runtime::render_dynamic`].
//!
//! Ключи runtime-дерева (` .0`, `.0.1` и т. д.) отличаются от ключей
//! статического дерева, поэтому здесь используются индексы детей, а не
//! `tree.get("…")`.

#![cfg(feature = "runtime-templates")]

extern crate light_fw_core as light_fw;

use std::any::Any;
use std::fs;
use std::path::Path;
use std::thread;
use std::time::Duration;

use light_fw::component::Component;
use light_fw::vdom::{Edges, NodeKind, Size, VElement};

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
// <style>: каскад, селекторы, приоритет
// ---------------------------------------------------------------------------

/// `<style>` с id, классом, тегами, комбинатором детей, `!important`,
/// универсальным селектором и списком селекторов.
#[test]
fn style_block_full_cascade() {
    let html = r#"<style>
        #main { width: 300px; }
        .card { width: 200px; color: #00FF00 !important; padding: 4px; }
        div { width: 100px; padding: 2px; background: #0000FF; }
        div > span { height: 50%; }
        * { margin: 1px; }
        .a, .b { color: #123456; }
    </style>
    <window title="t">
        <div id="main" class="card">
            <span>x</span>
        </div>
        <div class="b">Y</div>
    </window>"#;
    let tree = light_fw::runtime::parse_template_in_dir(html, &Empty, None)
        .expect("style block must parse at runtime");
    // `<style>` не попадает в дерево: корень — window, в нём два div.
    assert_eq!(tree.children.len(), 2);
    let main = &tree.children[0];
    assert_eq!(main.style.width, Size::Px(300.0), "id > class > tag");
    assert_eq!(
        main.style.font_color,
        Some(0x00FF00FF),
        "!important выигрывает у обычной декларации"
    );
    assert_eq!(
        main.style.padding,
        Edges {
            top: 4.0,
            right: 4.0,
            bottom: 4.0,
            left: 4.0
        },
        "класс (.card) побеждает правило div"
    );
    assert_eq!(
        main.style.background,
        Some(0x0000FFFF),
        "background из правила div"
    );
    assert_eq!(
        main.style.margin,
        Edges {
            top: 1.0,
            right: 1.0,
            bottom: 1.0,
            left: 1.0
        },
        "универсальный селектор *"
    );
    let span = &main.children[0];
    assert_eq!(
        span.style.height,
        Size::Percent(50.0),
        "комбинатор div > span"
    );
    let b = &tree.children[1];
    assert_eq!(
        b.style.font_color,
        Some(0x123456FF),
        "список селекторов .a, .b"
    );
}

/// `<style>` с инлайн-атрибутами: атрибуты побеждают CSS-каскад.
#[test]
fn inline_attrs_beat_css() {
    let html = r#"<style>.card { width: 200px; height: 200px; }</style>
        <div class="card" width="75">Динамика</div>"#;
    let tree = light_fw::runtime::parse_template_in_dir(html, &Empty, None).expect("parse");
    let div = &tree.children[0];
    assert_eq!(
        div.style.width,
        Size::Px(75.0),
        "инлайн-атрибут выигрывает у CSS"
    );
    assert_eq!(div.style.height, Size::Px(200.0), "height остаётся из CSS");
}

/// `<link rel="stylesheet">` с `base_dir` — внешний stylesheet применяется.
#[test]
fn link_stylesheet_applies() {
    let html = include_str!("templates/css_link.html");
    let base_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/templates");
    let tree = light_fw::runtime::parse_template_in_dir(html, &Empty, Some(&base_dir))
        .expect("link stylesheet must parse at runtime");
    // `<link>` не попадает в дерево: корень — Column с одним div, в нём span.
    let span = &tree.children[0].children[0];
    assert_eq!(span.style.height, Size::Px(25.0), "height из внешнего CSS");
    assert_eq!(
        span.style.font_color,
        Some(0x123456FF),
        "color из внешнего CSS"
    );
}

/// `<link>` без `base_dir` → `None` (путь не может быть разрешён).
#[test]
fn link_without_base_dir_rejected() {
    let html = include_str!("templates/css_link.html");
    assert!(
        light_fw::runtime::parse_template_in_dir(html, &Empty, None).is_none(),
        "<link> требует базовый каталог"
    );
}

/// Динамические `:id`/`:class` исключают элемент из матчинга селекторов.
#[test]
fn dynamic_id_class_skip_matching() {
    let html = r#"<style>
        #stat { width: 44px; }
        .card { height: 55px; }
    </style>
    <div id="stat" :id="dyn">A</div>
    <div class="card" :class="dyn">B</div>
    <div id="stat">C</div>"#;
    let tree = light_fw::runtime::parse_template_in_dir(html, &Empty, None).expect("parse");
    let a = &tree.children[0];
    assert_eq!(
        a.style.width,
        Size::Auto,
        "динамический :id → #stat не матчит"
    );
    let b = &tree.children[1];
    assert_eq!(
        b.style.height,
        Size::Auto,
        "динамический :class → .card не матчит"
    );
    let c = &tree.children[2];
    assert_eq!(
        c.style.width,
        Size::Px(44.0),
        "статический id по-прежнему матчит"
    );
}

/// Ошибка разбора CSS (неизвестное свойство) → `None`, без паники.
#[test]
fn css_parse_error_returns_none() {
    let html = r#"<style>.card { unknown-prop: 5px; }</style><div class="card">x</div>"#;
    assert!(
        light_fw::runtime::parse_template_in_dir(html, &Empty, None).is_none(),
        "неизвестное свойство CSS должно отклонять шаблон"
    );
}

// ---------------------------------------------------------------------------
// Hot-reload через render_dynamic
// ---------------------------------------------------------------------------

/// Каталог в temp-dir для тестов hot-reload (уникальный по тесту).
fn hot_reload_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "light-css-hot-reload-{}-{}",
        std::process::id(),
        name
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Hot-reload: смена только CSS-файла (контент + mtime) видна в следующем
/// рендере; структура дерева **не меняется** (шаблон перечитывается целиком —
/// mtime любой зависимости сменился, — но контент HTML тот же). Смена самого
/// HTML — перечитывает новый каркас.
#[test]
fn hot_reload_css_only() {
    let dir = hot_reload_dir("only");
    let html_path = dir.join("app.html");
    let css_path = dir.join("app.css");

    const HTML: &str = r#"<link rel="stylesheet" href="app.css"><window title="t"><div class="box">A</div></window>"#;
    fs::write(&html_path, HTML).unwrap();
    fs::write(&css_path, ".box { color: #FF0000; }").unwrap();

    // Путь должен быть `&'static str` — утекаем в heap.
    let path: &'static str = Box::leak(html_path.to_str().unwrap().to_string().into_boxed_str());

    // 1) Первый рендер: CSS v1.
    let tree1 = light_fw::runtime::render_dynamic(path, HTML, &Empty).expect("first render");
    assert_eq!(tree1.children.len(), 1, "один div");
    assert_eq!(
        tree1.children[0].style.font_color,
        Some(0xFF0000FF),
        "CSS v1 применён"
    );

    // 2) Меняем только CSS (контент + mtime). Пауза перед записью гарантированно
    //    сдвигает mtime (на Windows разрешение timestamps грубое, а рендер между
    //    записями — быстрый). mtime изменился → шаблон перечитывается целиком
    //    (включая HTML), но контент HTML тот же: структура дерева та же, цвет
    //    обновлён.
    thread::sleep(Duration::from_millis(100));
    fs::write(&css_path, ".box { color: #00FF00; }").unwrap();

    let tree2 = light_fw::runtime::render_dynamic(path, HTML, &Empty).expect("second render");
    assert_eq!(
        tree2.children.len(),
        1,
        "структура дерева не изменилась: в нём один div"
    );
    assert_eq!(
        tree2.children[0].style.font_color,
        Some(0x00FF00FF),
        "CSS v2 применён (hot-reload)"
    );

    // 3) Меняем HTML (новый каркас) → mtime изменился → перечитывается, новый
    //    каркас появляется в дереве.
    thread::sleep(Duration::from_millis(100));
    fs::write(
        &html_path,
        r#"<link rel="stylesheet" href="app.css"><window title="t"><div class="box">A</div><div class="box">B</div></window>"#,
    )
    .unwrap();

    let tree3 = light_fw::runtime::render_dynamic(path, HTML, &Empty).expect("third render");
    assert_eq!(tree3.children.len(), 2, "HTML перечитан: в дереве два div");

    let _ = fs::remove_dir_all(&dir);
}

/// Hot-reload: исчезновение и появление CSS-файла.
#[test]
fn hot_reload_css_appear_disappear() {
    let dir = hot_reload_dir("appear");
    let html_path = dir.join("app.html");
    let css_path = dir.join("app.css");

    const HTML: &str = r#"<link rel="stylesheet" href="app.css"><window title="t"><div class="box">A</div></window>"#;
    fs::write(&html_path, HTML).unwrap();
    fs::write(&css_path, ".box { color: #FF0000; }").unwrap();

    let path: &'static str = Box::leak(html_path.to_str().unwrap().to_string().into_boxed_str());

    let tree1 = light_fw::runtime::render_dynamic(path, HTML, &Empty).expect("first render");
    assert_eq!(
        tree1.children[0].style.font_color,
        Some(0xFF0000FF),
        "CSS применён"
    );

    // Файл исчез → откат на fallback (fallback содержит тот же <link> → None).
    fs::remove_file(&css_path).unwrap();
    assert!(
        light_fw::runtime::render_dynamic(path, HTML, &Empty).is_none(),
        "исчезший CSS-файл → fallback"
    );

    // Файл появился (с новым содержимым) → пересборка. Пауза перед записью
    // гарантированно отличает mtime новой записи от кэшированного.
    thread::sleep(Duration::from_millis(100));
    fs::write(&css_path, ".box { color: #00FF00; }").unwrap();
    let tree3 = light_fw::runtime::render_dynamic(path, HTML, &Empty).expect("third render");
    assert_eq!(
        tree3.children[0].style.font_color,
        Some(0x00FF00FF),
        "появившийся CSS-файл применён"
    );

    let _ = fs::remove_dir_all(&dir);
}
