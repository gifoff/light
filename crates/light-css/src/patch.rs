//! `StylePatch` — плоское подмножество `Style` (без зависимости от vdom).
//!
//! Patch накапливает значения из деклараций CSS; последняя декларация
//! выигрывает (`last declaration wins`). Ошибки `apply` не имеют позиции
//! в исходном CSS, поэтому используют нейтральную позицию (0, 0).

use crate::ast::*;
use crate::error::CssError;
use crate::patch_helpers::{
    set_align, set_bool, set_color, set_int, set_length, set_number, set_px,
};

/// Плоское подмножество `Style`, заполняемое из CSS-деклараций.
///
/// Все поля опциональные: если свойства нет в stylesheet, соответствующее
/// поле остаётся `None`, и в vdom-интеграции исходное значение `Style`
/// не меняется.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StylePatch {
    /// `width`.
    pub width: Option<Length>,
    /// `height`.
    pub height: Option<Length>,
    /// `min-width`.
    pub min_width: Option<Length>,
    /// `min-height`.
    pub min_height: Option<Length>,
    /// `max-width`.
    pub max_width: Option<Length>,
    /// `max-height`.
    pub max_height: Option<Length>,
    /// `flex-grow`.
    pub flex_grow: Option<f32>,
    /// `flex-shrink`.
    pub flex_shrink: Option<f32>,
    /// `position`.
    pub position: Option<PositionKind>,
    /// `overflow-x` / `overflow`.
    pub overflow_x: Option<OverflowKind>,
    /// `overflow-y` / `overflow`.
    pub overflow_y: Option<OverflowKind>,
    /// `white-space`.
    pub white_space: Option<WhiteSpaceKind>,
    /// `justify-content`.
    pub justify_content: Option<AlignKind>,
    /// `align-items`.
    pub align_items: Option<AlignKind>,
    /// `padding` / `padding-*`.
    pub padding: Option<EdgesPx>,
    /// `margin` / `margin-*`.
    pub margin: Option<EdgesPx>,
    /// `top`.
    pub abs_top: Option<f32>,
    /// `right`.
    pub abs_right: Option<f32>,
    /// `bottom`.
    pub abs_bottom: Option<f32>,
    /// `left`.
    pub abs_left: Option<f32>,
    /// `background` / `background-color`.
    pub background: Option<u32>,
    /// `color`.
    pub font_color: Option<u32>,
    /// `border-color`.
    pub border_color: Option<u32>,
    /// `font-size`.
    pub font_size: Option<f32>,
    /// `border-width`.
    pub border_size: Option<f32>,
    /// `visibility`.
    pub visible: Option<bool>,
    /// `z-index`.
    pub z: Option<i32>,
    /// `pointer-events`.
    pub pointer_events: Option<bool>,
}

/// Сторона отступов (для `padding-*`/`margin-*`).
#[derive(Clone, Copy)]
enum EdgeSide {
    Top,
    Right,
    Bottom,
    Left,
}

impl StylePatch {
    /// Применяет декларацию к patch.
    ///
    /// Проверяет значение по свойству (защитная валидация — парсер уже
    /// проверял) и расширяет shorthands (`padding`, `margin`, `flex`).
    /// Последняя декларация выигрывает.
    pub fn apply(&mut self, decl: &Declaration) -> Result<(), CssError> {
        match decl.property {
            Property::Width => set_length("width", &decl.value, &mut self.width),
            Property::Height => set_length("height", &decl.value, &mut self.height),
            Property::MinWidth => set_length("min-width", &decl.value, &mut self.min_width),
            Property::MinHeight => set_length("min-height", &decl.value, &mut self.min_height),
            Property::MaxWidth => set_length("max-width", &decl.value, &mut self.max_width),
            Property::MaxHeight => set_length("max-height", &decl.value, &mut self.max_height),
            Property::FlexGrow => set_number("flex-grow", &decl.value, &mut self.flex_grow),
            Property::FlexShrink => set_number("flex-shrink", &decl.value, &mut self.flex_shrink),
            Property::Flex => self.apply_flex(&decl.value),
            Property::Position => self.apply_position(&decl.value),
            Property::Top => set_px("top", &decl.value, &mut self.abs_top),
            Property::Right => set_px("right", &decl.value, &mut self.abs_right),
            Property::Bottom => set_px("bottom", &decl.value, &mut self.abs_bottom),
            Property::Left => set_px("left", &decl.value, &mut self.abs_left),
            Property::Overflow => self.apply_overflow(&decl.value, true, true),
            Property::OverflowX => self.apply_overflow(&decl.value, true, false),
            Property::OverflowY => self.apply_overflow(&decl.value, false, true),
            Property::Padding => Self::apply_edges(&decl.value, "padding", &mut self.padding),
            Property::Margin => Self::apply_edges(&decl.value, "margin", &mut self.margin),
            Property::PaddingTop => {
                Self::apply_edge(&decl.value, "padding-top", &mut self.padding, EdgeSide::Top)
            }
            Property::PaddingRight => Self::apply_edge(
                &decl.value,
                "padding-right",
                &mut self.padding,
                EdgeSide::Right,
            ),
            Property::PaddingBottom => Self::apply_edge(
                &decl.value,
                "padding-bottom",
                &mut self.padding,
                EdgeSide::Bottom,
            ),
            Property::PaddingLeft => Self::apply_edge(
                &decl.value,
                "padding-left",
                &mut self.padding,
                EdgeSide::Left,
            ),
            Property::MarginTop => {
                Self::apply_edge(&decl.value, "margin-top", &mut self.margin, EdgeSide::Top)
            }
            Property::MarginRight => Self::apply_edge(
                &decl.value,
                "margin-right",
                &mut self.margin,
                EdgeSide::Right,
            ),
            Property::MarginBottom => Self::apply_edge(
                &decl.value,
                "margin-bottom",
                &mut self.margin,
                EdgeSide::Bottom,
            ),
            Property::MarginLeft => {
                Self::apply_edge(&decl.value, "margin-left", &mut self.margin, EdgeSide::Left)
            }
            Property::BorderWidth => set_px("border-width", &decl.value, &mut self.border_size),
            Property::BorderColor => set_color("border-color", &decl.value, &mut self.border_color),
            Property::Background => set_color("background", &decl.value, &mut self.background),
            Property::BackgroundColor => {
                set_color("background-color", &decl.value, &mut self.background)
            }
            Property::Color => set_color("color", &decl.value, &mut self.font_color),
            Property::FontSize => set_px("font-size", &decl.value, &mut self.font_size),
            Property::WhiteSpace => self.apply_white_space(&decl.value),
            Property::JustifyContent => {
                set_align("justify-content", &decl.value, &mut self.justify_content)
            }
            Property::AlignItems => set_align("align-items", &decl.value, &mut self.align_items),
            Property::ZIndex => set_int("z-index", &decl.value, &mut self.z),
            Property::Visibility => set_bool("visibility", &decl.value, &mut self.visible),
            Property::PointerEvents => self.apply_pointer_events(&decl.value),
        }
    }

    /// Применяет `pointer-events`: `none` → `false`, `auto` → `true`.
    fn apply_pointer_events(&mut self, value: &CssValue) -> Result<(), CssError> {
        match value {
            CssValue::Ident(name) => match name.as_str() {
                "none" => {
                    self.pointer_events = Some(false);
                    Ok(())
                }
                "auto" => {
                    self.pointer_events = Some(true);
                    Ok(())
                }
                other => Err(CssError::new(
                    format!("неверное значение для pointer-events: {}", other),
                    0,
                    0,
                )),
            },
            _ => Err(CssError::new("неверное значение для pointer-events", 0, 0)),
        }
    }

    /// Применяет одно значение отступа (padding/margin по стороне).
    fn apply_edge(
        value: &CssValue,
        prop: &str,
        edges: &mut Option<EdgesPx>,
        side: EdgeSide,
    ) -> Result<(), CssError> {
        let px = match value {
            CssValue::Length(Length::Px(f)) => *f,
            _ => {
                return Err(CssError::new(
                    format!("неверное значение для {}: ожидается px", prop),
                    0,
                    0,
                ));
            }
        };
        let edges = edges.get_or_insert(EdgesPx::ZERO);
        match side {
            EdgeSide::Top => edges.top = px,
            EdgeSide::Right => edges.right = px,
            EdgeSide::Bottom => edges.bottom = px,
            EdgeSide::Left => edges.left = px,
        }
        Ok(())
    }

    /// Применяет shorthand `padding`/`margin` (1–4 значения, px).
    fn apply_edges(
        value: &CssValue,
        prop: &str,
        edges: &mut Option<EdgesPx>,
    ) -> Result<(), CssError> {
        let text = match value {
            CssValue::Ident(text) => text,
            _ => {
                return Err(CssError::new(
                    format!(
                        "неверное значение для {}: ожидается список px-значений",
                        prop
                    ),
                    0,
                    0,
                ));
            }
        };
        let items: Vec<f32> = text
            .split_whitespace()
            .map(|item| {
                item.strip_suffix("px")
                    .and_then(|n| n.parse::<f32>().ok())
                    .ok_or_else(|| {
                        CssError::new(format!("неверное значение для {}: {}", prop, item), 0, 0)
                    })
            })
            .collect::<Result<Vec<f32>, CssError>>()?;
        if items.is_empty() || items.len() > 4 {
            return Err(CssError::new(
                format!("неверное значение для {}: ожидается 1-4 значения", prop),
                0,
                0,
            ));
        }
        let (top, right, bottom, left) = match items.len() {
            1 => (items[0], items[0], items[0], items[0]),
            2 => (items[0], items[1], items[0], items[1]),
            3 => (items[0], items[1], items[2], items[1]),
            4 => (items[0], items[1], items[2], items[3]),
            _ => unreachable!(),
        };
        *edges = Some(EdgesPx {
            top,
            right,
            bottom,
            left,
        });
        Ok(())
    }

    /// Применяет `flex` (grow/shrink/basis; basis не представляет в patch).
    fn apply_flex(&mut self, value: &CssValue) -> Result<(), CssError> {
        let text = match value {
            CssValue::Ident(text) => text,
            _ => {
                return Err(CssError::new(
                    "неверное значение для flex: ожидается список значений",
                    0,
                    0,
                ));
            }
        };
        let items: Vec<&str> = text.split_whitespace().collect();
        if items.is_empty() || items.len() > 3 {
            return Err(CssError::new(
                "неверное значение для flex: ожидается 1-3 значения",
                0,
                0,
            ));
        }
        if let Some(grow) = items.first() {
            let f = grow.parse::<f32>().map_err(|_| {
                CssError::new("неверное значение для flex: grow должен быть числом", 0, 0)
            })?;
            if !f.is_finite() || f < 0.0 {
                return Err(CssError::new(
                    "неверное значение для flex: grow не может быть отрицательным",
                    0,
                    0,
                ));
            }
            self.flex_grow = Some(f);
        }
        if let Some(shrink) = items.get(1) {
            let f = shrink.parse::<f32>().map_err(|_| {
                CssError::new(
                    "неверное значение для flex: shrink должен быть числом",
                    0,
                    0,
                )
            })?;
            if !f.is_finite() || f < 0.0 {
                return Err(CssError::new(
                    "неверное значение для flex: shrink не может быть отрицательным",
                    0,
                    0,
                ));
            }
            self.flex_shrink = Some(f);
        }
        // `basis` (3-е значение) не представляется в StylePatch — игнорируется.
        Ok(())
    }

    /// Применяет `position`.
    fn apply_position(&mut self, value: &CssValue) -> Result<(), CssError> {
        match value {
            CssValue::Ident(name) => match name.as_str() {
                "static" => {
                    self.position = Some(PositionKind::Flow);
                    Ok(())
                }
                "absolute" => {
                    self.position = Some(PositionKind::Absolute);
                    Ok(())
                }
                other => Err(CssError::new(
                    format!("неверное значение для position: {}", other),
                    0,
                    0,
                )),
            },
            _ => Err(CssError::new("неверное значение для position", 0, 0)),
        }
    }

    /// Применяет `overflow` (оба направления) или одно направление.
    fn apply_overflow(&mut self, value: &CssValue, x: bool, y: bool) -> Result<(), CssError> {
        let kind = match value {
            CssValue::Ident(name) => match name.as_str() {
                "visible" => OverflowKind::Visible,
                "hidden" => OverflowKind::Hidden,
                "auto" => OverflowKind::Auto,
                "scroll" => OverflowKind::Scroll,
                other => {
                    return Err(CssError::new(
                        format!("неверное значение для overflow: {}", other),
                        0,
                        0,
                    ));
                }
            },
            _ => return Err(CssError::new("неверное значение для overflow", 0, 0)),
        };
        if x {
            self.overflow_x = Some(kind);
        }
        if y {
            self.overflow_y = Some(kind);
        }
        Ok(())
    }

    /// Применяет `white-space`.
    fn apply_white_space(&mut self, value: &CssValue) -> Result<(), CssError> {
        match value {
            CssValue::Ident(name) => match name.as_str() {
                "normal" => {
                    self.white_space = Some(WhiteSpaceKind::Normal);
                    Ok(())
                }
                "nowrap" => {
                    self.white_space = Some(WhiteSpaceKind::Nowrap);
                    Ok(())
                }
                other => Err(CssError::new(
                    format!("неверное значение для white-space: {}", other),
                    0,
                    0,
                )),
            },
            _ => Err(CssError::new("неверное значение для white-space", 0, 0)),
        }
    }
}
