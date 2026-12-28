/// Текстовое содержимое берётся только из `NodeKind::Text`; у контейнеров
/// `text = null`, а `tag` — атрибут `tag` элемента (если задан), иначе `null`.
///
/// Дополнительно (аддитивно, 0.25.0 S2.2):
/// * `attrs` — объект `{ "<name>": "<value>" }` со всеми `VElement.attrs`
///   (всегда присутствует; пустой — `{}`), включая атрибуты валидации
///   (`invalid`, `aria-description`), применённые к пропатченному дереву;
/// * для `NodeKind::Select` (`elements-select`) — `value`, `disabled` и
///   `options`: `[{index, key: "<select_key>#option:<i>", label, value, selected}]`.
pub fn serialize_tree(element: &light_vdom::VElement) -> serde_json::Value {
    serialize_tree_inner(element)
}

fn serialize_tree_inner(el: &light_vdom::VElement) -> serde_json::Value {
    use light_vdom::NodeKind;
    let tag = if el.tag.is_empty() {
        None
    } else {
        Some(serde_json::Value::String(el.tag.to_owned()))
    };
    let text = match &el.kind {
        NodeKind::Text { content } => Some(serde_json::Value::String(content.clone())),
        _ => None,
    };
    let attrs: serde_json::Map<String, serde_json::Value> = el
        .attrs
        .iter()
        .map(|(name, value)| ((*name).to_owned(), serde_json::Value::String(value.clone())))
        .collect();
    let children: Vec<serde_json::Value> = el.children.iter().map(serialize_tree_inner).collect();
    let mut obj = serde_json::Map::new();
    obj.insert("key".into(), serde_json::Value::String(el.key.to_owned()));
    obj.insert("tag".into(), tag.unwrap_or(serde_json::Value::Null));
    obj.insert("text".into(), text.unwrap_or(serde_json::Value::Null));
    obj.insert("attrs".into(), serde_json::Value::Object(attrs));
    #[cfg(feature = "elements-select")]
    if let NodeKind::Select {
        value,
        options,
        disabled,
    } = &el.kind
    {
        obj.insert("value".into(), serde_json::Value::String(value.clone()));
        obj.insert("disabled".into(), serde_json::Value::Bool(*disabled));
        let options_json: Vec<serde_json::Value> = options
            .iter()
            .enumerate()
            .map(|(index, option)| {
                serde_json::json!({
                    "index": index,
                    "key": format!("{}#option:{index}", el.key),
                    "label": option.label,
                    "value": option.value,
                    "selected": option.value == *value,
                })
            })
            .collect();
        obj.insert("options".into(), serde_json::Value::Array(options_json));
    }
    obj.insert("children".into(), serde_json::Value::Array(children));
    serde_json::Value::Object(obj)
}

/// ТЗ 0.16.0: сериализует плоское дерево раскладки в JSON для команды
/// `LAYOUT`.
///
/// Раскладка хранится как плоский список [`light_vdom::layout::PlacedNode`] с
/// `children: Vec<usize>` (индексы). Рекурсируем от узла с индексом 0
/// (корень), формируя `{"key":..,"tag":..,"x":..,"y":..,"w":..,"h":..,
/// "children":[...]}`. `tag` берётся из VDOM-дерева по ключу (если найден).
pub fn serialize_layout(
    layout: &light_vdom::layout::Layout,
    tree: Option<&light_vdom::VElement>,
) -> serde_json::Value {
    let nodes = layout.nodes();
    if nodes.is_empty() {
        return serde_json::Value::Null;
    }
    // Корень — узел с key "0" (первый элемент дерева) или индекс 0.
    // В нашей раскладке корень всегда индекс 0.
    serialize_layout_node(nodes, tree, 0, 0)
}

fn serialize_layout_node(
    nodes: &[light_vdom::layout::PlacedNode],
    tree: Option<&light_vdom::VElement>,
    index: usize,
    depth: usize,
) -> serde_json::Value {
    if depth > 100 || index >= nodes.len() {
        return serde_json::Value::Null;
    }
    let node = &nodes[index];
    // Tag: ищем элемент в VDOM по ключу.
    let tag = tree.and_then(|t| t.get(node.key)).and_then(|el| {
        if el.tag.is_empty() {
            None
        } else {
            Some(el.tag.to_owned())
        }
    });
    let rect = node.rect;
    let children: Vec<serde_json::Value> = node
        .children
        .iter()
        .map(|&ci| serialize_layout_node(nodes, tree, ci, depth + 1))
        .collect();
    let mut obj = serde_json::Map::new();
    obj.insert("key".into(), serde_json::Value::String(node.key.to_owned()));
    obj.insert(
        "tag".into(),
        tag.map(serde_json::Value::String)
            .unwrap_or(serde_json::Value::Null),
    );
    obj.insert("x".into(), serde_json::json!(rect.x));
    obj.insert("y".into(), serde_json::json!(rect.y));
    obj.insert("w".into(), serde_json::json!(rect.w));
    obj.insert("h".into(), serde_json::json!(rect.h));
    obj.insert("children".into(), serde_json::Value::Array(children));
    serde_json::Value::Object(obj)
}

/// ТЗ 0.16.0: выполняет поиск элемента по запросу (таг, текст, атрибуты).
///
/// Запрос — JSON-объект вида `{"tag":"button","text":"+1","attr":{"class":"btn"}}`.
/// Поля необязательны; совпадение — точное. Возвращает
/// `{"key":..,"tag":..,"rect":{"x":..,"y":..,"w":..,"h":..}}` или `None`,
/// если элемент не найден.
///
/// Специально для `<select>`: запрос с `"tag":"option"` ищет среди
/// `NodeKind::Select.options` (`text` — метка `label`; `attr` — `label`/
/// `value`/`selected`) и возвращает
/// `{key:"<select_key>#option:<index>", tag:"option", value, selected,
/// rect:<select rect>}` — rect берётся у самого `<select>`, т.к. закрытый
/// попап опций не имеет собственной раскладки.
pub fn find_element(
    tree: &light_vdom::VElement,
    layout: Option<&light_vdom::layout::Layout>,
    query: &str,
) -> Option<serde_json::Value> {
    let q: serde_json::Value = serde_json::from_str(query).ok()?;
    let want_tag = q.get("tag").and_then(|v| v.as_str());
    let want_text = q.get("text").and_then(|v| v.as_str());
    let want_key = q.get("key").and_then(|v| v.as_str());
    let want_role = q.get("role").and_then(|v| v.as_str());
    let want_within = q.get("within").and_then(|v| v.as_str());
    let want_attrs: Vec<(String, String)> = q
        .get("attr")
        .and_then(|a| a.as_object())
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_owned())))
                .collect()
        })
        .unwrap_or_default();

    // `within` — поддерево узла с ключом `within` (включая сам узел); если
    // узла нет — совпадений нет.
    let scope = match want_within {
        Some(key) => tree.get(key)?,
        None => tree,
    };

    if want_tag == Some("option")
        && let Some(found) = find_select_option(scope, layout, want_text, &want_attrs)
    {
        return Some(found);
    }

    for el in scope.descendants() {
        if let Some(want_key) = want_key
            && el.key != want_key
        {
            continue;
        }
        if let Some(want_role) = want_role
            && !role_matches(el, want_role)
        {
            continue;
        }
        if let Some(want_tag) = want_tag
            && el.tag != want_tag
        {
            continue;
        }
        if let Some(want_text) = want_text {
            // Текст узла: у текстовых узлов — собственный `content`; у
            // контейнеров (кнопки, поля) — конкатенация текстовых потомков
            // ВКЛЮЧИТЕЛЬНО через кнопку/поле (их подпись — это текст внутри).
            // Это позволяет искать кнопку по её подписи:
            // `{"tag":"button","text":"+1"}`.
            let mut buf = String::new();
            collect_match_text(el, &mut buf);
            if buf != want_text {
                continue;
            }
        }
        if !want_attrs.is_empty() {
            let all_match = want_attrs
                .iter()
                .all(|(k, v)| el.attr(k) == Some(v.as_str()));
            if !all_match {
                continue;
            }
        }
        // Найдено — собираем ответ с rect из раскладки.
        let tag = if el.tag.is_empty() {
            None
        } else {
            Some(el.tag.to_owned())
        };
        let rect = node_rect(layout, el.key);
        let mut obj = serde_json::Map::new();
        obj.insert("key".into(), serde_json::Value::String(el.key.to_owned()));
        obj.insert(
            "tag".into(),
            tag.map(serde_json::Value::String)
                .unwrap_or(serde_json::Value::Null),
        );
        obj.insert("rect".into(), rect);
        return Some(serde_json::Value::Object(obj));
    }
    None
}

/// Совпадение узла с ролью `want_role` (ТЗ 0.25.0 S2.3): сначала точное
/// `role="..."`-атрибут, иначе семантическая роль по таблице
/// `a11y::roles` (`role_for`, с учётом тега/`NodeKind`/`role`-атрибута).
#[cfg(feature = "a11y")]
fn role_matches(el: &light_vdom::VElement, want_role: &str) -> bool {
    if el.attr("role") == Some(want_role) {
        return true;
    }
    crate::a11y::roles::role_from_name(want_role)
        .is_some_and(|want| crate::a11y::roles::role_for(el) == want)
}

/// Fallback без фичи `a11y`: те же имена ролей, что принимает
/// `a11y::roles::role_from_name` (канонические kebab-case имена).
#[cfg(not(feature = "a11y"))]
fn role_matches(el: &light_vdom::VElement, want_role: &str) -> bool {
    if el.attr("role") == Some(want_role) {
        return true;
    }
    let want = want_role.trim().to_ascii_lowercase();
    role_name_for_element(el).is_some_and(|name| role_name_aliases(&want).contains(&name))
}

/// Каноническое имя роли без `a11y` (зеркало `a11y::roles::{role_for_tag,
/// default_role}` для основных тегов/типов узлов).
#[cfg(not(feature = "a11y"))]
fn role_name_for_element(el: &light_vdom::VElement) -> Option<&'static str> {
    use light_vdom::NodeKind;
    let tag = el.tag;
    match tag {
        "window" => return Some("window"),
        "titlebar" => return Some("titlebar"),
        "div" | "span" => return Some("generic-container"),
        "img" | "image" => return Some("image"),
        "a" | "link" => return Some("link"),
        "h1" | "h2" | "h3" | "h4" | "h5" => return Some("heading"),
        _ => {}
    }
    let name = match &el.kind {
        NodeKind::Window => "window",
        NodeKind::TitleBar => "titlebar",
        NodeKind::Column | NodeKind::Row => "generic-container",
        NodeKind::Text { .. } => "label",
        NodeKind::Button { .. } => "button",
        NodeKind::TextField { masked: true, .. } => "password-input",
        NodeKind::TextField {
            multiline: true, ..
        } => "multiline-textbox",
        NodeKind::TextField { .. } => "textbox",
        #[cfg(feature = "image-support")]
        NodeKind::Image { .. } | NodeKind::RuntimeImage { .. } => "image",
        #[cfg(feature = "elements-checkbox")]
        NodeKind::Checkbox { .. } => "checkbox",
        #[cfg(feature = "elements-radio")]
        NodeKind::Radio { .. } => "radio",
        #[cfg(feature = "elements-select")]
        NodeKind::Select { .. } => "combobox",
        NodeKind::Custom(_) => "generic-container",
    };
    Some(name)
}

/// Синонимы канонического имени роли (включая сам `want`, если он канонический).
#[cfg(not(feature = "a11y"))]
fn role_name_aliases(want: &str) -> &'static [&'static str] {
    match want {
        "generic" | "none" | "presentation" | "generic-container" => {
            &["generic-container", "presentation", "none", "generic"]
        }
        "title-bar" | "titlebar" => &["titlebar"],
        "checkbox" | "check-box" => &["checkbox"],
        "radio" | "radio-button" => &["radio"],
        "radiogroup" | "radio-group" => &["radio-group"],
        "textbox" | "text-input" | "text" => &["textbox"],
        "multiline-textbox" | "textarea" => &["multiline-textbox"],
        "password" | "password-input" => &["password-input"],
        "combobox" | "combo-box" | "select" => &["combobox"],
        "listitem" | "list-item" => &["list-item"],
        "image" | "img" => &["image"],
        other => match other {
            "window" => &["window"],
            "button" => &["button"],
            "link" => &["link"],
            "heading" => &["heading"],
            "label" => &["label"],
            _ => &[],
        },
    }
}

/// Прямоугольник узла из раскладки (нули, если раскладки/узла нет).
fn node_rect(layout: Option<&light_vdom::layout::Layout>, key: &str) -> serde_json::Value {
    layout
        .and_then(|l| l.node(key))
        .map(|n| {
            serde_json::json!({
                "x": n.rect.x,
                "y": n.rect.y,
                "w": n.rect.w,
                "h": n.rect.h,
            })
        })
        .unwrap_or(serde_json::json!({"x": 0, "y": 0, "w": 0, "h": 0}))
}

/// Поиск опции `<select>` (см. [`find_element`]).
#[cfg(feature = "elements-select")]
fn find_select_option(
    tree: &light_vdom::VElement,
    layout: Option<&light_vdom::layout::Layout>,
    want_text: Option<&str>,
    want_attrs: &[(String, String)],
) -> Option<serde_json::Value> {
    use light_vdom::NodeKind;
    for el in tree.descendants() {
        let NodeKind::Select { value, options, .. } = &el.kind else {
            continue;
        };
        for (index, option) in options.iter().enumerate() {
            if let Some(want_text) = want_text
                && option.label != want_text
            {
                continue;
            }
            let selected = option.value == *value;
            let all_match = want_attrs.iter().all(|(key, want)| match key.as_str() {
                "label" => option.label == *want,
                "value" => option.value == *want,
                "selected" => selected.to_string() == want.to_ascii_lowercase(),
                _ => false,
            });
            if !all_match {
                continue;
            }
            let mut obj = serde_json::Map::new();
            obj.insert(
                "key".into(),
                serde_json::Value::String(format!("{}#option:{index}", el.key)),
            );
            obj.insert("tag".into(), serde_json::Value::String("option".to_owned()));
            obj.insert(
                "value".into(),
                serde_json::Value::String(option.value.clone()),
            );
            obj.insert("selected".into(), serde_json::Value::Bool(selected));
            obj.insert("rect".into(), node_rect(layout, el.key));
            return Some(serde_json::Value::Object(obj));
        }
    }
    None
}

/// Без фичи `elements-select` опций в дереве нет.
#[cfg(not(feature = "elements-select"))]
fn find_select_option(
    _tree: &light_vdom::VElement,
    _layout: Option<&light_vdom::layout::Layout>,
    _want_text: Option<&str>,
    _want_attrs: &[(String, String)],
) -> Option<serde_json::Value> {
    None
}

/// Собирает текст поддерева для поиска `FIND`: текстовые узлы дают свой
/// `content`, всё остальное — суммарный текст потомков (включая кнопки/поля,
/// в отличие от [`VElement::collect_plain_text_public`], которая их
/// пропускает). Это нужно, чтобы найти кнопку по её подписи.
fn collect_match_text(el: &light_vdom::VElement, out: &mut String) {
    use light_vdom::NodeKind;
    if let NodeKind::Text { content } = &el.kind {
        out.push_str(content);
        return;
    }
    for child in &el.children {
        collect_match_text(child, out);
    }
}
