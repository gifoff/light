//! Прокрутка колесом мыши/трекпада и DevTools-протокол `wheel`.
//!
//! Знаковая конвенция: положительная дельта скроллит **вниз** (`dy`) и
//! **вправо** (`dx`). GUI-цикл событий инвертирует дельту winit в
//! [`super::render_loop::WindowState::on_wheel`], поэтому реальное колесо
//! ведёт себя 1:1.

use std::collections::HashMap;

use light_vdom::ScrollInfo;
#[cfg(all(feature = "devtools", feature = "async-runtime"))]
use light_vdom::layout::Layout;
use light_vdom::layout::{PlacedNode, Point};

/// Результат прокрутки одного узла после применения дельты колеса.
#[derive(Debug, Clone, Copy)]
pub(super) struct WheelHit {
    /// Ключ прокручиваемого узла.
    pub(super) key: &'static str,
    /// Скролл-инфо после применения дельты.
    pub(super) info: ScrollInfo,
}

/// Ошибка разрешения целевого узла колеса.
#[derive(Debug, PartialEq, Eq)]
#[cfg(all(feature = "devtools", feature = "async-runtime"))]
pub(super) enum WheelTargetError {
    /// Узел с ключом отсутствует в раскладке.
    UnknownKey,
    /// Ни сам узел, ни его предки прокручиваемы не являются.
    NotScrollable,
}

/// Резолвит узел, которому нужно применить дельту колеса для ключа `key`:
/// сам узел или ближайший прокручиваемый предок (корень не учитывается).
///
/// Используется только DevTools-командой `WHEEL` — поэтому gated на те же
/// фичи, что и модуль команд в `devtools.rs`.
#[cfg(all(feature = "devtools", feature = "async-runtime"))]
pub(super) fn resolve_wheel_target<'a>(
    layout: &'a Layout,
    key: &str,
) -> Result<&'a PlacedNode, WheelTargetError> {
    if layout.node(key).is_none() {
        return Err(WheelTargetError::UnknownKey);
    }
    layout
        .first_scrollable(key)
        .ok_or(WheelTargetError::NotScrollable)
}

/// Применяет дельту колеса (в пикселях) прокручиваемому узлу `node`.
///
/// `next = (offset + delta).clamp(0, max)`: положительная `dy` скроллит вниз,
/// положительная `dx` — вправо. Возвращает [`ScrollInfo`] узла, если какое-то
/// смещение изменилось, иначе `None` (ось не прокручиваемая или смещение на
/// границе клампа).
pub(super) fn wheel_node(
    offsets: &mut HashMap<&'static str, Point>,
    node: &PlacedNode,
    dx: f32,
    dy: f32,
) -> Option<ScrollInfo> {
    let key = node.key;
    let max_x = node.max_scroll_x();
    let max_y = node.max_scroll_y();
    let ox = node.overflow_x.scrollable();
    let oy = node.overflow_y.scrollable();
    let mut changed = false;
    if dy != 0.0 && oy && max_y > 0.5 {
        let offset = offsets.entry(key).or_insert(Point::new(0.0, 0.0));
        let next = (offset.y + dy).clamp(0.0, max_y);
        changed |= next != offset.y;
        offset.y = next;
    }
    if dx != 0.0 && ox && max_x > 0.5 {
        let offset = offsets.entry(key).or_insert(Point::new(0.0, 0.0));
        let next = (offset.x + dx).clamp(0.0, max_x);
        changed |= next != offset.x;
        offset.x = next;
    }
    if !changed {
        return None;
    }
    let offset = offsets.get(key).copied().unwrap_or(Point::new(0.0, 0.0));
    Some(ScrollInfo {
        x: offset.x,
        y: offset.y,
        max_x,
        max_y,
    })
}

/// Добавляет хит в список; если хит с тем же ключом уже есть — заменяет его
/// info (обе оси могут адресовать один и тот же узел).
pub(super) fn push_wheel_hit(hits: &mut Vec<WheelHit>, key: &'static str, info: ScrollInfo) {
    if let Some(hit) = hits.iter_mut().find(|hit| hit.key == key) {
        hit.info = info;
    } else {
        hits.push(WheelHit { key, info });
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use light_vdom::layout::Rect;
    use light_vdom::{NodeKind, Overflow, Style};

    /// Простой `PlacedNode` для тестов колеса: размеры и переполнение задаются
    /// явно (`max_scroll_x/y` — разница между scroll-размером и rect).
    fn node(
        key: &'static str,
        w: f32,
        h: f32,
        scroll_w: f32,
        scroll_h: f32,
        overflow_x: Overflow,
        overflow_y: Overflow,
    ) -> PlacedNode {
        PlacedNode {
            key,
            kind: NodeKind::Column,
            style: Style::default(),
            rect: Rect::new(0.0, 0.0, w, h),
            children: Vec::new(),
            overflow_x,
            overflow_y,
            scroll_width: scroll_w,
            scroll_height: scroll_h,
            scroll_x: 0.0,
            scroll_y: 0.0,
            clip_rect: None,
        }
    }

    /// Положительная `dy` скроллит вниз: смещение растёт.
    #[test]
    fn wheel_node_positive_dy_scrolls_down() {
        let mut offsets = HashMap::new();
        // max_y = 300 - 100 = 200.
        let pane = node(
            "scroll-pane",
            100.0,
            100.0,
            100.0,
            300.0,
            Overflow::Visible,
            Overflow::Auto,
        );
        let info = wheel_node(&mut offsets, &pane, 0.0, 100.0).unwrap();
        assert_eq!(info.y, 100.0, "положительная dy должна скроллит вниз");
        assert_eq!(info.x, 0.0);
        assert_eq!(info.max_y, 200.0);
    }

    /// Смещение клампится в `0..=max`; на границе возвращает `None`.
    #[test]
    fn wheel_node_clamps_to_max_and_returns_none() {
        let mut offsets = HashMap::new();
        let pane = node(
            "scroll-pane",
            100.0,
            100.0,
            100.0,
            300.0,
            Overflow::Visible,
            Overflow::Auto,
        );
        let info = wheel_node(&mut offsets, &pane, 0.0, 1000.0).unwrap();
        assert_eq!(info.y, 200.0, "смещение клампится в max_y");
        // На границе клампа ничего не меняется → `None`.
        assert!(wheel_node(&mut offsets, &pane, 0.0, 100.0).is_none());
    }

    /// Оси, которые не прокручиваемы, игнорируются; другие применяются.
    #[test]
    fn wheel_node_ignores_non_scrollable_axis() {
        let mut offsets = HashMap::new();
        // Обе оси не прокручиваемы → ничего не меняется.
        let plain = node(
            "plain",
            100.0,
            100.0,
            300.0,
            300.0,
            Overflow::Visible,
            Overflow::Visible,
        );
        assert!(wheel_node(&mut offsets, &plain, 100.0, 100.0).is_none());
        // Только горизонталь прокручиваем: `dx` применяется, `dy` — нет.
        let paned = node(
            "paned",
            100.0,
            100.0,
            300.0,
            100.0,
            Overflow::Auto,
            Overflow::Visible,
        );
        let info = wheel_node(&mut offsets, &paned, 100.0, 100.0).unwrap();
        assert_eq!(info.x, 100.0);
        assert_eq!(info.y, 0.0);
    }

    /// Обе оси одновременно + `push_wheel_hit` заменяет info при дублирующем
    /// ключе (одна ось на один узел).
    #[test]
    fn wheel_node_separate_axes_and_replace_hit() {
        let mut offsets = HashMap::new();
        let paned = node(
            "paned",
            100.0,
            100.0,
            300.0,
            300.0,
            Overflow::Auto,
            Overflow::Auto,
        );
        let info = wheel_node(&mut offsets, &paned, 50.0, 75.0).unwrap();
        assert_eq!(info.x, 50.0);
        assert_eq!(info.y, 75.0);
        let mut hits = Vec::new();
        push_wheel_hit(&mut hits, "paned", info);
        let info2 = wheel_node(&mut offsets, &paned, 50.0, 75.0).unwrap();
        push_wheel_hit(&mut hits, "paned", info2);
        assert_eq!(hits.len(), 1, "для одного ключа — один хит");
        assert_eq!(hits[0].info.x, 100.0);
        assert_eq!(hits[0].info.y, 150.0);
    }
}
