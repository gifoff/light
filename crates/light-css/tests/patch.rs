//! Интеграционные тесты `StylePatch` (публичный API).

use light_css::{
    AlignKind, CssValue, Declaration, EdgesPx, Length, OverflowKind, PositionKind, Property,
    StylePatch, WhiteSpaceKind, parse,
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
fn apply_flex_non_negative() {
    // Отрицательные и неконечные числа не записываются в patch.
    let mut patch = StylePatch::default();
    assert!(
        patch
            .apply(&decl(Property::FlexGrow, CssValue::Number(-1.0)))
            .is_err()
    );
    assert_eq!(patch.flex_grow, None);
    assert!(
        patch
            .apply(&decl(Property::FlexShrink, CssValue::Number(f32::NAN)))
            .is_err()
    );
    assert_eq!(patch.flex_shrink, None);
    // Валидное значение записывается.
    patch
        .apply(&decl(Property::FlexGrow, CssValue::Number(2.0)))
        .unwrap();
    assert_eq!(patch.flex_grow, Some(2.0));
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
    // `static`/`relative`/`flow` — flow-позиция, `fixed`/`sticky` — ошибка.
    patch
        .apply(&decl(
            Property::Position,
            CssValue::Ident("relative".into()),
        ))
        .unwrap();
    assert_eq!(patch.position, Some(PositionKind::Flow));
    patch
        .apply(&decl(Property::Position, CssValue::Ident("static".into())))
        .unwrap();
    assert_eq!(patch.position, Some(PositionKind::Flow));
    assert!(
        patch
            .apply(&decl(Property::Position, CssValue::Ident("fixed".into())))
            .is_err()
    );
    assert!(
        patch
            .apply(&decl(Property::Position, CssValue::Ident("sticky".into())))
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
fn apply_pointer_events() {
    let mut patch = StylePatch::default();
    patch
        .apply(&decl(
            Property::PointerEvents,
            CssValue::Ident("none".into()),
        ))
        .unwrap();
    assert_eq!(patch.pointer_events, Some(false));
    patch
        .apply(&decl(
            Property::PointerEvents,
            CssValue::Ident("auto".into()),
        ))
        .unwrap();
    assert_eq!(patch.pointer_events, Some(true));
    // `hidden`/`visible` — не значения pointer-events (только none/auto).
    assert!(
        patch
            .apply(&decl(
                Property::PointerEvents,
                CssValue::Ident("hidden".into())
            ))
            .is_err()
    );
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

#[test]
fn parse_apply_per_property() {
    // Полный цикл для каждого поддерживаемого свойства: parse → apply.
    let sheet = parse(
        "div { \
         width: 100px; \
         height: 50%; \
         min-width: 10px; \
         min-height: 5px; \
         max-width: 200px; \
         max-height: 200px; \
         flex-grow: 2.5; \
         flex-shrink: 0.5; \
         flex: 1 0 auto; \
         position: absolute; \
         top: 5px; \
         right: 10px; \
         bottom: 15px; \
         left: 20px; \
         overflow: hidden; \
         overflow-x: scroll; \
         overflow-y: auto; \
         white-space: nowrap; \
         justify-content: center; \
         align-items: end; \
         padding: 10px 20px 30px 40px; \
         margin: 0; \
         border-width: 2px; \
         border-color: #123456; \
         background: #112233; \
         background-color: #abcdef01; \
         color: #000 !important; \
         font-size: 16px; \
         z-index: -1; \
         pointer-events: none; \
    }",
    )
    .unwrap();
    let mut patch = StylePatch::default();
    for decl in &sheet.rules[0].declarations {
        patch.apply(decl).unwrap();
    }
    assert_eq!(patch.width, Some(Length::Px(100.0)));
    assert_eq!(patch.height, Some(Length::Percent(50.0)));
    assert_eq!(patch.min_width, Some(Length::Px(10.0)));
    assert_eq!(patch.min_height, Some(Length::Px(5.0)));
    assert_eq!(patch.max_width, Some(Length::Px(200.0)));
    assert_eq!(patch.max_height, Some(Length::Px(200.0)));
    assert_eq!(patch.flex_grow, Some(1.0));
    assert_eq!(patch.flex_shrink, Some(0.0));
    assert_eq!(patch.position, Some(PositionKind::Absolute));
    assert_eq!(patch.abs_top, Some(5.0));
    assert_eq!(patch.abs_right, Some(10.0));
    assert_eq!(patch.abs_bottom, Some(15.0));
    assert_eq!(patch.abs_left, Some(20.0));
    assert_eq!(patch.overflow_x, Some(OverflowKind::Scroll));
    assert_eq!(patch.overflow_y, Some(OverflowKind::Auto));
    assert_eq!(patch.white_space, Some(WhiteSpaceKind::Nowrap));
    assert_eq!(patch.justify_content, Some(AlignKind::Center));
    assert_eq!(patch.align_items, Some(AlignKind::End));
    assert_eq!(
        patch.padding,
        Some(EdgesPx {
            top: 10.0,
            right: 20.0,
            bottom: 30.0,
            left: 40.0
        })
    );
    assert_eq!(
        patch.margin,
        Some(EdgesPx {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0
        })
    );
    assert_eq!(patch.border_size, Some(2.0));
    assert_eq!(patch.border_color, Some(0x123456FF));
    // `background` и `background-color` пишут в одно поле — последняя
    // декларация выигрывает (`#abcdef01` переопределяет `#112233`).
    assert_eq!(patch.background, Some(0xABCD_EF01));
    assert_eq!(patch.font_color, Some(0xFF));
    assert_eq!(patch.font_size, Some(16.0));
    assert_eq!(patch.z, Some(-1));
    assert_eq!(patch.pointer_events, Some(false));
}
