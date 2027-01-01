use std::cell::RefCell;
use std::collections::HashMap;

use light_css::{ElementView, Stylesheet};

use crate::{
    component::Component,
    plugins,
    vdom::{NodeKind, Size, VElement, intern_key},
};

use super::diag::orphan_else_once;
use super::element::build_branch_element;
use super::fields::{ROOT_KEY, child_key, render_segments};
use super::parse::{build_element, eval_v_if, parse_fail};
use super::style::attr_value;

/// Внутренний: карта экземпляров кастомных элементов (ключ узла → экземпляр).
pub(crate) type CustomInstancesMap = HashMap<String, Box<dyn plugins::CustomElement>>;

/// Экземпляр кастомного элемента вместе с тегом, под которым он создан.
///
/// Тег нужен для идентичности (`key` + `tag`): смена тега при том же ключе
/// пересоздаёт экземпляр, смена атрибутов/детей — нет.
struct StoredInstance {
    instance: Box<dyn plugins::CustomElement>,
    tag: &'static str,
}

#[derive(Default)]
struct Registry {
    /// Экземпляры, созданные/переиспользованные в текущем кадре.
    current: HashMap<String, StoredInstance>,
    /// Экземпляры предыдущего кадра, доступные для переиспользования.
    previous: HashMap<String, StoredInstance>,
}

thread_local! {
    static REGISTRY: RefCell<Registry> = RefCell::new(Registry::default());
}

/// Внутренний: регистрирует экземпляр кастомного элемента в thread-local реестре.
///
/// Тег при ручной регистрации неизвестен (пустая строка — wildcard): такой
/// экземпляр может быть переиспользован для любого тега. Штатный путь рендера
/// всегда сохраняет реальный тег через [`finish_custom_render`].
pub fn store_custom_instance(key: &str, instance: Box<dyn plugins::CustomElement>) {
    store_instance_with_tag(key, instance, "");
}

/// Внутренний: сохраняет экземпляр вместе с тегом (для идентичности key+tag).
fn store_instance_with_tag(
    key: &str,
    instance: Box<dyn plugins::CustomElement>,
    tag: &'static str,
) {
    REGISTRY.with_borrow_mut(|registry| {
        registry
            .current
            .insert(key.to_owned(), StoredInstance { instance, tag });
    });
}

/// Загружает экземпляры предыдущего кадра для переиспользования в текущем.
///
/// Вызывается [`light_fw_core::window::WindowState::redraw`] перед
/// `component.render()`: карта и теги берутся из `WindowState`, поэтому окна
/// изолированы друг от друга. Неиспользованные в кадре записи отбрасываются
/// при следующем [`drain_custom_instances_with_tags`].
///
/// `tags` — теги экземпляров (получены из
/// [`drain_custom_instances_with_tags`]); для ключа без тега тег считается
/// пустым (такой экземпляр не переиспользуется).
pub fn install_custom_instances(
    instances: CustomInstancesMap,
    tags: HashMap<String, &'static str>,
) {
    REGISTRY.with_borrow_mut(|registry| {
        registry.current.clear();
        registry.previous.clear();
        for (key, instance) in instances {
            let tag = tags.get(&key).copied().unwrap_or("");
            registry
                .previous
                .insert(key, StoredInstance { instance, tag });
        }
    });
}

/// Выносит экземпляры текущего кадра вместе с их тегами (очищая реестр).
///
/// Возвращает `(instances, tags)`: `instances` — для `WindowState::custom_instances`,
/// `tags` — для следующего [`install_custom_instances`]. Неиспользованные
/// экземпляры предыдущего кадра и экземпляры отсутствующих в текущем дереве
/// узлов отбрасываются.
pub fn drain_custom_instances_with_tags() -> (CustomInstancesMap, HashMap<String, &'static str>) {
    let current = REGISTRY.with_borrow_mut(|registry| {
        registry.previous.clear();
        std::mem::take(&mut registry.current)
    });
    let mut instances = HashMap::with_capacity(current.len());
    let mut tags = HashMap::with_capacity(current.len());
    for (key, stored) in current {
        tags.insert(key.clone(), stored.tag);
        instances.insert(key, stored.instance);
    }
    (instances, tags)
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
pub fn drain_custom_instances() -> CustomInstancesMap {
    drain_custom_instances_with_tags().0
}

/// Берёт экземпляр предыдущего кадра для узла `key` с тегом `tag`.
///
/// Совпал и ключ, и тег — экземпляр переиспользуется (состояние `self`
/// сохраняется между кадрами); тег другой — старый экземпляр отбрасывается и
/// создаётся новый. Вызывается из статического и runtime-путей рендера.
pub(crate) fn acquire_custom_instance(
    key: &str,
    tag: &'static str,
    factory: fn() -> Box<dyn plugins::CustomElement>,
) -> Box<dyn plugins::CustomElement> {
    // Сначала экземпляр предыдущего кадра, затем — уже созданный в этом кадре
    // (частичный runtime-разбор мог успеть сохранить его до отката на static).
    let cached = REGISTRY.with_borrow_mut(|registry| {
        registry
            .previous
            .remove(key)
            .or_else(|| registry.current.remove(key))
    });
    match cached {
        Some(stored) if stored.tag.is_empty() || stored.tag == tag => stored.instance,
        _ => factory(),
    }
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
    store_instance_with_tag(key, instance, tag);
    rendered
}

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

/// Ключ узла для диспетчеризации: явный литеральный `key` имеет приоритет;
/// иначе нормализованное имя первого обработчика события; иначе позиционный.
fn node_key(element: &light_fw_html::Element, positional: &str) -> String {
    let explicit_key = attr_value(&element.attrs, "key")
        .map(str::trim)
        .filter(|k| !k.is_empty() && !k.starts_with(':'));
    let event_name = KEY_EVENT_ATTRS
        .iter()
        .find_map(|attr| attr_value(&element.attrs, attr))
        .map(normalize_click);
    explicit_key
        .or(event_name.as_deref().filter(|n| !n.is_empty()))
        .unwrap_or(positional)
        .to_owned()
}

/// Конец цепочки `v-if`/`v-else-if`/`v-else`, начиная с `start` (исключая).
fn chain_end(nodes: &[light_fw_html::Node], start: usize) -> usize {
    let mut next = start + 1;
    while next < nodes.len() {
        match &nodes[next] {
            light_fw_html::Node::Element(element)
                if attr_value(&element.attrs, "v-else-if").is_some() => {}
            light_fw_html::Node::Element(element)
                if attr_value(&element.attrs, "v-else").is_some() =>
            {
                return next + 1;
            }
            _ => return next,
        }
        next += 1;
    }
    next
}

/// Выбирает первую истинную ветку цепочки `[start, end)`.
///
/// Возвращает `Some(Some(offset))` — смещение выбранной ветки от `start`,
/// `Some(None)` — ни одна ветка не выбрана, `None` — ошибка оценки условия
/// (откат на статическое дерево).
fn choose_branch<C: Component + ?Sized>(
    nodes: &[light_fw_html::Node],
    start: usize,
    end: usize,
    component: &C,
) -> Option<Option<usize>> {
    for (offset, node) in nodes[start..end].iter().enumerate() {
        let light_fw_html::Node::Element(element) = node else {
            break;
        };
        if offset == 0 {
            let condition = attr_value(&element.attrs, "v-if").unwrap_or("");
            match eval_v_if(component, condition) {
                Some(true) => return Some(Some(offset)),
                Some(false) => {}
                None => {
                    parse_fail(&element.name, "v-if", condition);
                    return None;
                }
            }
        } else if let Some(condition) = attr_value(&element.attrs, "v-else-if") {
            match eval_v_if(component, condition) {
                Some(true) => return Some(Some(offset)),
                Some(false) => {}
                None => {
                    parse_fail(&element.name, "v-else-if", condition);
                    return None;
                }
            }
        } else if attr_value(&element.attrs, "v-else").is_some() {
            return Some(Some(offset));
        } else {
            break;
        }
    }
    Some(None)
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
    let mut key_index = 0usize;
    let mut cursor = 0usize;
    while cursor < nodes.len() {
        let node = &nodes[cursor];
        match node {
            light_fw_html::Node::Text(segments) => {
                let content = render_segments(segments, component)?;
                if content.is_empty() {
                    cursor += 1;
                    continue;
                }
                let key = child_key(base, key_index);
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
                key_index += 1;
                cursor += 1;
            }
            light_fw_html::Node::Element(element) => {
                // CSS-блоки не рендерятся как узлы (0.22.0): пропускаем их без
                // потребления индекса — ключи обязаны совпадать со статическим
                // деревом (макрос убирает их из списка до присвоения ключей).
                if element.name == "style" || element.name == "link" {
                    cursor += 1;
                    continue;
                }
                if attr_value(&element.attrs, "v-if").is_some() {
                    let end = chain_end(nodes, cursor);
                    let chosen = choose_branch(nodes, cursor, end, component)?;
                    if let Some(offset) = chosen {
                        let branch = match &nodes[cursor + offset] {
                            light_fw_html::Node::Element(branch) => branch,
                            light_fw_html::Node::Text(_) => return None,
                        };
                        let branch_key = child_key(base, key_index + offset);
                        let key = node_key(branch, &branch_key);
                        let child = build_branch_element(
                            branch, &key, None, component, stylesheet, ancestors,
                        )?;
                        out.push(child);
                    }
                    key_index += end - cursor;
                    cursor = end;
                    continue;
                }
                if attr_value(&element.attrs, "v-else-if").is_some()
                    || attr_value(&element.attrs, "v-else").is_some()
                {
                    orphan_else_once();
                    return None;
                }
                let positional = child_key(base, key_index);
                let key = node_key(element, &positional);
                // Здесь НЕ делаем `ancestors.push(...)` намеренно: при матчинге
                // CSS-селекторов элемент должен видеть в `ancestors` только
                // своих предков, а не себя (иначе комбинатор «дочь» сломается).
                // Добавление элемента в цепочку предков для его собственных
                // детей происходит внутри [`build_element`] (для контейнеров).
                let child = build_element(element, &key, None, component, stylesheet, ancestors)?;
                out.push(child);
                key_index += 1;
                cursor += 1;
            }
        }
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
