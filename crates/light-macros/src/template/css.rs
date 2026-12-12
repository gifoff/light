//! Компиляционный каскад CSS: разбор `<style>` и `<link rel="stylesheet">`
//! в шаблонах и применение совпавших правил к стилям сгенерированных VDOM-узлов.
//!
//! Приоритет значений (от низшего к высшему): значения по умолчанию →
//! CSS-каскад → инлайн-атрибуты Light. Каскад применяется к базовому стилю
//! через [`StylePatch`]; атрибуты Light выигрывают, потому что они пишутся
//! поверх результата каскада (см. `style_token` в `attrs.rs`).

use proc_macro2::{Span, TokenStream};
use quote::quote;

use super::parser::Generator;
use light_css::{
    AlignKind, EdgesPx, ElementView, Length, OverflowKind, PositionKind, StylePatch, Stylesheet,
    WhiteSpaceKind, cascade,
};

/// CSS-блок: источник текста и его происхождение (для сообщений об ошибках).
#[derive(Debug, Clone)]
pub(super) struct CssBlock {
    /// Текст stylesheet.
    pub(super) source: String,
    /// Источник: `<style>` внутри шаблона или путь к внешнему `.css`.
    pub(super) origin: String,
}

/// Собирает все CSS-блоки в один stylesheet.
///
/// Каждый блок разбирается отдельно через [`light_css::parse`]. Ошибки разбора
/// объединяются в один `syn::Error` — каждая в формате
/// `"{origin}:{line}:{column}: {message}"` (`parse` возвращает все найденные
/// ошибки). Блоки объединяются через [`Stylesheet::append`], а `rule_origins`
/// содержит одну запись на каждое правило в порядке документа (индексировано
/// по `rule_order`, 0-based).
///
/// Возвращает `None`, если CSS-блоков нет вовсе; в противном случае —
/// `Some(stylesheet)` (даже если он пуст).
pub(super) fn build_stylesheet(
    blocks: &[CssBlock],
) -> syn::Result<(Option<Stylesheet>, Vec<String>)> {
    if blocks.is_empty() {
        return Ok((None, Vec::new()));
    }
    let mut stylesheet = Stylesheet { rules: Vec::new() };
    let mut rule_origins: Vec<String> = Vec::new();
    for block in blocks {
        match light_css::parse(&block.source) {
            Ok(sheet) => {
                // Запоминаем источник на каждое правило (в порядке документа).
                for _rule in &sheet.rules {
                    rule_origins.push(block.origin.clone());
                }
                stylesheet.append(sheet);
            }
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
                return Err(syn::Error::new(Span::call_site(), messages.join("\n")));
            }
        }
    }
    Ok((Some(stylesheet), rule_origins))
}

/// Статический элемент для матчинга селекторов: только тег, `id` и `class`.
#[derive(Debug, Clone)]
pub(super) struct StaticElement {
    /// Тег элемента.
    pub(super) tag: String,
    /// Атрибут `id` (только статический; если есть динамический `:id` — `None`).
    pub(super) id: Option<String>,
    /// Атрибут `class` (только статический; если есть динамический `:class` — `None`).
    pub(super) class: Option<String>,
}

impl StaticElement {
    /// Строит из HTML-элемента: учитываются только статические атрибуты
    /// `id`/`class`; если у элемента есть динамическая привязка `:id` или
    /// `:class`, соответствующее поле — `None` (элемент не матчится по
    /// этому селектору).
    pub(super) fn from_element(element: &light_fw_html::Element) -> Self {
        let has_dynamic = |name: &str| element.attrs.iter().any(|attr| attr.name == name);
        let id = if has_dynamic(":id") {
            None
        } else {
            element
                .attrs
                .iter()
                .find(|attr| attr.name == "id")
                .map(|attr| attr.value.clone())
        };
        let class = if has_dynamic(":class") {
            None
        } else {
            element
                .attrs
                .iter()
                .find(|attr| attr.name == "class")
                .map(|attr| attr.value.clone())
        };
        Self {
            tag: element.name.clone(),
            id,
            class,
        }
    }

    /// Взгляд на элемент для матчинга селекторов.
    pub(super) fn view(&self) -> ElementView<'_> {
        ElementView {
            tag: &self.tag,
            id: self.id.as_deref(),
            class: self.class.as_deref(),
        }
    }
}

impl Generator {
    /// Применяет CSS-каскад к элементу и возвращает [`StylePatch`] с совпавшими
    /// значениями.
    ///
    /// Возвращает `None`, если stylesheet не построен (CSS-блоков нет).
    /// В противном случае — `Some(patch)` (возможно, пустой). Ошибка
    /// применения декларации сообщается вместе с источником правила
    /// (`rule_origins[rule_order]`) и позицией из ошибки.
    pub(super) fn css_patch(
        &self,
        element: &light_fw_html::Element,
    ) -> syn::Result<Option<StylePatch>> {
        let Some(stylesheet) = &self.stylesheet else {
            return Ok(None);
        };
        let static_element = StaticElement::from_element(element);
        let view = static_element.view();
        let ancestors: Vec<ElementView<'_>> = self
            .ancestors
            .iter()
            .map(|ancestor| ancestor.view())
            .collect();
        let matched = cascade(stylesheet, &view, &ancestors);
        let mut patch = StylePatch::default();
        for item in matched {
            if let Err(err) = patch.apply(item.declaration) {
                let origin = &self.rule_origins[item.rule_order as usize];
                return Err(syn::Error::new(
                    Span::call_site(),
                    format!("{}:{}:{}: {}", origin, err.line, err.column, err.message),
                ));
            }
        }
        Ok(Some(patch))
    }
}

/// Генерирует токен [`StylePatch`] из значения: только непустые (`Some`)
/// поля плюс `..Default::default()`.
pub(super) fn style_patch_token(patch: &StylePatch) -> TokenStream {
    let mut fields: Vec<TokenStream> = Vec::new();
    if let Some(width) = &patch.width {
        let token = length_token(width);
        fields.push(quote!(width: ::std::option::Option::Some(#token)));
    }
    if let Some(height) = &patch.height {
        let token = length_token(height);
        fields.push(quote!(height: ::std::option::Option::Some(#token)));
    }
    if let Some(min_width) = &patch.min_width {
        let token = length_token(min_width);
        fields.push(quote!(min_width: ::std::option::Option::Some(#token)));
    }
    if let Some(min_height) = &patch.min_height {
        let token = length_token(min_height);
        fields.push(quote!(min_height: ::std::option::Option::Some(#token)));
    }
    if let Some(max_width) = &patch.max_width {
        let token = length_token(max_width);
        fields.push(quote!(max_width: ::std::option::Option::Some(#token)));
    }
    if let Some(max_height) = &patch.max_height {
        let token = length_token(max_height);
        fields.push(quote!(max_height: ::std::option::Option::Some(#token)));
    }
    if let Some(flex_grow) = &patch.flex_grow {
        fields.push(quote!(flex_grow: ::std::option::Option::Some(#flex_grow)));
    }
    if let Some(flex_shrink) = &patch.flex_shrink {
        fields.push(quote!(flex_shrink: ::std::option::Option::Some(#flex_shrink)));
    }
    if let Some(position) = &patch.position {
        let token = position_token(position);
        fields.push(quote!(position: ::std::option::Option::Some(#token)));
    }
    if let Some(overflow_x) = &patch.overflow_x {
        let token = overflow_token(overflow_x);
        fields.push(quote!(overflow_x: ::std::option::Option::Some(#token)));
    }
    if let Some(overflow_y) = &patch.overflow_y {
        let token = overflow_token(overflow_y);
        fields.push(quote!(overflow_y: ::std::option::Option::Some(#token)));
    }
    if let Some(white_space) = &patch.white_space {
        let token = white_space_token(white_space);
        fields.push(quote!(white_space: ::std::option::Option::Some(#token)));
    }
    if let Some(justify_content) = &patch.justify_content {
        let token = align_token(justify_content);
        fields.push(quote!(justify_content: ::std::option::Option::Some(#token)));
    }
    if let Some(align_items) = &patch.align_items {
        let token = align_token(align_items);
        fields.push(quote!(align_items: ::std::option::Option::Some(#token)));
    }
    if let Some(padding) = &patch.padding {
        let token = edges_token(padding);
        fields.push(quote!(padding: ::std::option::Option::Some(#token)));
    }
    if let Some(margin) = &patch.margin {
        let token = edges_token(margin);
        fields.push(quote!(margin: ::std::option::Option::Some(#token)));
    }
    if let Some(abs_top) = &patch.abs_top {
        fields.push(quote!(abs_top: ::std::option::Option::Some(#abs_top)));
    }
    if let Some(abs_right) = &patch.abs_right {
        fields.push(quote!(abs_right: ::std::option::Option::Some(#abs_right)));
    }
    if let Some(abs_bottom) = &patch.abs_bottom {
        fields.push(quote!(abs_bottom: ::std::option::Option::Some(#abs_bottom)));
    }
    if let Some(abs_left) = &patch.abs_left {
        fields.push(quote!(abs_left: ::std::option::Option::Some(#abs_left)));
    }
    if let Some(background) = &patch.background {
        fields.push(quote!(background: ::std::option::Option::Some(#background)));
    }
    if let Some(font_color) = &patch.font_color {
        fields.push(quote!(font_color: ::std::option::Option::Some(#font_color)));
    }
    if let Some(border_color) = &patch.border_color {
        fields.push(quote!(border_color: ::std::option::Option::Some(#border_color)));
    }
    if let Some(font_size) = &patch.font_size {
        fields.push(quote!(font_size: ::std::option::Option::Some(#font_size)));
    }
    if let Some(border_size) = &patch.border_size {
        fields.push(quote!(border_size: ::std::option::Option::Some(#border_size)));
    }
    if let Some(z) = &patch.z {
        fields.push(quote!(z: ::std::option::Option::Some(#z)));
    }
    if let Some(pointer_events) = &patch.pointer_events {
        fields.push(quote!(pointer_events: ::std::option::Option::Some(#pointer_events)));
    }
    quote!(::light_fw::vdom::css::StylePatch { #(#fields,)* ..::core::default::Default::default() })
}

/// Конвертирует [`Length`] в токен.
fn length_token(length: &Length) -> TokenStream {
    match length {
        Length::Px(value) => quote!(::light_fw::vdom::css::Length::Px(#value)),
        Length::Percent(percent) => quote!(::light_fw::vdom::css::Length::Percent(#percent)),
        Length::Auto => quote!(::light_fw::vdom::css::Length::Auto),
    }
}

/// Конвертирует [`EdgesPx`] в токен.
fn edges_token(edges: &EdgesPx) -> TokenStream {
    let top = edges.top;
    let right = edges.right;
    let bottom = edges.bottom;
    let left = edges.left;
    quote!(::light_fw::vdom::css::EdgesPx {
        top: #top,
        right: #right,
        bottom: #bottom,
        left: #left,
    })
}

/// Конвертирует [`PositionKind`] в токен.
fn position_token(position: &PositionKind) -> TokenStream {
    match position {
        PositionKind::Flow => quote!(::light_fw::vdom::css::PositionKind::Flow),
        PositionKind::Absolute => quote!(::light_fw::vdom::css::PositionKind::Absolute),
    }
}

/// Конвертирует [`OverflowKind`] в токен.
fn overflow_token(overflow: &OverflowKind) -> TokenStream {
    match overflow {
        OverflowKind::Visible => quote!(::light_fw::vdom::css::OverflowKind::Visible),
        OverflowKind::Hidden => quote!(::light_fw::vdom::css::OverflowKind::Hidden),
        OverflowKind::Auto => quote!(::light_fw::vdom::css::OverflowKind::Auto),
        OverflowKind::Scroll => quote!(::light_fw::vdom::css::OverflowKind::Scroll),
    }
}

/// Конвертирует [`WhiteSpaceKind`] в токен.
fn white_space_token(white_space: &WhiteSpaceKind) -> TokenStream {
    match white_space {
        WhiteSpaceKind::Normal => quote!(::light_fw::vdom::css::WhiteSpaceKind::Normal),
        WhiteSpaceKind::Nowrap => quote!(::light_fw::vdom::css::WhiteSpaceKind::Nowrap),
    }
}

/// Конвертирует [`AlignKind`] в токен.
fn align_token(align: &AlignKind) -> TokenStream {
    match align {
        AlignKind::Start => quote!(::light_fw::vdom::css::AlignKind::Start),
        AlignKind::Center => quote!(::light_fw::vdom::css::AlignKind::Center),
        AlignKind::End => quote!(::light_fw::vdom::css::AlignKind::End),
    }
}
