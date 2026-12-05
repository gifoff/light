//! Runtime `<include>` и hot-reload зависимостей шаблона (0.22.0).
//!
//! Проверяет runtime-парсер: разрешение `<include src="...">` (вставка на
//! месте, относительные пути от включающего файла, детект циклов, недостающий
//! файл), `<link rel="stylesheet">` внутри include, порядок CSS-каскада и
//! hot-reload включённых шаблонов и внешних CSS через
//! [`light_fw::runtime::render_dynamic`].
//!
//! Временные каталоги создаются в `target/tmp/` рабочего пространства
//! (не в `std::env::temp_dir()`) — так тесты не зависят от системного temp-директории.

#![cfg(feature = "runtime-templates")]

extern crate light_fw_core as light_fw;

use std::any::Any;
use std::fs;
use std::path::Path;
use std::thread;
use std::time::Duration;

use light_fw::component::Component;
use light_fw::vdom::{NodeKind, VElement};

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

/// Каталог для include-тестов (уникальный по тесту) в `target/tmp/` рабочего
/// пространства.
fn include_dir(name: &str) -> std::path::PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("target")
        .join("tmp")
        .join(format!("light-include-{}-{}", std::process::id(), name));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Сбор всего простого текста дерева (рекурсивно).
fn collect_text(element: &VElement) -> String {
    let mut out = String::new();
    element.collect_plain_text_public(&mut out);
    out
}

/// Сбор всех ключей дерева (корень + потомки, в порядке обхода).
fn collect_keys(element: &VElement, out: &mut Vec<String>) {
    out.push(element.key.to_string());
    for child in &element.children {
        collect_keys(child, out);
    }
}

// ---------------------------------------------------------------------------
// Разрешение <include>
// ---------------------------------------------------------------------------

/// Двойной include: оба текста присутствуют, узлов `<include>` в дереве нет.
#[test]
fn multi_include_texts_present_no_include_nodes() {
    let dir = include_dir("multi");
    fs::write(dir.join("a.html"), "<div><span>First</span></div>").unwrap();
    fs::write(dir.join("b.html"), "<div><span>Second</span></div>").unwrap();

    let html = r#"<div><span>A</span></div><include src="a.html"></include><include src="b.html"></include>"#;
    let tree = light_fw::runtime::parse_template_in_dir(html, &Empty, Some(&dir))
        .expect("multi-include must parse at runtime");
    // Корень — колонка с тремя детьми (div, div, div): include вставлены на месте.
    assert_eq!(
        tree.children.len(),
        3,
        "включённые шаблоны вставляются на месте тега"
    );
    assert!(
        tree.children.iter().all(|child| child.tag != "include"),
        "в дереве не должно остаться узлов <include>"
    );
    let text = collect_text(&tree);
    assert!(text.contains("A"), "собственный текст сохранён");
    assert!(text.contains("First"), "первый include вставлен");
    assert!(text.contains("Second"), "второй include вставлен");
    let _ = fs::remove_dir_all(&dir);
}

/// Include разрешается относительно каталога включающего файла, а не
/// каталога главного шаблона.
#[test]
fn include_resolves_relative_to_including_file() {
    let dir = include_dir("nested");
    fs::create_dir_all(dir.join("parts/sub")).unwrap();
    // a.html включает sub/b.html — путь должен решаться от parts/.
    fs::write(
        dir.join("parts/a.html"),
        r#"<div><span>A</span></div><include src="sub/b.html"></include>"#,
    )
    .unwrap();
    fs::write(dir.join("parts/sub/b.html"), "<div><span>B</span></div>").unwrap();
    // Двойник b.html в корне: если путь решился от каталога app — попадёт он.
    fs::write(dir.join("b.html"), "<div><span>WRONG</span></div>").unwrap();

    let html = r#"<include src="parts/a.html"></include>"#;
    let tree = light_fw::runtime::parse_template_in_dir(html, &Empty, Some(&dir))
        .expect("nested include must parse at runtime");
    let text = collect_text(&tree);
    assert!(text.contains("B"), "include разрешён относительно parts/");
    assert!(
        !text.contains("WRONG"),
        "не должен попасть b.html из корневого каталога"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// Циклический include → `None`, без panics.
#[test]
fn include_cycle_returns_none() {
    let dir = include_dir("cycle");
    fs::write(dir.join("a.html"), r#"<include src="b.html"></include>"#).unwrap();
    fs::write(dir.join("b.html"), r#"<include src="a.html"></include>"#).unwrap();

    let html = r#"<include src="a.html"></include>"#;
    assert!(
        light_fw::runtime::parse_template_in_dir(html, &Empty, Some(&dir)).is_none(),
        "циклический include должен отклоняться"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// Неполучающийся include → `None`.
#[test]
fn missing_include_returns_none() {
    let dir = include_dir("missing");
    let html = r#"<include src="nope.html"></include>"#;
    assert!(
        light_fw::runtime::parse_template_in_dir(html, &Empty, Some(&dir)).is_none(),
        "недостающий include должен отклоняться"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// `<link rel="stylesheet">` внутри include разрешается относительно
/// каталога включающего файла.
#[test]
fn link_inside_include_relative_to_include_dir() {
    let dir = include_dir("link");
    fs::create_dir_all(dir.join("parts")).unwrap();
    fs::write(
        dir.join("parts/p.html"),
        r#"<link rel="stylesheet" href="p.css"><div class="box">X</div>"#,
    )
    .unwrap();
    fs::write(dir.join("parts/p.css"), ".box { color: #123456; }").unwrap();
    // Двойник p.css в корне — должен не примениться.
    fs::write(dir.join("p.css"), ".box { color: #FF0000; }").unwrap();

    let html = r#"<include src="parts/p.html"></include>"#;
    let tree = light_fw::runtime::parse_template_in_dir(html, &Empty, Some(&dir))
        .expect("link inside include must parse at runtime");
    // `<link>` не попадает в дерево: корень — колонка с одним div.
    assert_eq!(tree.children.len(), 1);
    assert_eq!(
        tree.children[0].style.font_color,
        Some(0x123456FF),
        "CSS взят из каталога include"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// `<link>`/`<style>` внутри контейнера (не в корне документа) тоже
/// попадают в stylesheet и в зависимости для hot-reload.
#[test]
fn link_and_style_inside_container_applied() {
    let dir = include_dir("nested-css");
    fs::write(
        dir.join("app.html"),
        r#"<window title="T" width="480" height="320"><link rel="stylesheet" href="app.css"><div class="hero"><span class="hero-sub">X</span></div></window>"#,
    )
    .unwrap();
    fs::write(
        dir.join("app.css"),
        ".hero { background: #00FF00; } .hero-sub { color: #0000FF; }",
    )
    .unwrap();

    let path: &'static str = Box::leak(
        dir.join("app.html")
            .to_str()
            .unwrap()
            .to_string()
            .into_boxed_str(),
    );
    const HTML: &str = r#"<window title="T" width="480" height="320"><link rel="stylesheet" href="app.css"><div class="hero"><span class="hero-sub">X</span></div></window>"#;

    // 1) Первый рендер: CSS из <link> применён.
    let tree1 = light_fw::runtime::render_dynamic(path, HTML, &Empty).expect("first render");
    let hero = &tree1.children[0];
    assert_eq!(
        hero.style.background,
        Some(0x00FF00FF),
        "CSS из <link> (в корне <window>) применён к контейнеру"
    );
    assert_eq!(
        hero.children[0].style.font_color,
        Some(0x0000FFFF),
        "CSS из <link> применён к потомку"
    );

    // 2) Hot-reload: меняем только CSS.
    thread::sleep(Duration::from_millis(100));
    fs::write(
        dir.join("app.css"),
        ".hero { background: #0000FF; } .hero-sub { color: #FFFF00; }",
    )
    .unwrap();
    let tree2 = light_fw::runtime::render_dynamic(path, HTML, &Empty).expect("second render");
    assert_eq!(
        tree2.children[0].style.background,
        Some(0x0000FFFF),
        "CSS из <link> перечитан (hot-reload)"
    );

    let _ = fs::remove_dir_all(&dir);
}

/// Порядок каскада: блок `<style>` из include стоит в документе на месте
/// тега include — он переопределяет стили главного шаблона.
#[test]
fn cascade_order_include_block_at_include_position() {
    let dir = include_dir("cascade");
    fs::write(
        dir.join("a.html"),
        r#"<style>.box { color: #00FF00; }</style><div class="box">X</div>"#,
    )
    .unwrap();

    let html = r#"<style>.box { color: #FF0000; }</style><include src="a.html"></include>"#;
    let tree = light_fw::runtime::parse_template_in_dir(html, &Empty, Some(&dir))
        .expect("cascade must parse at runtime");
    assert_eq!(
        tree.children[0].style.font_color,
        Some(0x00FF00FF),
        "блок include идёт после блока главного шаблона — выигрывает каскад"
    );
    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// Hot-reload зависимостей через render_dynamic
// ---------------------------------------------------------------------------

/// Hot-reload: изменение включённого шаблона видно в следующем рендере.
#[test]
fn hot_reload_include() {
    let dir = include_dir("hot-include");
    let html_path = dir.join("app.html");
    let part_path = dir.join("parts.html");

    const HTML: &str = r#"<include src="parts.html"></include>"#;
    fs::write(&html_path, HTML).unwrap();
    fs::write(&part_path, "<div><span>old</span></div>").unwrap();

    // Путь должен быть `&'static str` — утекаем в heap.
    let path: &'static str = Box::leak(html_path.to_str().unwrap().to_string().into_boxed_str());

    // 1) Первый рендер: старый include.
    let tree1 = light_fw::runtime::render_dynamic(path, HTML, &Empty).expect("first render");
    assert!(
        collect_text(&tree1).contains("old"),
        "первый рендер показывает old"
    );

    // 2) Меняем только включённый файл (контент + mtime).
    thread::sleep(Duration::from_millis(100));
    fs::write(&part_path, "<div><span>new</span></div>").unwrap();

    let tree2 = light_fw::runtime::render_dynamic(path, HTML, &Empty).expect("second render");
    assert!(
        collect_text(&tree2).contains("new"),
        "изменённый include должен быть перечитан (hot-reload)"
    );
    assert!(!collect_text(&tree2).contains("old"), "старый текст исчез");

    let _ = fs::remove_dir_all(&dir);
}

/// Hot-reload: CSS, на который ссылается `<link>` внутри include, перечитывается.
#[test]
fn hot_reload_css_referenced_by_include() {
    let dir = include_dir("hot-css");
    let html_path = dir.join("app.html");
    let part_path = dir.join("parts.html");
    let css_path = dir.join("p.css");

    const HTML: &str = r#"<include src="parts.html"></include>"#;
    fs::write(&html_path, HTML).unwrap();
    fs::write(
        &part_path,
        r#"<link rel="stylesheet" href="p.css"><div class="box">X</div>"#,
    )
    .unwrap();
    fs::write(&css_path, ".box { color: #FF0000; }").unwrap();

    let path: &'static str = Box::leak(html_path.to_str().unwrap().to_string().into_boxed_str());

    // 1) Первый рендер: CSS v1.
    let tree1 = light_fw::runtime::render_dynamic(path, HTML, &Empty).expect("first render");
    assert_eq!(
        tree1.children[0].style.font_color,
        Some(0xFF0000FF),
        "CSS v1 применён"
    );

    // 2) Меняем только CSS (контент + mtime).
    thread::sleep(Duration::from_millis(100));
    fs::write(&css_path, ".box { color: #00FF00; }").unwrap();

    let tree2 = light_fw::runtime::render_dynamic(path, HTML, &Empty).expect("second render");
    assert_eq!(
        tree2.children[0].style.font_color,
        Some(0x00FF00FF),
        "CSS из include перечитан (hot-reload)"
    );

    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// Ключи дерева
// ---------------------------------------------------------------------------

/// Ключи дерева с include совпадают с ключами эквивалентного плоского дерева:
/// вставка на месте не сдвигает позиционные ключи.
#[test]
fn include_tree_keys_match_flat_tree_keys() {
    let dir = include_dir("keys");
    fs::write(dir.join("b.html"), "<div><span>B</span></div>").unwrap();

    // Эквивалентное плоское дерево.
    let flat = r#"<div><span>A</span></div><div><span>B</span></div>"#;
    let flat_tree = light_fw::runtime::parse_template(flat, &Empty).expect("flat parse");

    // То же дерево, где второй div приходит из include.
    let html = r#"<div><span>A</span></div><include src="b.html"></include>"#;
    let tree =
        light_fw::runtime::parse_template_in_dir(html, &Empty, Some(&dir)).expect("include parse");

    let mut flat_keys = Vec::new();
    collect_keys(&flat_tree, &mut flat_keys);
    let mut include_keys = Vec::new();
    collect_keys(&tree, &mut include_keys);
    assert_eq!(
        flat_keys, include_keys,
        "include не должен сдвигать позиционные ключи"
    );
    let _ = fs::remove_dir_all(&dir);
}
