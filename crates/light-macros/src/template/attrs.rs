//! Р РµР°Р»РёР·Р°С†РёСЏ Р°С‚СЂРёР±СѓС‚Р° `#[template]`: С‡С‚РµРЅРёРµ HTML-С„Р°Р№Р»Р° Рё СЂР°Р·СЂРµС€РµРЅРёРµ
//! `<include>` РЅР° СЌС‚Р°РїРµ Р С”Р С•Р СР С—Р С‘Р В»РЎРЏРЎвЂ Р С‘Р С‘, РіРµРЅРµСЂР°С†РёСЏ СЂРµР°Р»РёР·Р°С†РёРё `Component`.

use proc_macro2::{Span, TokenStream};
use quote::quote;

use super::css::style_patch_token;
use super::parser::Generator;
use super::tokens::{
    color_attr, edges_attr, px_attr, required_attr, required_indicator_attr, white_space_attr,
};
use super::validation::attr_value;
use light_fw_html::Element;

pub(super) fn escape_format(literal: &str) -> String {
    literal.replace('{', "{{").replace('}', "}}")
}

/// Разбирает атрибут размера (`width`/`height`): число в пикселях
/// (`120`, `120px`) или проценты от родителя (`50%`).
pub(super) fn parse_size_attr(element: &Element, name: &str) -> syn::Result<Option<TokenStream>> {
    let Some(value) = attr_value(&element.attrs, name) else {
        return Ok(None);
    };
    let value = value.trim();
    let invalid = || {
        syn::Error::new(
            Span::call_site(),
            format!(
                "invalid {name}=\"{value}\" on <{}>: expected pixels (120) or percent (50%)",
                element.name
            ),
        )
    };
    let token = if let Some(percent) = value.strip_suffix('%') {
        let number: f32 = percent.trim().parse().map_err(|_| invalid())?;
        quote!(::light_fw::vdom::Size::Percent(#number))
    } else {
        let number = value.strip_suffix("px").unwrap_or(value).trim();
        let number: f32 = number.parse().map_err(|_| invalid())?;
        quote!(::light_fw::vdom::Size::Px(#number))
    };
    Ok(Some(token))
}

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
/// `visible` (видимость).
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

/// Разбирает `flex-grow`/`flex-shrink`, поддерживая сокращение `flex`
/// (`1`, `1 0`, `1 0 0`). В сокращении grow — первый компонент, shrink —
/// второй (по умолчанию `1`, как в CSS).
pub(super) fn flex_attr(
    generator: &Generator,
    element: &Element,
    name: &str,
    shorthand_part: usize,
) -> syn::Result<TokenStream> {
    if let Some(value) = dynamic_value(generator, element, name)? {
        return Ok(quote!(::light_fw::vdom::parse_px(&#value)));
    }
    if let Some(value) = attr_value(&element.attrs, name) {
        let number = parse_flex_number(element, name, value)?;
        return Ok(quote!(#number));
    }
    let Some(shorthand) = attr_value(&element.attrs, "flex") else {
        return Ok(if shorthand_part == 0 {
            quote!(0.0)
        } else {
            quote!(1.0)
        });
    };
    let value = shorthand
        .split_whitespace()
        .nth(shorthand_part)
        .unwrap_or("1");
    let number = parse_flex_number(element, "flex", value)?;
    Ok(quote!(#number))
}

/// Число для `flex-*`: без единиц, отрицательные значения не допускаются.
pub(super) fn parse_flex_number(element: &Element, name: &str, value: &str) -> syn::Result<f32> {
    let parsed = value.trim().parse::<f32>().map_err(|_| {
        syn::Error::new(
            Span::call_site(),
            format!(
                "invalid {name}=\"{value}\" on <{}>: expected a non-negative number",
                element.name
            ),
        )
    })?;
    if !parsed.is_finite() || parsed < 0.0 {
        return Err(syn::Error::new(
            Span::call_site(),
            format!(
                "invalid {name}=\"{value}\" on <{}>: expected a non-negative number",
                element.name
            ),
        ));
    }
    Ok(parsed)
}

/// Необязательный размер (`min-width`/`max-width` и т. п.) как `Option<Size>`.
pub(super) fn optional_size_token(element: &Element, name: &str) -> syn::Result<TokenStream> {
    Ok(match parse_size_attr(element, name)? {
        Some(token) => quote!(::std::option::Option::Some(#token)),
        None => quote!(::std::option::Option::None),
    })
}

/// Разбирает атрибут выравнивания (`position-x`/`position-y`).
pub(super) fn align_token(
    element: &Element,
    name: &str,
    start: &str,
    end: &str,
    default: TokenStream,
) -> syn::Result<TokenStream> {
    let Some(value) = attr_value(&element.attrs, name) else {
        return Ok(default);
    };
    let token = match value.trim() {
        value if value == start => quote!(::light_fw::vdom::Align::Start),
        "center" => quote!(::light_fw::vdom::Align::Center),
        value if value == end => quote!(::light_fw::vdom::Align::End),
        other => {
            return Err(syn::Error::new(
                Span::call_site(),
                format!(
                    "invalid {name}=\"{other}\" on <{}>: expected \"{start}\", \"center\" or \"{end}\"",
                    element.name
                ),
            ));
        }
    };
    Ok(token)
}

/// Разбирает атрибут смещения (`position-offset-x`/`position-offset-y`).
///
/// Допускает пиксели (`-8`, `12px`) и проценты (`10%`, в том числе со знаком).
pub(super) fn offset_token(element: &Element, name: &str) -> syn::Result<TokenStream> {
    let Some(value) = attr_value(&element.attrs, name) else {
        return Ok(quote!(::light_fw::vdom::Offset::Px(0.0)));
    };
    let value = value.trim();
    let invalid = || {
        syn::Error::new(
            Span::call_site(),
            format!(
                "invalid {name}=\"{value}\" on <{}>: expected pixels (-8, 12px) or percent (10%)",
                element.name
            ),
        )
    };
    let token = if let Some(percent) = value.strip_suffix('%') {
        let number: f32 = percent.trim().parse().map_err(|_| invalid())?;
        quote!(::light_fw::vdom::Offset::Percent(#number))
    } else {
        let number = value.strip_suffix("px").unwrap_or(value).trim();
        let number: f32 = number.parse().map_err(|_| invalid())?;
        quote!(::light_fw::vdom::Offset::Px(#number))
    };
    Ok(token)
}

/// Значение динамической привязки `:name="путь"` как `String`.
///
/// Возвращает `None`, если динамическая привязка не задана. Статический атрибут
/// `name` при этом игнорируется — динамическое значение имеет приоритет.
pub(super) fn dynamic_value(
    generator: &Generator,
    element: &Element,
    name: &str,
) -> syn::Result<Option<TokenStream>> {
    let Some(path) = attr_value(&element.attrs, &format!(":{name}")) else {
        return Ok(None);
    };
    let expr = generator.path_expr(path)?;
    Ok(Some(quote!(
        ::std::string::ToString::to_string(&(#expr))
    )))
}

/// Атрибут размера (`width`/`height`): динамический `:name="путь"` или
/// статический `name` с значением по умолчанию.
pub(super) fn size_attr(
    generator: &Generator,
    element: &Element,
    name: &str,
    default: TokenStream,
) -> syn::Result<TokenStream> {
    if let Some(value) = dynamic_value(generator, element, name)? {
        return Ok(quote!(::light_fw::vdom::parse_size_or_auto(&#value)));
    }
    Ok(parse_size_attr(element, name)?.unwrap_or(default))
}

/// Необязательный размер (`min-width`/`max-width` и т. п.) как
/// `Option<::light_fw::vdom::Size>` с учётом динамической привязки.
pub(super) fn optional_size_attr(
    generator: &Generator,
    element: &Element,
    name: &str,
) -> syn::Result<TokenStream> {
    if let Some(value) = dynamic_value(generator, element, name)? {
        return Ok(quote!(::std::option::Option::Some(
            ::light_fw::vdom::parse_size_or_auto(&#value)
        )));
    }
    optional_size_token(element, name)
}

/// Атрибут выравнивания (`position-x`, `justify-content`, …): динамический
/// `:name="путь"` (через `parse`) или статический `name` с значениями
/// `start`/`end`.
pub(super) fn align_attr(
    generator: &Generator,
    element: &Element,
    name: &str,
    start: &str,
    end: &str,
    parse: TokenStream,
    default: TokenStream,
) -> syn::Result<TokenStream> {
    if let Some(value) = dynamic_value(generator, element, name)? {
        return Ok(quote!(#parse(&#value)));
    }
    align_token(element, name, start, end, default)
}

/// Атрибут смещения (`position-offset-x`/`position-offset-y`): динамический
/// `:name="путь"` или статический `name`.
pub(super) fn offset_attr(
    generator: &Generator,
    element: &Element,
    name: &str,
) -> syn::Result<TokenStream> {
    if let Some(value) = dynamic_value(generator, element, name)? {
        return Ok(quote!(::light_fw::vdom::parse_offset(&#value)));
    }
    offset_token(element, name)
}

/// Участие в потоке (`position`): `flow`/`static`/`relative` или `absolute`.
pub(super) fn position_attr(generator: &Generator, element: &Element) -> syn::Result<TokenStream> {
    if let Some(value) = dynamic_value(generator, element, "position")? {
        return Ok(quote!(::light_fw::vdom::parse_position(&#value)));
    }
    Ok(match attr_value(&element.attrs, "position") {
        Some(value) => quote!(::light_fw::vdom::parse_position(#value)),
        None => quote!(::light_fw::vdom::Position::Flow),
    })
}

/// Переполнение (`overflow`, `overflow-x`, `overflow-y`): `overflow` задаёт
/// значение для обеих осей, `overflow-x`/`overflow-y` переопределяют ось.
pub(super) fn overflow_attr(
    generator: &Generator,
    element: &Element,
) -> syn::Result<(TokenStream, TokenStream)> {
    let base = if let Some(value) = dynamic_value(generator, element, "overflow")? {
        quote!(::light_fw::vdom::parse_overflow(&#value))
    } else {
        match attr_value(&element.attrs, "overflow") {
            Some(value) => quote!(::light_fw::vdom::parse_overflow(#value)),
            None => quote!(::light_fw::vdom::Overflow::Visible),
        }
    };
    let axis = |name: &str| -> syn::Result<TokenStream> {
        if let Some(value) = dynamic_value(generator, element, name)? {
            return Ok(quote!(::light_fw::vdom::parse_overflow(&#value)));
        }
        Ok(match attr_value(&element.attrs, name) {
            Some(value) => quote!(::light_fw::vdom::parse_overflow(#value)),
            None => base.clone(),
        })
    };
    Ok((axis("overflow-x")?, axis("overflow-y")?))
}
