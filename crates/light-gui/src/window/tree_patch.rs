//! Патчи над деревом компонента перед раскладкой и для снимков DevTools:
//! применение сохранённых размеров (`resize`) и валидации полей.
//!
//! Единый путь между `redraw()` и сборщиком снимка DevTools: дерево, на
//! котором строится снимок, проходит те же модификаторы, что и кадры UI
//! (см. ТЗ 0.25.0 S2.2).

use std::collections::HashMap;

use light_vdom::VElement;

/// Применяет сохранённые размеры полей (`resize`) к дереву перед раскладкой.
pub(super) fn apply_overrides(tree: &mut VElement, resized: &HashMap<&'static str, (f32, f32)>) {
    for (&key, &(width, height)) in resized {
        if let Some(node) = tree.get_mut(key) {
            node.style.width = light_vdom::Size::Px(width);
            node.style.height = light_vdom::Size::Px(height);
        }
    }
}

/// Помечает невалидные поля красной рамкой и добавляет текст ошибки для
/// диктора (`aria-invalid`/`aria-description`) поверх дерева компонента.
pub(super) fn apply_validation(tree: &mut VElement, validation: &HashMap<String, String>) {
    for (key, message) in validation {
        let Some(node) = tree.get_mut(key) else {
            continue;
        };
        node.style.invalid = true;
        upsert_attr(node, "invalid", "true".to_owned());
        upsert_attr(node, "aria-description", message.clone());
    }
}

/// Записывает атрибут, заменяя прежнее значение с тем же именем.
pub(super) fn upsert_attr(node: &mut VElement, name: &'static str, value: String) {
    if let Some(entry) = node.attrs.iter_mut().find(|(key, _)| *key == name) {
        entry.1 = value;
    } else {
        node.attrs.push((name, value));
    }
}
