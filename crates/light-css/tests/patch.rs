//! Интеграционные тесты `StylePatch` (публичный API).

use light_css::{
    AlignKind, CssValue, Declaration, EdgesPx, Length, OverflowKind, PositionKind, Property,
    StylePatch, WhiteSpaceKind,
};

fn decl(property: Property, value: CssValue) -> Declaration {
    Declaration {
        property,
        value,
        important: false,
    }
}

#[test]
fn apply_length() {
    let mut patch = StylePatch::default();
    patch
        .apply(&decl(Property::Width, CssValue::Length(Length::Px(100.0))))
        .unwrap();
    assert_eq!(patch.width, Some(Length::Px(100.0)));
    assert_eq!(patch.height, None);
}

#[test]
fn apply_padding_expansion() {
    let mut patch = StylePatch::default();
    patch
        .apply(&decl(Property::Padding, CssValue::Ident("10px".into())))
        .unwrap();
    assert_eq!(patch.padding, Some(EdgesPx::all(10.0)));

    let mut patch = StylePatch::default();
    patch
        .apply(&decl(
            Property::Padding,
            CssValue::Ident("10px 20px".into()),
        ))
        .unwrap();
    assert_eq!(
        patch.padding,
        Some(EdgesPx {
            top: 10.0,
            right: 20.0,
            bottom: 10.0,
            left: 20.0
        })
    );

    let mut patch = StylePatch::default();
    patch
        .apply(&decl(
            Property::Padding,
            CssValue::Ident("10px 20px 30px".into()),
        ))
        .unwrap();
    assert_eq!(
        patch.padding,
        Some(EdgesPx {
            top: 10.0,
            right: 20.0,
            bottom: 30.0,
            left: 20.0
        })
    );

    let mut patch = StylePatch::default();
    patch
        .apply(&decl(
            Property::Padding,
            CssValue::Ident("10px 20px 30px 40px".into()),
        ))
        .unwrap();
    assert_eq!(
        patch.padding,
        Some(EdgesPx {
            top: 10.0,
            right: 20.0,
            bottom: 30.0,
            left: 40.0
        })
    );
}

#[test]
fn apply_margin_expansion() {
    let mut patch = StylePatch::default();
    patch
        .apply(&decl(Property::Margin, CssValue::Ident("5px".into())))
        .unwrap();
    assert_eq!(patch.margin, Some(EdgesPx::all(5.0)));
}

#[test]
fn apply_flex_grow_shrink() {
    let mut patch = StylePatch::default();
    patch
        .apply(&decl(Property::FlexGrow, CssValue::Number(2.5)))
        .unwrap();
    patch
        .apply(&decl(Property::FlexShrink, CssValue::Number(0.0)))
        .unwrap();
    assert_eq!(patch.flex_grow, Some(2.5));
    assert_eq!(patch.flex_shrink, Some(0.0));
}

#[test]
fn apply_position() {
    let mut patch = StylePatch::default();
    patch
        .apply(&decl(
            Property::Position,
            CssValue::Ident("absolute".into()),
        ))
        .unwrap();
    assert_eq!(patch.position, Some(PositionKind::Absolute));
    assert!(
        patch
            .apply(&decl(
                Property::Position,
                CssValue::Ident("relative".into())
            ))
            .is_err()
    );
}

#[test]
fn apply_overflow() {
    let mut patch = StylePatch::default();
    patch
        .apply(&decl(Property::Overflow, CssValue::Ident("auto".into())))
        .unwrap();
    assert_eq!(patch.overflow_x, Some(OverflowKind::Auto));
    assert_eq!(patch.overflow_y, Some(OverflowKind::Auto));

    let mut patch = StylePatch::default();
    patch
        .apply(&decl(Property::OverflowX, CssValue::Ident("scroll".into())))
        .unwrap();
    assert_eq!(patch.overflow_x, Some(OverflowKind::Scroll));
    assert_eq!(patch.overflow_y, None);
}

#[test]
fn apply_colors() {
    let mut patch = StylePatch::default();
    patch
        .apply(&decl(Property::Color, CssValue::Color(0x112233FF)))
        .unwrap();
    assert_eq!(patch.font_color, Some(0x112233FF));
    patch
        .apply(&decl(Property::Background, CssValue::Color(0xAABBCCDD)))
        .unwrap();
    assert_eq!(patch.background, Some(0xAABBCCDD));
    patch
        .apply(&decl(Property::BorderColor, CssValue::Color(0x111111FF)))
        .unwrap();
    assert_eq!(patch.border_color, Some(0x111111FF));
}

#[test]
fn apply_z_index() {
    let mut patch = StylePatch::default();
    patch
        .apply(&decl(Property::ZIndex, CssValue::Integer(-1)))
        .unwrap();
    assert_eq!(patch.z, Some(-1));
}

#[test]
fn apply_visibility_and_pointer_events() {
    let mut patch = StylePatch::default();
    patch
        .apply(&decl(
            Property::Visibility,
            CssValue::Ident("visible".into()),
        ))
        .unwrap();
    assert_eq!(patch.visible, Some(true));
    patch
        .apply(&decl(
            Property::PointerEvents,
            CssValue::Ident("hidden".into()),
        ))
        .unwrap();
    assert_eq!(patch.pointer_events, Some(false));
}

#[test]
fn apply_white_space_and_align() {
    let mut patch = StylePatch::default();
    patch
        .apply(&decl(
            Property::WhiteSpace,
            CssValue::Ident("nowrap".into()),
        ))
        .unwrap();
    assert_eq!(patch.white_space, Some(WhiteSpaceKind::Nowrap));
    patch
        .apply(&decl(
            Property::JustifyContent,
            CssValue::Ident("center".into()),
        ))
        .unwrap();
    assert_eq!(patch.justify_content, Some(AlignKind::Center));
    patch
        .apply(&decl(Property::AlignItems, CssValue::Ident("end".into())))
        .unwrap();
    assert_eq!(patch.align_items, Some(AlignKind::End));
}

#[test]
fn apply_font_size_and_border() {
    let mut patch = StylePatch::default();
    patch
        .apply(&decl(
            Property::FontSize,
            CssValue::Length(Length::Px(16.0)),
        ))
        .unwrap();
    assert_eq!(patch.font_size, Some(16.0));
    patch
        .apply(&decl(
            Property::BorderWidth,
            CssValue::Length(Length::Px(2.0)),
        ))
        .unwrap();
    assert_eq!(patch.border_size, Some(2.0));
}

#[test]
fn apply_abs_position() {
    let mut patch = StylePatch::default();
    patch
        .apply(&decl(Property::Top, CssValue::Length(Length::Px(5.0))))
        .unwrap();
    assert_eq!(patch.abs_top, Some(5.0));
    assert_eq!(patch.abs_left, None);
}

#[test]
fn apply_invalid_value() {
    let mut patch = StylePatch::default();
    // width ожидает Length, но получает Number.
    assert!(
        patch
            .apply(&decl(Property::Width, CssValue::Number(5.0)))
            .is_err()
    );
    // padding получает не-Ident.
    assert!(
        patch
            .apply(&decl(Property::Padding, CssValue::Length(Length::Px(10.0))))
            .is_err()
    );
    // font-size получает %.
    assert!(
        patch
            .apply(&decl(
                Property::FontSize,
                CssValue::Length(Length::Percent(50.0))
            ))
            .is_err()
    );
}

#[test]
fn apply_last_wins() {
    let mut patch = StylePatch::default();
    patch
        .apply(&decl(Property::Width, CssValue::Length(Length::Px(100.0))))
        .unwrap();
    patch
        .apply(&decl(Property::Width, CssValue::Length(Length::Px(200.0))))
        .unwrap();
    assert_eq!(patch.width, Some(Length::Px(200.0)));
}

#[test]
fn apply_padding_side_merges() {
    let mut patch = StylePatch::default();
    patch
        .apply(&decl(Property::Padding, CssValue::Ident("10px".into())))
        .unwrap();
    patch
        .apply(&decl(
            Property::PaddingTop,
            CssValue::Length(Length::Px(5.0)),
        ))
        .unwrap();
    assert_eq!(
        patch.padding,
        Some(EdgesPx {
            top: 5.0,
            right: 10.0,
            bottom: 10.0,
            left: 10.0
        })
    );
}

#[test]
fn apply_flex_ignores_basis() {
    let mut patch = StylePatch::default();
    patch
        .apply(&decl(Property::Flex, CssValue::Ident("1 0 10px".into())))
        .unwrap();
    assert_eq!(patch.flex_grow, Some(1.0));
    assert_eq!(patch.flex_shrink, Some(0.0));
}

#[test]
fn apply_errors_neutral_position() {
    let mut patch = StylePatch::default();
    let err = patch
        .apply(&decl(Property::Width, CssValue::Number(5.0)))
        .unwrap_err();
    assert_eq!(err.line, 0);
    assert_eq!(err.column, 0);
}
