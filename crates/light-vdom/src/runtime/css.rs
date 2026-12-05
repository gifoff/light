//! CSS-каскад в runtime-шаблонах (0.22.0): сбор `<style>` и
//! `<link rel="stylesheet">` из дерева HTML-шаблона в единый
//! [`light_css::Stylesheet`].
//!
//! Семантика зеркалит compile-time макрос (`resolve_node` в `light-macros`):
//! `<style>` принимает только текстовые литералы, `<link>` — только атрибуты
//! `rel="stylesheet"` и `href` (относительно каталога шаблона).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use light_css::{ElementView, Stylesheet, parse};

/// CSS-блок: источник текста и его происхождение (для сообщений об ошибках).
#[derive(Debug, Clone)]
pub(crate) struct CssBlock {
    /// Текст stylesheet.
    pub(crate) source: String,
    /// Источник: `<style>` внутри шаблона или путь к внешнему `.css`.
    pub(crate) origin: String,
}

/// Собирает все CSS-блоки (`<style>` и `<link rel="stylesheet">`) из дерева
/// HTML-шаблона в единый stylesheet.
///
/// Каждый блок разбирается отдельно через [`light_css::parse`]; ошибки
/// разбора объединяются в одну строку — каждая в формате
/// `"{origin}:{line}:{column}: {message}"`. Блоки объединяются через
/// [`Stylesheet::append`].
///
/// `base_dir` — каталог, в котором лежит файл шаблона (используется для
/// решения `href` у `<link>`). `None` означает, что `<link>` не поддерживается
/// (только `<style>`).
///
/// Возвращает `Ok(None)`, если CSS-блоков нет вовсе; иначе —
/// `Ok(Some(stylesheet))`. При ошибке разбора любого блока — `Err` с
/// объединёнными сообщениями.
pub(crate) fn collect_styles(
    nodes: &[light_fw_html::Node],
    base_dir: Option<&Path>,
) -> Result<Option<Stylesheet>, String> {
    let blocks = collect_blocks(nodes, base_dir)?;
    if blocks.is_empty() {
        return Ok(None);
    }
    let mut stylesheet = Stylesheet { rules: Vec::new() };
    for block in &blocks {
        match parse(&block.source) {
            Ok(sheet) => stylesheet.append(sheet),
            Err(errors) => {
                let messages = errors
                    .iter()
                    .map(|err| {
                        format!(
                            "{}:{}:{}: {}",
                            block.origin, err.line, err.column, err.message
                        )
                    })
                    .collect::<Vec<_>>();
                return Err(messages.join("\n"));
            }
        }
    }
    Ok(Some(stylesheet))
}

/// Собирает все CSS-блоки, рекурсивно обходя дерево.
fn collect_blocks(
    nodes: &[light_fw_html::Node],
    base_dir: Option<&Path>,
) -> Result<Vec<CssBlock>, String> {
    let mut blocks = Vec::new();
    for node in nodes {
        match node {
            light_fw_html::Node::Text(_) => {}
            light_fw_html::Node::Element(element) if element.name == "style" => {
                if !element.attrs.is_empty() {
                    return Err("<style> не принимает атрибуты".to_owned());
                }
                let mut source = String::new();
                for child in &element.children {
                    match child {
                        light_fw_html::Node::Text(segments) => {
                            for segment in segments {
                                match segment {
                                    light_fw_html::Segment::Literal(text) => source.push_str(text),
                                    light_fw_html::Segment::Path(_) => {
                                        return Err(
                                            "интерполяция {{ … }} в <style> не поддерживается"
                                                .to_owned(),
                                        );
                                    }
                                }
                            }
                        }
                        light_fw_html::Node::Element(_) => {
                            return Err("<style> не может содержать элементы".to_owned());
                        }
                    }
                }
                blocks.push(CssBlock {
                    source,
                    origin: "<style>".to_owned(),
                });
            }
            light_fw_html::Node::Element(element) if element.name == "link" => {
                let mut rel = None;
                let mut href = None;
                for attr in &element.attrs {
                    match attr.name.as_str() {
                        "rel" => rel = Some(attr.value.clone()),
                        "href" => href = Some(attr.value.clone()),
                        _ => {
                            return Err("<link> принимает только атрибуты rel и href".to_owned());
                        }
                    }
                }
                let rel =
                    rel.ok_or_else(|| "<link> требуется атрибут rel=\"stylesheet\"".to_owned())?;
                if !rel.eq_ignore_ascii_case("stylesheet") {
                    return Err("<link> атрибут rel должен быть \"stylesheet\"".to_owned());
                }
                let href = href.ok_or_else(|| {
                    "<link> требуется атрибут href=\"путь/к/css-файлу\"".to_owned()
                })?;
                if href.is_empty() {
                    return Err("<link> атрибут href не может быть пустым".to_owned());
                }
                if !element.children.is_empty() {
                    return Err("<link> не может содержать элементы".to_owned());
                }
                let base_dir =
                    base_dir.ok_or_else(|| "<link> требует базовый каталог".to_owned())?;
                let target = base_dir.join(&href);
                let source = std::fs::read_to_string(&target).map_err(|error| {
                    format!("Не удалось прочитать файл `{}`: {error}", target.display())
                })?;
                blocks.push(CssBlock {
                    source,
                    origin: target.display().to_string(),
                });
            }
            light_fw_html::Node::Element(element) => {
                blocks.extend(collect_blocks(&element.children, base_dir)?);
            }
        }
    }
    Ok(blocks)
}

/// Собирает зависимости CSS (`<link rel="stylesheet">`): пары
/// `(путь, mtime)` для hot-reload. Файл, который не удалось прочитать,
/// помечается как `None` (при следующей проверке будет считаться изменённым).
///
/// Используется только в `render_dynamic` (фича `runtime-templates`), поэтому
/// без фичи это мёртвый код.
#[cfg_attr(not(feature = "runtime-templates"), allow(dead_code))]
pub(crate) fn collect_css_deps(
    nodes: &[light_fw_html::Node],
    base_dir: Option<&Path>,
) -> Vec<(PathBuf, Option<Duration>)> {
    let mut deps = Vec::new();
    for node in nodes {
        if let light_fw_html::Node::Element(element) = node {
            if element.name == "link"
                && element
                    .attrs
                    .iter()
                    .any(|attr| attr.name == "rel" && attr.value.eq_ignore_ascii_case("stylesheet"))
                && let (Some(href), Some(base_dir)) = (
                    element
                        .attrs
                        .iter()
                        .find(|attr| attr.name == "href")
                        .map(|a| a.value.as_str()),
                    base_dir,
                )
                && !href.is_empty()
            {
                let target = base_dir.join(href);
                let mtime = std::fs::metadata(&target)
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok());
                deps.push((target, mtime));
            }
            deps.extend(collect_css_deps(&element.children, base_dir));
        }
    }
    deps
}

/// Взгляд на элемент для матчинга селекторов: только тег и статические
/// `id`/`class`. Если у элемента есть динамическая привязка `:id` или
/// `:class`, соответствующее поле — `None` (элемент не матчится по этому
/// селектору) — те же семантики, что в compile-time `StaticElement`.
pub(crate) fn element_view(element: &light_fw_html::Element) -> ElementView<'_> {
    let has_dynamic = |name: &str| element.attrs.iter().any(|attr| attr.name == name);
    ElementView {
        tag: element.name.as_str(),
        id: if has_dynamic(":id") {
            None
        } else {
            element
                .attrs
                .iter()
                .find(|attr| attr.name == "id")
                .map(|attr| attr.value.as_str())
        },
        class: if has_dynamic(":class") {
            None
        } else {
            element
                .attrs
                .iter()
                .find(|attr| attr.name == "class")
                .map(|attr| attr.value.as_str())
        },
    }
}
