use std::cell::RefCell;
use std::collections::HashMap;

use light_css::{ElementView, Stylesheet};

use crate::{
    component::Component,
    plugins,
    vdom::{NodeKind, Size, VElement, intern_key},
};

use super::fields::{ROOT_KEY, child_key, render_segments};
use super::parse::{build_element, eval_v_if};
use super::style::attr_value;

/// Внутренний: реестр экземпляров кастомных элементов.
pub(crate) type CustomInstancesMap = HashMap<String, Box<dyn plugins::CustomElement>>;

thread_local! {
    /// Карта «ключ узла → экземпляр кастомного элемента».
    pub(crate) static INSTANCES: RefCell<CustomInstancesMap> = RefCell::new(HashMap::new());
}

/// Внутренний: регистрирует экземпляр кастомного элемента в thread-local реестре.
pub fn store_custom_instance(key: &str, instance: Box<dyn plugins::CustomElement>) {
    INSTANCES.with_borrow_mut(|map| {
        map.insert(key.to_owned(), instance);
    });
}

/// Выносит все накопленные экземпляры кастомных элементов (очищая карту).
///
/// Вызывается из [`light_fw_core::window::WindowState::redraw`] один раз перед
/// рендером компонента (чтобы сбросить записи предыдущего кадра), а затем
/// повторно после `component.render()` — чтобы забрать свежие экземпляры,
/// созданные в этом кадре. Возвращает пустую map, если карта пуста.
///
/// Публичный — чтобы интеграционные тесты могли вынести задрейненные
/// экземпляры и проверить контракт `on_event`.
pub fn drain_custom_instances() -> HashMap<String, Box<dyn plugins::CustomElement>> {
    INSTANCES.with_borrow_mut(std::mem::take)
}

/// Внутренний: общая финализация кастомного элемента для обоих путей
/// (runtime-шаблоны и сгенерированный `#[template]`).
///
/// Плагин возвращает произвольное поддерево: перекрашиваем корень в
/// `Custom(tag)`, ядро узнаёт, что это чужой элемент, и layout/paint/diff
/// обрабатывают его как атомарное целое. Дочерние узлы остаются в поддереве —
/// layout развернёт их как у обычного контейнера. Если плагин вернул лист
/// (Text/Button и т. п.), оборачиваем его в `Column`, чтобы Custom
/// гарантированно оставался контейнером. Экземпляр сохраняем по ключу
/// родительского узла, чтобы окно могло доставить ему события через
/// `on_event` (Этап 5).
pub(crate) fn finish_custom_render(
    instance: Box<dyn plugins::CustomElement>,
    mut rendered: VElement,
    tag: &'static str,
    key: &str,
) -> VElement {
    if !matches!(
        rendered.kind,
        NodeKind::Column
            | NodeKind::Row
            | NodeKind::TitleBar
            | NodeKind::Window
            | NodeKind::Custom(_)
    ) {
        let col = VElement::container(intern_key(ROOT_KEY), NodeKind::Column, vec![rendered]);
        rendered = col;
    }
    rendered.kind = NodeKind::Custom(tag);
    // Ключ узла совпадает с ключом в реестре — окно находит экземпляр
    // точным поиском (`dispatch_custom_at`) и передаёт его в `ctx.target`.
    rendered.key = intern_key(key);
    store_custom_instance(key, instance);
    rendered
}

/// Строит список дочерних узлов.
pub(crate) fn build_children<'a, C: Component + ?Sized>(
    nodes: &'a [light_fw_html::Node],
    base: &str,
    parent_kind: &NodeKind,
    component: &C,
    stylesheet: Option<&Stylesheet>,
    ancestors: &mut Vec<ElementView<'a>>,
) -> Option<Vec<VElement>> {
    let mut out = Vec::with_capacity(nodes.len());
    let mut index = 0usize;
    for node in nodes {
        match node {
            light_fw_html::Node::Text(segments) => {
                let content = render_segments(segments, component)?;
                if content.is_empty() {
                    continue;
                }
                let key = child_key(base, index);
                let mut text = VElement::leaf(
                    intern_key(&key),
                    NodeKind::Text {
                        content: content.clone(),
                    },
                );
                // Растянуть Text по ширине родителя ТОЛЬКО в Column:
                // в Button/Row/TitleBar/Window — Auto (иначе circular layout).
                if matches!(parent_kind, NodeKind::Column) && matches!(text.style.width, Size::Auto)
                {
                    let mut s = text.style;
                    s.width = Size::Percent(100.0);
                    text = text.with_style(s);
                }
                out.push(text);
            }
            light_fw_html::Node::Element(element) => {
                // CSS-блоки не рендерятся как узлы (0.22.0): пропускаем их без
                // потребления индекса — ключи обязаны совпадать со статическим
                // деревом (макрос убирает их из списка до присвоения ключей).
                if element.name == "style" || element.name == "link" {
                    continue;
                }
                let positional = child_key(base, index);
                // Ключ узла для диспетчеризации: явный `key` (литерал) имеет
                // приоритет; если его нет, берётся нормализованное имя
                // обработчика `@click` (без скобок) — так статический код макроса
                // может дотянуться до него через [`Component::invoke_handler`] и
                // [`Component::dispatch_by_name`] (встроенные имена `close`/`minimize`
                // и т. п. резолвятся в базовом хвосте трейта). Иначе — позиционный.
                let explicit_key = attr_value(&element.attrs, "key")
                    .map(str::trim)
                    .filter(|k| !k.is_empty() && !k.starts_with(':'));
                // Имя обработчика для ключа узла: `@click` → `@dblclick` → `@mousedown` →
                // `@mouseup` → `@mouseenter` → `@mouseleave` → `@mousemove` → `@keydown` →
                // `@keyup`. `@click` остаётся первым (совместимость с 0.20/0.21), остальные
                // добавлены 0.22.0: иначе `find` отдаёт безымянный `.0.1`, и
                // `invoke_handler` не дотянется до обработчика по имени. Узел с
                // `@mouseenter` и новым событием меняет ключ — намеренно, см. §0/CHANGELOG.
                const KEY_EVENT_ATTRS: [&str; 10] = [
                    "@click",
                    "@dblclick",
                    "@mousedown",
                    "@mouseup",
                    "@mouseenter",
                    "@mouseleave",
                    "@mousemove",
                    "@keydown",
                    "@keyup",
                    "@scroll",
                ];
                let event_name = KEY_EVENT_ATTRS
                    .iter()
                    .find_map(|attr| attr_value(&element.attrs, attr))
                    .map(normalize_click);
                let key = explicit_key
                    .or(event_name.as_deref().filter(|n| !n.is_empty()))
                    .unwrap_or(&positional);
                // Здесь НЕ делаем `ancestors.push(...)` намеренно: при матчинге
                // CSS-селекторов элемент должен видеть в `ancestors` только
                // своих предков, а не себя (иначе комбинатор «дочь» сломается).
                // Добавление элемента в цепочку предков для его собственных
                // детей происходит внутри [`build_element`] (для контейнеров).
                let child = build_element(element, key, None, component, stylesheet, ancestors);
                match child {
                    Some(child) => out.push(child),
                    // `v-if="..."` с ложным условием — узел «скрываем»
                    // легитимно: пропускаем только его, не прерывая остаток
                    // списка и не откатывая всё дерево в fallback. ВАЖНО:
                    // наличие атрибута `v-if` само по себе ничего не значит —
                    // `build_element` вернул `None` и при `parse_fail` (например,
                    // сложный `@`-обработчик без `key`, §1.4). Поэтому условие
                    // перепроверяется: `None` при истинном `v-if` — ошибка
                    // разбора, её обязан поймать `None => return None`
                    // (fallback на static), иначе узел молча исчезает из окна.
                    None if attr_value(&element.attrs, "v-if")
                        .is_some_and(|cond| eval_v_if(component, cond) == Some(false)) => {}
                    None => return None,
                };
            }
        }
        index += 1;
    }
    Some(out)
}

/// Имя обработчика события (`@click`, `@dblclick`, …) для диспетчеризации по
/// имени и для выбора ключа узла в runtime-дереве.
///
/// Убирает скобки вызова (`"increment()"` → `"increment"`), пробельные
/// символы вокруг и ведущее `this.` — генерируемый макросом
/// [`Component::dispatch_by_name`] сопоставляет именно это имя.
fn normalize_click(handler: &str) -> String {
    let trimmed = handler.trim();
    let trimmed = trimmed.strip_prefix("this.").unwrap_or(trimmed);
    trimmed
        .strip_suffix("()")
        .map(str::trim)
        .unwrap_or(trimmed)
        .to_owned()
}
