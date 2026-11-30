//! Построение дерева доступности ([`accesskit::TreeUpdate`]) из узлов Light.
//!
//! Обход выполняется в порядке DOM; каждый узел получает стабильный
//! [`NodeId`], выведенный из **пути** узла (цепочка [`VElement::key`] от
//! корня), поэтому между перерисовками идентификаторы не меняются. Поддеревья
//! с `aria-hidden="true"` или `visible="false"` в дерево не попадают.
//!
//! Уникальность: два узла с одинаковым ключом (например, два `<progress>`, у
//! которых в каждом поддерево ключи `progress`/`progress-fill`) получают
//! разные [`NodeId`], потому что их пути различаются: либо родительский путь
//! отличается, либо суффикс `#n` устраняет полное совпадение. Это исключает
//! дублирующихся идентификаторов детей, из-за которых accesskit_consumer
//! падает с `TreeUpdate includes duplicate child`.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use accesskit::{Invalid, Node, NodeId, Role, Toggled, TreeId, TreeInfo, TreeUpdate};

#[cfg(feature = "a11y-live")]
use super::Politeness;
use super::focus;
use super::roles;
use light_vdom::{NodeKind, VElement};

/// Стабильный [`NodeId`] для **пути** узла (цепочка ключей от корня).
///
/// Одинаковые пути получают один и тот же идентификатор на всё время работы
/// приложения, что позволяет AccessKit обновлять дерево инкрементально.
pub fn node_id_for_path(path: &str) -> NodeId {
    fn pool() -> &'static Mutex<Pool> {
        static POOL: OnceLock<Mutex<Pool>> = OnceLock::new();
        POOL.get_or_init(|| Mutex::new(Pool::default()))
    }
    let mut pool = pool()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(id) = pool.ids.get(path) {
        return NodeId(*id);
    }
    pool.next += 1;
    let id = pool.next;
    pool.ids.insert(path.to_owned(), id);
    NodeId(id)
}

#[derive(Default)]
struct Pool {
    ids: HashMap<String, u64>,
    next: u64,
}

/// Финальный путь узла: путь родителя + `/` + ключ (для корня — его ключ).
///
/// Если базовый путь уже занят другим узлом в рамках текущего построения,
/// дописывается суффикс `#n` (`n` — порядковый номер дубля), чтобы два узла с
/// одинаковым ключом получили разные пути. Суффикс подбирается по набору,
/// заполненному за текущее построение, поэтому пути (и, значит, [`NodeId`])
/// детерминированы и стабильны от кадра к кадру.
fn final_path(parent_path: Option<&str>, key: &str, used: &mut HashSet<String>) -> String {
    let base = match parent_path {
        None => key.to_owned(),
        Some(parent) => format!("{parent}/{key}"),
    };
    if !used.contains(&base) {
        used.insert(base.clone());
        return base;
    }
    let mut n = 1;
    loop {
        let candidate = format!("{base}#{n}");
        if !used.contains(&candidate) {
            used.insert(candidate.clone());
            return candidate;
        }
        n += 1;
    }
}

/// Ключ узла по идентификатору AccessKit (обратный поиск).
///
/// Используется оконным бэкендом, чтобы сопоставить [`accesskit::ActionRequest`]
/// с узлом виртуального дерева. Возвращает `None`, если узел не найден.
pub fn find_key_for_node_id(root: &VElement, id: NodeId) -> Option<&'static str> {
    let mut used = HashSet::new();
    find_key_for_node_id_inner(root, None, id, &mut used)
}

fn find_key_for_node_id_inner(
    element: &VElement,
    parent_path: Option<&str>,
    id: NodeId,
    used: &mut HashSet<String>,
) -> Option<&'static str> {
    let path = final_path(parent_path, element.key, used);
    if node_id_for_path(&path) == id {
        return Some(element.key);
    }
    for child in &element.children {
        if focus::is_hidden(child) {
            continue;
        }
        if let Some(key) = find_key_for_node_id_inner(child, Some(&path), id, used) {
            return Some(key);
        }
    }
    None
}

/// [`NodeId`] первого узла в DOM-порядке с указанным ключом.
///
/// При дублировании ключей (например, два `<progress>`) возвращается узел,
/// встречающийся первым в обходе в глубину — согласованно с назначением путей
/// при построении дерева. Скрытые узлы не учитываются.
pub fn node_id_for_key_in_tree(root: &VElement, key: &str) -> Option<NodeId> {
    let mut used = HashSet::new();
    node_id_for_key_in_tree_inner(root, None, key, &mut used)
}

fn node_id_for_key_in_tree_inner(
    element: &VElement,
    parent_path: Option<&str>,
    key: &str,
    used: &mut HashSet<String>,
) -> Option<NodeId> {
    let path = final_path(parent_path, element.key, used);
    if element.key == key {
        return Some(node_id_for_path(&path));
    }
    for child in &element.children {
        if focus::is_hidden(child) {
            continue;
        }
        if let Some(id) = node_id_for_key_in_tree_inner(child, Some(&path), key, used) {
            return Some(id);
        }
    }
    None
}

/// Строит [`TreeUpdate`] для поддерева `root`.
///
/// `focused_key` — ключ узла, который должен быть помечен как находящийся в
/// фокусе. Если ключ не задан или узел не найден, фокус получает первый узел по
/// правилам [`focus::initial_focus`] (наименьший положительный `tabindex`,
/// иначе первый tabbable в DOM-порядке), а при отсутствии tabbable-узлов —
/// корень. При дублировании ключей в фокус попадает первый в DOM-порядке.
pub fn build_update(root: &VElement, focused_key: Option<&str>) -> TreeUpdate {
    // Первый проход: атрибуты `id` → [`NodeId`] для разрешения
    // `aria-labelledby`/`aria-describedby`.
    let mut id_map: HashMap<String, NodeId> = HashMap::new();
    {
        let mut used = HashSet::new();
        collect_ids(root, None, &mut id_map, &mut used);
    }

    // Второй проход: построение узлов. Путь и [`NodeId`] каждого узла
    // вычисляются тем же детерминированным алгоритмом, что и в первом проходе,
    // поэтому идентификаторы в `id_map` совпадают с идентификаторами узлов.
    let mut nodes: Vec<(NodeId, Node)> = Vec::new();
    let mut id_info: HashMap<NodeId, (String, &'static str)> = HashMap::new();
    let root_id = {
        let mut used = HashSet::new();
        build_subtree(root, None, &id_map, &mut used, &mut nodes, &mut id_info)
    };

    // Страховка от регрессии: дубли NodeId или повторное появление одного и
    // того же ребёнка у двух родителей ломают accesskit_consumer
    // (`TreeUpdate includes duplicate child`).
    if let Some(problem) = find_tree_consistency_problem(&nodes, &id_info) {
        debug_assert!(false, "{problem}");
    }

    let focus = focused_key
        .and_then(|key| node_id_for_key_in_tree(root, key))
        .or_else(|| {
            focus::initial_focus(root)
                .and_then(|element| node_id_for_key_in_tree(root, element.key))
        })
        .unwrap_or(root_id);

    TreeUpdate {
        nodes,
        tree: Some(TreeInfo::new(root_id)),
        tree_id: TreeId::ROOT,
        focus,
    }
}

fn collect_ids(
    element: &VElement,
    parent_path: Option<&str>,
    out: &mut HashMap<String, NodeId>,
    used: &mut HashSet<String>,
) {
    let path = final_path(parent_path, element.key, used);
    if let Some(id) = element.attr("id")
        && !id.is_empty()
    {
        out.entry(id.to_owned())
            .or_insert_with(|| node_id_for_path(&path));
    }
    for child in &element.children {
        if focus::is_hidden(child) {
            continue;
        }
        collect_ids(child, Some(&path), out, used);
    }
}

fn build_subtree(
    element: &VElement,
    parent_path: Option<&str>,
    id_map: &HashMap<String, NodeId>,
    used: &mut HashSet<String>,
    nodes: &mut Vec<(NodeId, Node)>,
    id_info: &mut HashMap<NodeId, (String, &'static str)>,
) -> NodeId {
    let path = final_path(parent_path, element.key, used);
    let id = node_id_for_path(&path);
    id_info.insert(id, (path.clone(), element.key));
    let mut child_ids = Vec::new();
    for child in &element.children {
        if focus::is_hidden(child) {
            continue;
        }
        child_ids.push(build_subtree(
            child,
            Some(&path),
            id_map,
            used,
            nodes,
            id_info,
        ));
    }
    let node = build_node(element, id_map, child_ids);
    nodes.push((id, node));
    id
}

/// Возвращает описание первого нарушения целостности дерева: дублирующийся
/// [`NodeId`] в плоском списке узлов или один и тот же идентификатор сына у
/// двух разных родителей. Возвращает `None`, если нарушений нет.
///
/// Путь-идентификаторы гарантируют уникальность, поэтому функция служит
/// страховкой от регрессии. Сообщения включают ключ и путь проблемного узла.
fn find_tree_consistency_problem(
    nodes: &[(NodeId, Node)],
    id_info: &HashMap<NodeId, (String, &'static str)>,
) -> Option<String> {
    // 1) Уникальные NodeId в плоском списке узлов.
    let mut seen: HashSet<NodeId> = HashSet::new();
    for (id, _) in nodes {
        if !seen.insert(*id) {
            let desc = id_info
                .get(id)
                .map(|(path, key)| format!("key={key:?}, path={path:?}"))
                .unwrap_or_default();
            return Some(format!("duplicate NodeId {id:?} in tree ({desc})"));
        }
    }
    // 2) Ни один идентификатор сына не встречается у двух разных родителей.
    let mut child_parents: HashMap<NodeId, (String, &'static str)> = HashMap::new();
    for (id, node) in nodes {
        let (p_path, p_key) = match id_info.get(id) {
            Some((p, k)) => (p, k),
            None => continue,
        };
        for child_id in node.children() {
            if let Some((prev_path, prev_key)) = child_parents.get(child_id) {
                let desc = id_info
                    .get(child_id)
                    .map(|(path, key)| format!("key={key:?}, path={path:?}"))
                    .unwrap_or_default();
                return Some(format!(
                    "duplicate child NodeId {child_id:?} ({desc}) under parents (key={prev_key:?}, path={prev_path:?}) and (key={p_key:?}, path={p_path:?})"
                ));
            }
            child_parents.insert(*child_id, (p_path.clone(), p_key));
        }
    }
    None
}

fn build_node(element: &VElement, id_map: &HashMap<String, NodeId>, children: Vec<NodeId>) -> Node {
    let role = roles::role_for(element);
    let mut node = Node::new(role);
    apply_label(&mut node, element, id_map);
    apply_description(&mut node, element, id_map);
    apply_state(&mut node, element);
    apply_value(&mut node, element);
    if let Some(level) = roles::heading_level(element.tag) {
        node.set_level(level);
    }
    for action in super::actions::default_actions(element) {
        node.add_action(action);
    }
    node.set_children(children);
    node
}

fn apply_label(node: &mut Node, element: &VElement, id_map: &HashMap<String, NodeId>) {
    if let Some(label) = element.attr("aria-label") {
        if !label.is_empty() {
            node.set_label(label);
        }
        return;
    }
    if let Some(ids) = resolve_refs(element.attr("aria-labelledby"), id_map) {
        node.set_labelled_by(ids);
        return;
    }
    if let Some(name) = intrinsic_name(element) {
        node.set_label(name);
    }
}

fn apply_description(node: &mut Node, element: &VElement, id_map: &HashMap<String, NodeId>) {
    if let Some(ids) = resolve_refs(element.attr("aria-describedby"), id_map) {
        node.set_described_by(ids);
    }
    if let Some(text) = element.attr("aria-description")
        && !text.is_empty()
    {
        node.set_description(text);
    }
}

fn apply_state(node: &mut Node, element: &VElement) {
    if focus::is_disabled(element) {
        node.set_disabled();
    }
    if let Some(expanded) = element.attr("aria-expanded").and_then(roles::parse_bool) {
        node.set_expanded(expanded);
    }
    if let Some(toggled) = checked_state(element) {
        node.set_toggled(toggled);
    }
    if let Some(selected) = element.attr("aria-selected").and_then(roles::parse_bool) {
        node.set_selected(selected);
    }
    if is_required(element) {
        node.set_required();
    }
    if is_invalid(element) {
        node.set_invalid(Invalid::True);
    }
    #[cfg(feature = "a11y-live")]
    if let Some(live) = element.attr("aria-live").and_then(Politeness::parse) {
        node.set_live(live.to_live());
    }
    if let Some(min) = element.attr("aria-valuemin").and_then(parse_f64) {
        node.set_min_numeric_value(min);
    }
    if let Some(max) = element.attr("aria-valuemax").and_then(parse_f64) {
        node.set_max_numeric_value(max);
    }
    if let Some(now) = element.attr("aria-valuenow").and_then(parse_f64) {
        node.set_numeric_value(now);
    }
}

fn apply_value(node: &mut Node, element: &VElement) {
    match &element.kind {
        NodeKind::TextField {
            value, placeholder, ..
        } => {
            node.set_value(value.as_str());
            if !placeholder.is_empty() {
                node.set_placeholder(placeholder.as_str());
            }
        }
        #[cfg(feature = "elements-select")]
        NodeKind::Select { value, .. } => node.set_value(value.as_str()),
        _ => {}
    }
}

fn checked_state(element: &VElement) -> Option<Toggled> {
    if let Some(toggled) = element.attr("aria-checked").and_then(roles::parse_tristate) {
        return Some(toggled);
    }
    match &element.kind {
        #[cfg(feature = "elements-checkbox")]
        NodeKind::Checkbox { checked, .. } => Some(Toggled::from(*checked)),
        #[cfg(feature = "elements-radio")]
        NodeKind::Radio { selected, .. } => Some(Toggled::from(*selected)),
        _ => None,
    }
}

fn is_required(element: &VElement) -> bool {
    element
        .attr("aria-required")
        .and_then(roles::parse_bool)
        .or_else(|| element.attr("required").and_then(roles::parse_bool))
        .unwrap_or(false)
}

fn is_invalid(element: &VElement) -> bool {
    element
        .attr("aria-invalid")
        .and_then(roles::parse_bool)
        .or_else(|| element.attr("invalid").and_then(roles::parse_bool))
        .unwrap_or(false)
}

fn parse_f64(value: &str) -> Option<f64> {
    value.trim().parse().ok()
}

fn resolve_refs(value: Option<&str>, id_map: &HashMap<String, NodeId>) -> Option<Vec<NodeId>> {
    let ids: Vec<NodeId> = value?
        .split_whitespace()
        .filter_map(|id| id_map.get(id).copied())
        .collect();
    (!ids.is_empty()).then_some(ids)
}

fn collected_text(element: &VElement) -> String {
    let mut text = String::new();
    collect_text_into(element, &mut text);
    text.trim().to_owned()
}

fn collect_text_into(element: &VElement, out: &mut String) {
    if let NodeKind::Text { content } = &element.kind {
        out.push_str(content);
        return;
    }
    for child in &element.children {
        collect_text_into(child, out);
    }
}

fn intrinsic_name(element: &VElement) -> Option<String> {
    match &element.kind {
        #[cfg(feature = "elements-checkbox")]
        NodeKind::Checkbox { label, .. } if !label.is_empty() => Some(label.clone()),
        #[cfg(feature = "elements-radio")]
        NodeKind::Radio { label, .. } if !label.is_empty() => Some(label.clone()),
        NodeKind::Text { content } if !content.is_empty() => Some(content.clone()),
        #[cfg(feature = "image-support")]
        NodeKind::Image { alt, .. } if !alt.is_empty() => Some(alt.clone()),
        #[cfg(feature = "image-support")]
        NodeKind::RuntimeImage { alt, .. } if !alt.is_empty() => Some(alt.clone()),
        NodeKind::Window => element.titlebar_text(),
        NodeKind::TextField { placeholder, .. } if !placeholder.is_empty() => {
            Some(placeholder.clone())
        }
        _ => {
            if should_derive_label_from_children(roles::role_for(element)) {
                let text = collected_text(element);
                (!text.is_empty()).then_some(text)
            } else {
                None
            }
        }
    }
}

/// Роли, для которых подпись из текста детей является частью семантики.
///
/// Для контейнеров (`GenericContainer`, `Window`, `Group`, `List` и т. п.)
/// имя заполняется только явным `aria-label`/`aria-labelledby`, иначе
/// скринридер дублировал бы содержимое всего поддерева.
fn should_derive_label_from_children(role: Role) -> bool {
    matches!(
        role,
        Role::Button
            | Role::Label
            | Role::Link
            | Role::Heading
            | Role::CheckBox
            | Role::RadioButton
            | Role::MenuItem
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use accesskit::{NodeId, Role};
    use accesskit_consumer::Tree;
    use light_vdom::{NodeKind, VElement};

    fn text(key: &'static str, content: &str) -> VElement {
        VElement::leaf(
            key,
            NodeKind::Text {
                content: content.to_owned(),
            },
        )
    }

    fn button(key: &'static str, label: &str) -> VElement {
        VElement::container(
            key,
            NodeKind::Button {
                disabled: false,
                button_type: light_vdom::ButtonType::Submit,
            },
            vec![text("t", label)],
        )
        .with_tag("button")
    }

    fn heading(key: &'static str, content: &str) -> VElement {
        VElement::container(key, NodeKind::Column, vec![text("t", content)]).with_tag("h1")
    }

    fn find(update: &TreeUpdate, role: Role) -> Option<&Node> {
        update
            .nodes
            .iter()
            .find(|(_, node)| node.role() == role)
            .map(|(_, node)| node)
    }

    #[test]
    fn roles_labels_and_levels_are_built() {
        let root = VElement::container(
            "",
            NodeKind::Column,
            vec![heading("h", "Title"), button("b", "OK")],
        )
        .with_tag("div");
        let update = build_update(&root, None);

        let button = find(&update, Role::Button).expect("button node");
        assert_eq!(button.label(), Some("OK"));

        let heading = find(&update, Role::Heading).expect("heading node");
        assert_eq!(heading.level(), Some(1));
        assert_eq!(heading.label(), Some("Title"));
    }

    #[test]
    fn aria_hidden_subtree_is_excluded() {
        let mut hidden = button("hidden", "Hidden");
        hidden.attrs.push(("aria-hidden", "true".to_owned()));
        let root =
            VElement::container("", NodeKind::Column, vec![button("shown", "Shown"), hidden])
                .with_tag("div");
        let update = build_update(&root, None);
        assert_eq!(update.nodes.len(), 3);
        assert!(find(&update, Role::Button).is_some());
    }

    #[test]
    fn aria_labelledby_links_target_node() {
        let mut field = VElement::leaf(
            "f",
            NodeKind::TextField {
                value: String::new(),
                placeholder: String::new(),
                disabled: false,
                multiline: false,
                resize: light_vdom::Resize::None,
                masked: false,
            },
        )
        .with_tag("text");
        field.attrs.push(("aria-labelledby", "lbl".to_owned()));
        let mut label = text("lbl", "Name");
        label.attrs.push(("id", "lbl".to_owned()));
        let root = VElement::container("", NodeKind::Column, vec![label, field]).with_tag("div");

        let update = build_update(&root, None);
        let text_input = find(&update, Role::TextInput).expect("text input");
        let label_id = node_id_for_path("/lbl");
        assert_eq!(text_input.labelled_by(), &[label_id]);
    }

    #[test]
    #[cfg(feature = "elements-checkbox")]
    fn checkbox_state_is_reported() {
        let checked = VElement::leaf(
            "c1",
            NodeKind::Checkbox {
                label: "A".to_owned(),
                checked: true,
                disabled: false,
            },
        )
        .with_tag("checkbox");
        let unchecked = VElement::leaf(
            "c2",
            NodeKind::Checkbox {
                label: "B".to_owned(),
                checked: false,
                disabled: false,
            },
        )
        .with_tag("checkbox");
        let root =
            VElement::container("", NodeKind::Column, vec![checked, unchecked]).with_tag("div");
        let update = build_update(&root, None);
        let states: Vec<Toggled> = update
            .nodes
            .iter()
            .filter(|(_, node)| node.role() == Role::CheckBox)
            .filter_map(|(_, node)| node.toggled())
            .collect();
        assert_eq!(states, vec![Toggled::True, Toggled::False]);
    }

    #[test]
    fn focus_points_at_requested_key() {
        let root = VElement::container(
            "",
            NodeKind::Column,
            vec![button("a", "A"), button("b", "B")],
        )
        .with_tag("div");
        let update = build_update(&root, Some("b"));
        assert_eq!(update.focus, node_id_for_path("/b"));
    }

    #[test]
    fn window_label_comes_from_titlebar() {
        let root = VElement::container(
            "",
            NodeKind::Window,
            vec![VElement::container(
                "tb",
                NodeKind::TitleBar,
                vec![text("t", "Settings")],
            )],
        )
        .with_tag("window");
        let update = build_update(&root, None);
        let window = find(&update, Role::Window).expect("window node");
        assert_eq!(window.label(), Some("Settings"));
    }

    #[test]
    fn ids_are_stable_across_builds() {
        let root =
            VElement::container("", NodeKind::Column, vec![button("a", "A")]).with_tag("div");
        let first = build_update(&root, None);
        let second = build_update(&root, None);
        assert_eq!(first.nodes, second.nodes);
    }

    #[test]
    fn reverse_lookup_finds_key_by_node_id() {
        let root =
            VElement::container("", NodeKind::Column, vec![button("b", "OK")]).with_tag("div");
        assert_eq!(
            find_key_for_node_id(&root, node_id_for_path("/b")),
            Some("b")
        );
        assert_eq!(find_key_for_node_id(&root, NodeId(9_999_999)), None);
    }

    // ==== Регрессионные тесты FIX11 (A4, 0.21.0): NodeId из пути ====

    /// `<progress>` из light-fw-ui: корень с ключом `"progress"` и fill-листа
    /// с ключом `"progress-fill"`.
    fn progress() -> VElement {
        let fill = VElement::leaf("progress-fill", NodeKind::Column);
        VElement::container("progress", NodeKind::Column, vec![fill]).with_tag("progress")
    }

    /// Все NodeId в плоском списке узлов уникальны.
    fn assert_ids_unique(update: &TreeUpdate) {
        let ids: Vec<NodeId> = update.nodes.iter().map(|(id, _)| *id).collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), ids.len(), "duplicate NodeIds in tree");
    }

    /// Ни один идентификатор сына не встречается у двух разных родителей.
    fn assert_child_ids_unique(update: &TreeUpdate) {
        let mut seen: HashSet<NodeId> = HashSet::new();
        for (_, node) in &update.nodes {
            for child in node.children() {
                assert!(
                    seen.insert(*child),
                    "child id appears under two different parents"
                );
            }
        }
    }

    #[test]
    fn duplicate_progress_widgets_get_distinct_ids() {
        // Два `<progress>`: в каждом поддерево ключи "progress" +
        // "progress-fill". Раньше оба fill получали один NodeId и
        // accesskit_consumer падал `TreeUpdate includes duplicate child`.
        let root =
            VElement::container("", NodeKind::Column, vec![progress(), progress()]).with_tag("div");
        let update = build_update(&root, None);

        assert_ids_unique(&update);
        assert_child_ids_unique(&update);

        // Второй progress (и его fill) получают суффикс "#1" в пути.
        // Путь относительно корня: `""` → `/progress` и т. д.
        let ids: Vec<NodeId> = update.nodes.iter().map(|(id, _)| *id).collect();
        assert!(ids.contains(&node_id_for_path("/progress")));
        assert!(ids.contains(&node_id_for_path("/progress#1")));
        assert!(ids.contains(&node_id_for_path("/progress/progress-fill")));
        assert!(ids.contains(&node_id_for_path("/progress#1/progress-fill")));

        // accesskit_consumer принимает обновление без паники.
        let _tree = Tree::new(update, true);
    }

    #[test]
    fn empty_key_root_with_toast_container() {
        // Тост-контейнер (light-fw-ui): корень с ключом `""`, внутри —
        // два leaf'а с ключом `"toast"`.
        let toast = |text: &str| {
            VElement::leaf(
                "toast",
                NodeKind::Text {
                    content: text.to_owned(),
                },
            )
        };
        let container =
            VElement::container("", NodeKind::Column, vec![toast("first"), toast("second")])
                .with_tag("div");
        let root = VElement::container("", NodeKind::Column, vec![container]).with_tag("div");
        let update = build_update(&root, None);

        assert_ids_unique(&update);
        assert_child_ids_unique(&update);

        // Тост-контейнер существует как отдельный узел (не сливается с корнем).
        let root_id = update.tree.as_ref().expect("tree info").root;
        let (_, root_node) = update
            .nodes
            .iter()
            .find(|(id, _)| *id == root_id)
            .expect("root node");
        assert_eq!(root_node.children().len(), 1);
        let container_id = root_node.children()[0];
        let (_, container_node) = update
            .nodes
            .iter()
            .find(|(id, _)| *id == container_id)
            .expect("container node");
        assert_eq!(container_node.children().len(), 2);
        assert_ne!(root_id, container_id);

        let _tree = Tree::new(update, true);
    }

    #[test]
    fn focus_resolves_duplicate_key_to_first_in_dom_order() {
        let root =
            VElement::container("", NodeKind::Column, vec![progress(), progress()]).with_tag("div");

        // Явный фокус на дублирующийся ключ — первый по DOM-порядку.
        let update = build_update(&root, Some("progress"));
        assert_eq!(update.focus, node_id_for_path("/progress"));

        let update = build_update(&root, Some("progress-fill"));
        assert_eq!(update.focus, node_id_for_path("/progress/progress-fill"));

        // Неизвестный ключ — откат к initial_focus; tabbable нет, значит корень.
        let update = build_update(&root, Some("no-such-key"));
        assert_eq!(update.focus, node_id_for_path(""));
    }
}
