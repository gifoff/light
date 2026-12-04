//! Собирает [`light_fw::vdom::Style`] элемента из атрибутов Light, применив
//! CSS-каскад (`<style>`/`<link rel="stylesheet">`) как промежуточный слой
//! приоритета: по умолчанию → CSS → инлайн-атрибуты.

use proc_macro2::{Span, TokenStream};
use quote::quote;

use super::attrs::{
    align_attr, flex_attr, offset_attr, optional_size_attr, overflow_attr, position_attr, size_attr,
};
use super::css::style_patch_token;
use super::parser::Generator;
use super::tokens::{
    color_attr, edges_attr, px_attr, required_attr, required_indicator_attr, white_space_attr,
};
use super::validation::attr_value;
use light_fw_html::Element;

/// Собирает [`light_fw::vdom::Style`] из атрибутов: `width`, `height` (px или %),
/// `position-x` (`left`/`center`/`right`), `position-y` (`top`/`center`/
/// `bottom`), `position-offset-x`/`position-offset-y` (px или %, в том числе
/// отрицательные; псевдонимы `left`/`top`), `padding`/`margin` и их
/// построчные варианты `padding-top`/`padding-right`/`padding-bottom`/
/// `padding-left` (аналогично `margin-*`), `font-size`,
/// `border-size` (px), `background`, `font-color`, `border-color` (цвет),
/// `flex-grow`/`flex-shrink` или сокращение `flex` (`1`, `1 0`),
/// `position` (`flow`/`absolute`), `overflow`/`overflow-x`/`overflow-y`
/// (`visible`/`hidden`/`auto`/`scroll`), `white-space` (`normal`/`nowrap`),
/// `pointer-events` (`auto`/`none`), `visible` (видимость).
///
/// Приоритет значений (от низшего к высшему): значения по умолчанию →
/// CSS-каскад (`<style>`/`<link rel="stylesheet">`) → инлайн-атрибуты Light.
/// Каскад применяется к базовому стилю через `StylePatch`, а атрибуты
/// записываются поверх него — поэтому Light-атрибуты выигрывают.
pub(super) fn style_token(
    generator: &Generator,
    element: &Element,
    default_font: Option<f32>,
    visible: TokenStream,
) -> syn::Result<TokenStream> {
    let base = match default_font {
        Some(v) => quote!(::light_fw::vdom::Style {
            font_size: ::std::option::Option::Some(#v),
            ..::core::default::Default::default()
        }),
        None => quote!(::light_fw::vdom::Style::default()),
    };
    let base = match generator.css_patch(element)? {
        Some(patch) => {
            let patch = style_patch_token(&patch);
            quote!(::light_fw::vdom::style_from_patch(#base, &#patch))
        }
        None => base,
    };

    let mut fields: Vec<TokenStream> = Vec::new();
    if has_style_attr(element, "width") {
        let width = size_attr(
            generator,
            element,
            "width",
            quote!(::light_fw::vdom::Size::Auto),
        )?;
        fields.push(quote!(width: #width));
    }
    if has_style_attr(element, "height") {
        let height = size_attr(
            generator,
            element,
            "height",
            quote!(::light_fw::vdom::Size::Auto),
        )?;
        fields.push(quote!(height: #height));
    }
    if has_style_attr(element, "min-width") {
        let min_width = optional_size_attr(generator, element, "min-width")?;
        fields.push(quote!(min_width: #min_width));
    }
    if has_style_attr(element, "min-height") {
        let min_height = optional_size_attr(generator, element, "min-height")?;
        fields.push(quote!(min_height: #min_height));
    }
    if has_style_attr(element, "max-width") {
        let max_width = optional_size_attr(generator, element, "max-width")?;
        fields.push(quote!(max_width: #max_width));
    }
    if has_style_attr(element, "max-height") {
        let max_height = optional_size_attr(generator, element, "max-height")?;
        fields.push(quote!(max_height: #max_height));
    }
    if has_style_attr(element, "flex-grow") || has_style_attr(element, "flex") {
        let flex_grow = flex_attr(generator, element, "flex-grow", 0)?;
        fields.push(quote!(flex_grow: #flex_grow));
    }
    if has_style_attr(element, "flex-shrink") || has_style_attr(element, "flex") {
        let flex_shrink = flex_attr(generator, element, "flex-shrink", 1)?;
        fields.push(quote!(flex_shrink: #flex_shrink));
    }
    if has_style_attr(element, "position") {
        let position = position_attr(generator, element)?;
        fields.push(quote!(position: #position));
    }
    if has_style_attr(element, "overflow")
        || has_style_attr(element, "overflow-x")
        || has_style_attr(element, "overflow-y")
    {
        let (overflow_x, overflow_y) = overflow_attr(generator, element)?;
        if has_style_attr(element, "overflow") || has_style_attr(element, "overflow-x") {
            fields.push(quote!(overflow_x: #overflow_x));
        }
        if has_style_attr(element, "overflow") || has_style_attr(element, "overflow-y") {
            fields.push(quote!(overflow_y: #overflow_y));
        }
    }
    if has_style_attr(element, "white-space") {
        let white_space = white_space_attr(generator, element)?;
        fields.push(quote!(white_space: #white_space));
    }
    if has_style_attr(element, "position-x") {
        let align_x = align_attr(
            generator,
            element,
            "position-x",
            "left",
            "right",
            quote!(::light_fw::vdom::parse_align_x),
            quote!(::light_fw::vdom::Align::Start),
        )?;
        fields.push(quote!(align_x: #align_x));
    }
    if has_style_attr(element, "position-y") {
        let align_y = align_attr(
            generator,
            element,
            "position-y",
            "top",
            "bottom",
            quote!(::light_fw::vdom::parse_align_y),
            quote!(::light_fw::vdom::Align::Start),
        )?;
        fields.push(quote!(align_y: #align_y));
    }
    if has_style_attr(element, "position-offset-x") {
        let offset_x = offset_attr(generator, element, "position-offset-x")?;
        fields.push(quote!(offset_x: #offset_x));
    }
    if has_style_attr(element, "position-offset-y") {
        let offset_y = offset_attr(generator, element, "position-offset-y")?;
        fields.push(quote!(offset_y: #offset_y));
    }
    if has_style_attr(element, "justify-content") {
        let justify_content = align_attr(
            generator,
            element,
            "justify-content",
            "start",
            "end",
            quote!(::light_fw::vdom::parse_justify),
            quote!(::light_fw::vdom::Align::Start),
        )?;
        fields.push(quote!(justify_content: #justify_content));
    }
    if has_style_attr(element, "align-items") {
        let align_items = align_attr(
            generator,
            element,
            "align-items",
            "start",
            "end",
            quote!(::light_fw::vdom::parse_align_items),
            quote!(::light_fw::vdom::Align::Start),
        )?;
        fields.push(quote!(align_items: #align_items));
    }
    if [
        "padding",
        "padding-top",
        "padding-right",
        "padding-bottom",
        "padding-left",
    ]
    .iter()
    .any(|name| has_style_attr(element, name))
    {
        let padding = edges_attr(generator, element, "padding")?;
        fields.push(quote!(padding: #padding));
    }
    if [
        "margin",
        "margin-top",
        "margin-right",
        "margin-bottom",
        "margin-left",
    ]
    .iter()
    .any(|name| has_style_attr(element, name))
    {
        let margin = edges_attr(generator, element, "margin")?;
        fields.push(quote!(margin: #margin));
    }
    // Абсолютные смещения (`top`/`right`/`bottom`/`left`): число в пикселях
    // или динамическая привязка. По умолчанию 0.0.
    if has_style_attr(element, "top") {
        let abs_top = px_attr(generator, element, "top")?.unwrap_or(quote!(0.0f32));
        fields.push(quote!(abs_top: #abs_top));
    }
    if has_style_attr(element, "right") {
        let abs_right = px_attr(generator, element, "right")?.unwrap_or(quote!(0.0f32));
        fields.push(quote!(abs_right: #abs_right));
    }
    if has_style_attr(element, "bottom") {
        let abs_bottom = px_attr(generator, element, "bottom")?.unwrap_or(quote!(0.0f32));
        fields.push(quote!(abs_bottom: #abs_bottom));
    }
    if has_style_attr(element, "left") {
        let abs_left = px_attr(generator, element, "left")?.unwrap_or(quote!(0.0f32));
        fields.push(quote!(abs_left: #abs_left));
    }
    if has_style_attr(element, "background") {
        let background = color_attr(generator, element, "background")?;
        fields.push(quote!(background: #background));
    }
    if has_style_attr(element, "font-color") {
        let font_color = color_attr(generator, element, "font-color")?;
        fields.push(quote!(font_color: #font_color));
    }
    if has_style_attr(element, "border-color") {
        let border_color = color_attr(generator, element, "border-color")?;
        fields.push(quote!(border_color: #border_color));
    }
    if has_style_attr(element, "font-size")
        && let Some(font_size) = px_attr(generator, element, "font-size")?
    {
        fields.push(quote!(font_size: ::std::option::Option::Some(#font_size)));
    }
    if has_style_attr(element, "border-size") {
        let border_size = px_attr(generator, element, "border-size")?.unwrap_or(quote!(0.0));
        fields.push(quote!(border_size: #border_size));
    }
    if has_style_attr(element, "z") {
        let z = generator.z_token(element)?;
        fields.push(quote!(z: #z));
    }
    // `pointer-events`: `auto`/`none` или динамическая привязка `:pointer-events`.
    if has_style_attr(element, "pointer-events") {
        let value = if let Some(path) = attr_value(&element.attrs, ":pointer-events") {
            let expr = generator.path_expr(path)?;
            quote!(::std::option::Option::Some(#expr))
        } else {
            match attr_value(&element.attrs, "pointer-events").map(str::trim) {
                None => quote!(::std::option::Option::None),
                Some("none") => quote!(::std::option::Option::Some(false)),
                Some("auto") => quote!(::std::option::Option::Some(true)),
                Some(other) => {
                    return Err(syn::Error::new(
                        Span::call_site(),
                        format!(
                            "недопустимое значение pointer-events=\"{other}\" у <{}>; ожидается \"auto\" или \"none\"",
                            element.name
                        ),
                    ));
                }
            }
        };
        fields.push(quote!(pointer_events: #value));
    }
    // Эти поля всегда выставляются: их значения не берутся из CSS-каскада.
    let required = required_attr(generator, element)?;
    let required_indicator = required_indicator_attr(generator, element)?;
    fields.push(quote!(visible: #visible));
    fields.push(quote!(required: #required));
    fields.push(quote!(required_indicator: #required_indicator));

    Ok(quote!(::light_fw::vdom::Style {
        #(#fields,)*
        ..#base
    }))
}

/// Есть ли у элемента стилирующий атрибут: статический `name` или
/// динамический `:name`.
fn has_style_attr(element: &Element, name: &str) -> bool {
    element
        .attrs
        .iter()
        .any(|attr| attr.name == name || attr.name.strip_prefix(':') == Some(name))
}
