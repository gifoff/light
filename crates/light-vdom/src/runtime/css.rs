//! CSS-каскад в runtime-шаблонах (0.22.0): сбор `<style>` и
//! `<link rel="stylesheet">` из дерева HTML-шаблона в единый
//! [`light_css::Stylesheet`].
//!
//! Семантика зеркалит compile-time макрос (`resolve_node` в `light-macros`):
//! `<style>` принимает только текстовые литералы, `<link>` — только атрибуты
//! `rel="stylesheet"` и `href` (относительно каталога шаблона).
//!
//! Сам сбор блоков из дерева (включая разрешение `<include>` и hot-reload
//! зависимостей) — в модуле [`super::include`]; здесь только построение
//! stylesheet из уже собранных блоков.

use light_css::{ElementView, Stylesheet, parse};

/// CSS-блок: источник текста и его происхождение (для сообщений об ошибках).
#[derive(Debug, Clone)]
pub(crate) struct CssBlock {
    /// Текст stylesheet.
    pub(crate) source: String,
    /// Источник: `<style>` внутри шаблона или путь к внешнему `.css`.
    pub(crate) origin: String,
}

/// Строит единый stylesheet из готовых CSS-блоков.
///
/// Каждый блок разбирается отдельно через [`light_css::parse`]; ошибки
/// разбора объединяются в одну строку — каждая в формате
/// `"{origin}:{line}:{column}: {message}"`. Блоки объединяются через
/// [`Stylesheet::append`].
///
/// Возвращает `Ok(None)`, если CSS-блоков нет вовсе; иначе —
/// `Ok(Some(stylesheet))`. При ошибке разбора любого блока — `Err` с
/// объединёнными сообщениями.
pub(crate) fn build_stylesheet(blocks: &[CssBlock]) -> Result<Option<Stylesheet>, String> {
    if blocks.is_empty() {
        return Ok(None);
    }
    let mut stylesheet = Stylesheet { rules: Vec::new() };
    for block in blocks {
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
