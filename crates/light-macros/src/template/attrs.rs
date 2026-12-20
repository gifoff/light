//! Р РµР°Р»РёР·Р°С†РёСЏ Р°С‚СЂРёР±СѓС‚Р° `#[template]`: С‡С‚РµРЅРёРµ HTML-С„Р°Р№Р»Р° Рё СЂР°Р·СЂРµС€РµРЅРёРµ
//! `<include>` РЅР° СЌС‚Р°РїРµ Р С”Р С•Р СР С—Р С‘Р В»РЎРЏРЎвЂ Р С‘Р С‘, РіРµРЅРµСЂР°С†РёСЏ СЂРµР°Р»РёР·Р°С†РёРё `Component`.

use proc_macro2::{Span, TokenStream};
use quote::quote;

use super::expressions::compile_expression;
use super::parser::Generator;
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
    let expr = compile_expression(generator, path, None)?;
    match expr {
        Some(expr) => Ok(Some(quote!(
            ::std::string::ToString::to_string(&(#expr))
        ))),
        // `null` → динамическая привязка не заданна: используется статическое
        // значение или дефолт.
        None => Ok(None),
    }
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
