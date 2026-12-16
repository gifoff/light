//! Собирает VDOM-дерево виджета `<list>` (0.23.0).
//!
//! Структура дерева:
//!
//! ```text
//! root (Column)
//! └─ scroller (Column, overflow-y=auto, высота = `height`)
//!    ├─ top spacer (Column, высота = верхний спейсер)
//!    ├─ item (Text, высота = `item-height`)  × (render_start..render_end)
//!    └─ bottom spacer (Column, высота = нижний спейсер)
//! ```
//!
//! Ключи (используются для доставки событий в `on_event`):
//! - скроллер — `lst:<source>:scroller`;
//! - элемент — `lst:<source>:item-<id>`.
//!
//! Динамические ключи интернируются через [`intern_key`]: одна и та же
//! строка всегда даёт один и тот же указатель, поэтому ключи стабильны между
//! рендерами (важно для diff и для адресации в DevTools).

use light_fw_core::vdom::{Align, Edges, NodeKind, Overflow, Size, VElement, intern_key};

use super::super::data::ListHandle;
use super::super::data::math::VirtualWindow;
use super::super::data::model::ListItem;
use super::ListConfig;

/// Строит дерево `<list>` для handle.
pub(super) fn build(handle: &ListHandle, config: &ListConfig) -> VElement {
    let total = handle.len();
    let offset = handle.scroll_offset();

    let mut root = VElement::container(intern_key(""), NodeKind::Column, Vec::new());
    root.style.width = Size::Percent(100.0);

    root.children.push(scroller(handle, config, total, offset));

    root
}

/// Скроллер: верхний спейсер + видимые элементы + нижний спейсер.
///
/// При пустом списке вместо спейсеров и элементов рисуется пустое состояние
/// (см. `empty_state`).
fn scroller(handle: &ListHandle, config: &ListConfig, total: usize, offset: f32) -> VElement {
    let key = intern_key(&format!("lst:{}:scroller", handle.source()));
    let mut scroller = VElement::container(key, NodeKind::Column, Vec::new());
    scroller.style.width = Size::Percent(100.0);
    scroller.style.height = Size::Px(config.height);
    scroller.style.overflow_y = Overflow::Auto;

    if total == 0 {
        scroller.children.push(empty_state(handle));
        return scroller;
    }

    let window = VirtualWindow::new(total, config.item_height, config.height, config.buffer);

    // Клампим смещение к новому содержимому (например, после `set_items`):
    // скролл сохраняется, но не уходит за конец списка (ROADMAP: «скролл
    // клампится, а не сбрасывается в начало»).
    let offset = offset.clamp(0.0, window.max_scroll());

    // Верхний спейсер (место под элементы выше первого отрисовываемого).
    let top = window.top_spacer_height(offset);
    if top > 0.0 {
        let mut spacer = VElement::container(
            intern_key(&format!("lst:{}:top", handle.source())),
            NodeKind::Column,
            Vec::new(),
        );
        spacer.style.height = Size::Px(top);
        scroller.children.push(spacer);
    }

    // Видимые элементы (с буфером).
    for index in window.render_start(offset)..window.render_end(offset) {
        if let Some(item) = handle.item_at(index) {
            scroller
                .children
                .push(render_item(handle, item.as_ref(), config.item_height));
        }
    }

    // Нижний спейсер (место под элементы ниже последнего отрисовываемого).
    let bottom = window.bottom_spacer_height(offset);
    if bottom > 0.0 {
        let mut spacer = VElement::container(
            intern_key(&format!("lst:{}:bottom", handle.source())),
            NodeKind::Column,
            Vec::new(),
        );
        spacer.style.height = Size::Px(bottom);
        scroller.children.push(spacer);
    }

    scroller
}

/// Один элемент списка: `Text` с фиксированной высотой `item_height`
/// (инвариант виртуализации: спейсеры + элементы = полная высота содержимого).
fn render_item(handle: &ListHandle, item: &dyn ListItem, item_height: f32) -> VElement {
    let id = item.item_id();
    let key = intern_key(&format!("lst:{}:item-{}", handle.source(), id));
    let mut item_el = VElement::leaf(
        key,
        NodeKind::Text {
            content: item.text().to_string(),
        },
    );
    item_el.style.height = Size::Px(item_height);
    item_el
}

/// Пустое состояние: `Column` `lst:<source>:empty` (ширина 100%, padding 16,
/// по центру) с текстом `lst:<source>:empty:text` «Нет данных».
fn empty_state(handle: &ListHandle) -> VElement {
    let mut empty = VElement::container(
        intern_key(&format!("lst:{}:empty", handle.source())),
        NodeKind::Column,
        Vec::new(),
    );
    empty.style.width = Size::Percent(100.0);
    empty.style.padding = Edges::all(16.0);
    empty.style.align_items = Align::Center;
    let mut text = VElement::leaf(
        intern_key(&format!("lst:{}:empty:text", handle.source())),
        NodeKind::Text {
            content: "Нет данных".to_string(),
        },
    );
    text.style.font_color = Some(0x64748BFF);
    empty.children.push(text);
    empty
}
