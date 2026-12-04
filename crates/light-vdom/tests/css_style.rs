//! Тесты применения CSS-патча к VDOM-стилю (`Style::apply_css_patch`).

use light_css::{
    AlignKind, EdgesPx, Length, OverflowKind, PositionKind, StylePatch, WhiteSpaceKind,
};
use light_vdom::vdom::{
    Align, Edges, Offset, Overflow, Position, RequiredIndicator, Size, Style, WhiteSpace,
    style_from_patch,
};

/// База со всеми не-дефолтными полями.
fn full_style() -> Style {
    Style {
        width: Size::Px(100.0),
        height: Size::Percent(50.0),
        min_width: Some(Size::Px(10.0)),
        min_height: Some(Size::Auto),
        max_width: Some(Size::Percent(80.0)),
        max_height: Some(Size::Px(200.0)),
        flex_grow: 2.0,
        flex_shrink: 0.5,
        position: Position::Absolute,
        overflow_x: Overflow::Hidden,
        overflow_y: Overflow::Scroll,
        white_space: Some(WhiteSpace::Nowrap),
        align_x: Align::Center,
        align_y: Align::End,
        offset_x: Offset::Px(5.0),
        offset_y: Offset::Percent(10.0),
        justify_content: Align::End,
        align_items: Align::Center,
        padding: Edges {
            top: 1.0,
            right: 2.0,
            bottom: 3.0,
            left: 4.0,
        },
        margin: Edges {
            top: 5.0,
            right: 6.0,
            bottom: 7.0,
            left: 8.0,
        },
        abs_top: 1.0,
        abs_right: 2.0,
        abs_bottom: 3.0,
        abs_left: 4.0,
        background: Some(0x112233FF),
        font_color: Some(0x445566FF),
        font_size: Some(12.0),
        border_color: Some(0x778899FF),
        border_size: 1.5,
        visible: false,
        required: true,
        invalid: true,
        required_indicator: RequiredIndicator::Accent(0xFF0000FF),
        z: 7,
        pointer_events: Some(false),
    }
}

#[test]
fn empty_patch_keeps_base() {
    let base = full_style();
    let mut style = base;
    style.apply_css_patch(&StylePatch::default());
    assert_eq!(style, base);
}

#[test]
fn length_mapping() {
    let mut style = Style::default();
    let patch = StylePatch {
        width: Some(Length::Px(100.0)),
        height: Some(Length::Percent(50.0)),
        min_width: Some(Length::Auto),
        min_height: Some(Length::Px(10.0)),
        max_width: Some(Length::Percent(80.0)),
        max_height: Some(Length::Auto),
        ..Default::default()
    };
    style.apply_css_patch(&patch);
    assert_eq!(style.width, Size::Px(100.0));
    assert_eq!(style.height, Size::Percent(50.0));
    assert_eq!(style.min_width, Some(Size::Auto));
    assert_eq!(style.min_height, Some(Size::Px(10.0)));
    assert_eq!(style.max_width, Some(Size::Percent(80.0)));
    assert_eq!(style.max_height, Some(Size::Auto));
}

#[test]
fn edges_mapping() {
    let mut style = Style::default();
    let patch = StylePatch {
        padding: Some(EdgesPx {
            top: 1.0,
            right: 2.0,
            bottom: 3.0,
            left: 4.0,
        }),
        margin: Some(EdgesPx {
            top: 5.0,
            right: 6.0,
            bottom: 7.0,
            left: 8.0,
        }),
        ..Default::default()
    };
    style.apply_css_patch(&patch);
    assert_eq!(
        style.padding,
        Edges {
            top: 1.0,
            right: 2.0,
            bottom: 3.0,
            left: 4.0,
        }
    );
    assert_eq!(
        style.margin,
        Edges {
            top: 5.0,
            right: 6.0,
            bottom: 7.0,
            left: 8.0,
        }
    );
}

#[test]
fn enum_mapping() {
    let mut style = Style::default();
    let patch = StylePatch {
        position: Some(PositionKind::Absolute),
        overflow_x: Some(OverflowKind::Hidden),
        overflow_y: Some(OverflowKind::Auto),
        white_space: Some(WhiteSpaceKind::Nowrap),
        justify_content: Some(AlignKind::Center),
        align_items: Some(AlignKind::End),
        ..Default::default()
    };
    style.apply_css_patch(&patch);
    assert_eq!(style.position, Position::Absolute);
    assert_eq!(style.overflow_x, Overflow::Hidden);
    assert_eq!(style.overflow_y, Overflow::Auto);
    assert_eq!(style.white_space, Some(WhiteSpace::Nowrap));
    assert_eq!(style.justify_content, Align::Center);
    assert_eq!(style.align_items, Align::End);
}

#[test]
fn numbers_and_colors() {
    let mut style = Style::default();
    let patch = StylePatch {
        abs_top: Some(1.0),
        abs_right: Some(2.0),
        abs_bottom: Some(3.0),
        abs_left: Some(4.0),
        flex_grow: Some(2.0),
        flex_shrink: Some(0.5),
        background: Some(0x112233FF),
        font_color: Some(0x445566FF),
        border_color: Some(0x778899FF),
        font_size: Some(12.0),
        border_size: Some(1.5),
        z: Some(7),
        pointer_events: Some(false),
        ..Default::default()
    };
    style.apply_css_patch(&patch);
    assert_eq!(style.abs_top, 1.0);
    assert_eq!(style.abs_right, 2.0);
    assert_eq!(style.abs_bottom, 3.0);
    assert_eq!(style.abs_left, 4.0);
    assert_eq!(style.flex_grow, 2.0);
    assert_eq!(style.flex_shrink, 0.5);
    assert_eq!(style.background, Some(0x112233FF));
    assert_eq!(style.font_color, Some(0x445566FF));
    assert_eq!(style.border_color, Some(0x778899FF));
    assert_eq!(style.font_size, Some(12.0));
    assert_eq!(style.border_size, 1.5);
    assert_eq!(style.z, 7);
    assert_eq!(style.pointer_events, Some(false));
}

#[test]
fn pointer_events_none_does_not_override() {
    let mut style = Style {
        pointer_events: Some(true),
        ..Default::default()
    };
    // Пустой патч (`None`) сохраняет исходное значение.
    style.apply_css_patch(&StylePatch::default());
    assert_eq!(style.pointer_events, Some(true));
    // Явное `Some(false)` в патче переопределяет.
    style.apply_css_patch(&StylePatch {
        pointer_events: Some(false),
        ..Default::default()
    });
    assert_eq!(style.pointer_events, Some(false));
}

#[test]
fn style_from_patch_equals_apply() {
    let base = Style {
        width: Size::Px(100.0),
        position: Position::Flow,
        pointer_events: Some(true),
        ..Default::default()
    };
    let patch = StylePatch {
        width: Some(Length::Percent(50.0)),
        position: Some(PositionKind::Absolute),
        pointer_events: Some(false),
        ..Default::default()
    };
    let mut via_apply = base;
    via_apply.apply_css_patch(&patch);
    assert_eq!(style_from_patch(base, &patch), via_apply);
}
