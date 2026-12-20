//! Разрешение `<include src="...">` в runtime-шаблонах (0.22.0).
//!
//! Семантика — точное зеркало compile-time макроса (`resolve_node` в
//! `light-macros/src/template/parser.rs`): `<include>` разрешается относительно
//! файла, который его содержит, и его содержимое вставляется **на месте тега** —
//! так позиционные ключи совпадают со статическим деревом. Циклические include
//! выявляются через [`Path::canonicalize`] и отклоняются с цепочкой файлов.
//!
//! `<style>` и `<link rel="stylesheet">` вынимаются из дерева и превращаются в
//! [`CssBlock`]; пути внешних `.css` добавляются в зависимости для hot-reload.
//!
//! Ошибки возвращаются как `Err(String)`, без panics.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use light_fw_html::{Attr, Node, Segment};

use super::css::CssBlock;

/// Результат разрешения include-дерева: итоговые узлы, собранные CSS-блоки и
/// зависимости (файлы) для hot-reload.
#[derive(Debug, Clone)]
pub(crate) struct Resolved {
    /// Узлы после вставки `<include>` и удаления `<style>`/`<link>`.
    pub(crate) nodes: Vec<Node>,
    /// Собранные CSS-блоки (в порядке появления в документе).
    pub(crate) blocks: Vec<CssBlock>,
    /// Зависимости: `(путь, mtime)` для каждого включённого шаблона и `.css`.
    pub(crate) deps: Vec<(PathBuf, Option<Duration>)>,
}

/// Читает файл шаблона, разбирает его и разрешает все вложенные
/// `<include>`, `<style>` и `<link>`.
///
/// `stack` — цепочка уже читаемых файлов (канонические пути) для обнаружения
/// циклов include. Сам файл добавляется в зависимости (для hot-reload).
pub(crate) fn resolve_file(path: &Path, stack: &mut Vec<PathBuf>) -> Result<Resolved, String> {
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if let Some(position) = stack.iter().position(|entry| entry == &canonical) {
        let chain = include_chain(&stack[position..], &canonical);
        return Err(format!("Цикл include в шаблоне: {chain}"));
    }

    let source = std::fs::read_to_string(path)
        .map_err(|error| format!("Не удалось прочитать файл `{}`: {error}", path.display()))?;
    let nodes = light_fw_html::parse(&source)
        .map_err(|error| format!("Шаблон `{}`: {error}", path.display()))?;

    stack.push(canonical.clone());
    let base = path.parent().unwrap_or(Path::new("."));
    let origin = path.display().to_string();
    let mut resolved = resolve_nodes(nodes, base, &origin, stack)?;
    stack.pop();

    // Сам файл — зависимость (mtime для hot-reload).
    resolved.deps.push((path.to_path_buf(), file_mtime(path)));
    Ok(resolved)
}

/// Разбирает дерево узлов, разрешая `<include>` (вставка на месте), а также
/// `<style>` и `<link rel="stylesheet">` (выносятся в CSS-блоки).
///
/// `base_dir` — каталог файла, из которого взято дерево (для разрешения путей
/// include и `.css`). `origin` — путь к этому файлу (для origin `<style>`).
/// `stack` — цепочка читаемых файлов для обнаружения циклов.
pub(crate) fn resolve_nodes(
    nodes: Vec<Node>,
    base_dir: &Path,
    origin: &str,
    stack: &mut Vec<PathBuf>,
) -> Result<Resolved, String> {
    let mut resolved = Resolved {
        nodes: Vec::new(),
        blocks: Vec::new(),
        deps: Vec::new(),
    };
    for node in nodes {
        match node {
            Node::Text(_) => {
                resolved.nodes.push(node);
            }
            Node::Element(element) if element.name == "include" => {
                validate_include(&element.attrs)?;
                if !element.children.is_empty() {
                    return Err(
                        "<include> не может содержать вложенные элементы или текст".to_owned()
                    );
                }
                let src = element
                    .attrs
                    .iter()
                    .find(|attr| attr.name == "src")
                    .map(|attr| attr.value.clone())
                    .unwrap_or_default();
                let src = normalize_src(&src)?;
                let target = base_dir.join(&src);
                let included = resolve_file(&target, stack)?;
                resolved.nodes.extend(included.nodes);
                resolved.blocks.extend(included.blocks);
                resolved.deps.extend(included.deps);
            }
            Node::Element(element) if element.name == "style" => {
                if !element.attrs.is_empty() {
                    return Err("<style> не принимает атрибуты".to_owned());
                }
                let mut source = String::new();
                for child in &element.children {
                    match child {
                        Node::Text(segments) => {
                            for segment in segments {
                                match segment {
                                    Segment::Literal(text) => source.push_str(text),
                                    Segment::Path(_) => {
                                        return Err(
                                            "интерполяция {{ … }} в <style> не поддерживается"
                                                .to_owned(),
                                        );
                                    }
                                    Segment::Expression(_) => {
                                        return Err(
                                            "интерполяция {{ … }} в <style> не поддерживается"
                                                .to_owned(),
                                        );
                                    }
                                }
                            }
                        }
                        Node::Element(_) => {
                            return Err("<style> не может содержать элементы".to_owned());
                        }
                    }
                }
                resolved.blocks.push(CssBlock {
                    source,
                    origin: format!("{origin} (<style>)"),
                });
            }
            Node::Element(element) if element.name == "link" => {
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
                    rel.ok_or_else(|| "<link> требует атрибут rel=\"stylesheet\"".to_owned())?;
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
                let src = normalize_src(&href)?;
                let target = base_dir.join(&src);
                let source = std::fs::read_to_string(&target).map_err(|error| {
                    format!("Не удалось прочитать файл `{}`: {error}", target.display())
                })?;
                let mtime = file_mtime(&target);
                resolved.blocks.push(CssBlock {
                    source,
                    origin: target.display().to_string(),
                });
                resolved.deps.push((target, mtime));
            }
            Node::Element(element) => {
                let mut element = element;
                // Рекурсивный вызов возвращает и дерево, и CSS-блоки, и
                // зависимости — всё собираем: `<style>`/`<link>`, вложенные в
                // контейнер, обязаны попадать в stylesheet и в hot-reload.
                let child_resolved = resolve_nodes(element.children, base_dir, origin, stack)?;
                element.children = child_resolved.nodes;
                resolved.blocks.extend(child_resolved.blocks);
                resolved.deps.extend(child_resolved.deps);
                resolved.nodes.push(Node::Element(element));
            }
        }
    }
    Ok(resolved)
}

/// Нормализация пути include/`href`: путь должен быть относительным (не
/// начинаться с `/` и не содержать `:`); `\` заменяется на `/`.
fn normalize_src(value: &str) -> Result<String, String> {
    if value.starts_with('/') || value.contains(':') {
        return Err(format!(
            "Путь \"{value}\" должен быть относительным (от каталога пакета)"
        ));
    }
    Ok(value.replace('\\', "/"))
}

/// `<include>` обязан иметь ровно один атрибут `src`.
fn validate_include(attrs: &[Attr]) -> Result<(), String> {
    if attrs.iter().filter(|attr| attr.name == "src").count() > 1 {
        return Err("Атрибут src у <include> указан повторно".to_owned());
    }
    if !attrs.iter().any(|attr| attr.name == "src") {
        return Err("<include> требует атрибут src=\"путь/к/шаблону.html\"".to_owned());
    }
    Ok(())
}

/// Строит цепочку файлов для сообщения об ошибке цикла include.
fn include_chain(entries: &[PathBuf], canonical: &Path) -> String {
    let mut chain = String::new();
    for entry in entries {
        chain.push_str(&entry.display().to_string());
        chain.push_str(" → ");
    }
    chain.push_str(&canonical.display().to_string());
    chain
}

/// mtime файла как длительность с UNIX_EPOCH; `None`, если недоступен.
fn file_mtime(path: &Path) -> Option<Duration> {
    std::fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
}
