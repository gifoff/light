use std::collections::{BTreeMap, BTreeSet};

use toml_edit::{Array, DocumentMut, Item, Value, value};

use crate::error::{Error, Result};

use super::types::{dependencies_table, features_table, multiline_dep_insertion, parse};

/// Добавляет `dep:name` в фичу. Возвращает `true`, если фича была создана.
pub fn add_dep_to_feature(doc: &mut DocumentMut, feature: &str, name: &str) -> Result<bool> {
    let table = features_table(doc)?;
    let existed = table.contains_key(feature);
    let entry = table.entry(feature).or_insert_with(|| value(Array::new()));
    let arr = entry
        .as_array_mut()
        .ok_or_else(|| Error::Manifest(format!("фича `{feature}` не является массивом")))?;
    let token = format!("dep:{name}");
    if !arr.iter().any(|v| v.as_str() == Some(token.as_str())) {
        match multiline_dep_insertion(arr) {
            Some((index, prefix)) => {
                let mut new_value = Value::from(token);
                new_value.decor_mut().set_prefix(prefix);
                // `Array::insert` перезаписывает декорации значения на `" "`/`""`,
                // поэтому используем `insert_formatted`, сохраняющий префикс.
                arr.insert_formatted(index, new_value);
            }
            None => arr.push(token),
        }
    }
    Ok(!existed)
}

/// Граф фич: имя фичи → имена других фич, на которые она ссылается.
///
/// Учитываются только «простые» ссылки на фичи пакета; `dep:`-токены и ссылки
/// на фичи зависимостей (`dep/...`) не считаются ссылками на фичи.
fn feature_graph(doc: &DocumentMut) -> BTreeMap<String, Vec<String>> {
    let mut graph = BTreeMap::new();
    if let Some(features) = doc.get("features").and_then(Item::as_table_like) {
        for (key, item) in features.iter() {
            if let Some(arr) = item.as_array() {
                let refs = arr
                    .iter()
                    .filter_map(|v| v.as_str())
                    .filter(|s| !s.starts_with("dep:") && !s.contains('/'))
                    .map(|s| s.to_string())
                    .collect();
                graph.insert(key.to_string(), refs);
            }
        }
    }
    graph
}

/// Гарантирует, что фича `feature` достижима из `default`: либо она прямо в
/// `default`, либо достижима через цепочку фич, включённых `default`.
///
/// Если `default` отсутствует — создаётся с единственным элементом
/// `[feature]`; если есть, но не покрывает `feature` — `feature` дописывается в
/// конец. Возвращает `true`, если `default` изменён (создан или дополнен),
/// `false` — если фича уже достижима (манифест не трогаем, идемпотентно).
pub fn ensure_feature_reachable_from_default(doc: &mut DocumentMut, feature: &str) -> Result<bool> {
    let graph = feature_graph(doc);
    // Обход от `default`: сама `default` и всё, что она (транзитивно) включает.
    let mut reachable: BTreeSet<String> = BTreeSet::new();
    if let Some(default_refs) = graph.get("default") {
        reachable.insert("default".to_string());
        let mut stack: Vec<String> = default_refs.clone();
        while let Some(f) = stack.pop() {
            if !reachable.insert(f.clone()) {
                continue;
            }
            if let Some(nexts) = graph.get(&f) {
                stack.extend(nexts.iter().cloned());
            }
        }
    }
    if reachable.contains(feature) {
        return Ok(false);
    }
    // Не достижима: создаём/дописываем `default`, чтобы фича включалась по
    // умолчанию, а не оказывалась в «мёртвой» фиче.
    let table = features_table(doc)?;
    let entry = table
        .entry("default")
        .or_insert_with(|| value(Array::new()));
    let arr = entry
        .as_array_mut()
        .ok_or_else(|| Error::Manifest("фича `default` не является массивом".to_string()))?;
    let changed = !arr.iter().any(|v| v.as_str() == Some(feature));
    if changed {
        arr.push(feature.to_string());
    }
    Ok(changed)
}

/// Меняет версию зависимости: строку `name = "0.1"` или поле `version`.
pub fn set_dependency_version(doc: &mut DocumentMut, name: &str, version: &str) -> Result<()> {
    let entry = dependencies_table(doc)?
        .get_mut(name)
        .ok_or_else(|| Error::Manifest(format!("зависимость `{name}` не найдена")))?;
    if entry.is_str() {
        *entry = Item::Value(Value::from(version));
        return Ok(());
    }
    if let Some(table) = entry.as_table_like_mut() {
        table.insert("version", Item::Value(Value::from(version)));
        return Ok(());
    }
    Err(Error::Manifest(format!(
        "не удалось обновить версию зависимости `{name}`"
    )))
}

/// Есть ли фича с таким именем.
pub fn has_feature(text: &str, feature: &str) -> Result<bool> {
    let doc = parse(text)?;
    Ok(doc
        .get("features")
        .and_then(Item::as_table_like)
        .map(|t| t.contains_key(feature))
        .unwrap_or(false))
}

/// Фичи, ссылающиеся на `dep:name`.
pub fn features_containing(text: &str, name: &str) -> Result<Vec<String>> {
    let doc = parse(text)?;
    let token = format!("dep:{name}");
    let mut out = Vec::new();
    if let Some(features) = doc.get("features").and_then(Item::as_table_like) {
        for (key, item) in features.iter() {
            if let Some(arr) = item.as_array()
                && arr.iter().any(|v| v.as_str() == Some(token.as_str()))
            {
                out.push(key.to_string());
            }
        }
    }
    out.sort();
    Ok(out)
}

/// Фичи, включающие какой-либо компонент Light (`dep:light-*`).
///
/// Используется, чтобы подключать новый компонент в существующую
/// агрегирующую фичу (например, `full`), а не плодить отдельные.
pub fn features_with_light_component_dep(text: &str) -> Result<Vec<String>> {
    let doc = parse(text)?;
    let mut out = Vec::new();
    if let Some(features) = doc.get("features").and_then(Item::as_table_like) {
        for (key, item) in features.iter() {
            if let Some(arr) = item.as_array()
                && arr
                    .iter()
                    .any(|v| v.as_str().is_some_and(|s| s.starts_with("dep:light-")))
            {
                out.push(key.to_string());
            }
        }
    }
    out.sort();
    Ok(out)
}

/// Removes candidate features that are already empty after an external
/// `cargo remove` (which empties the feature array before our own edit), and
/// strips their names from all remaining feature arrays, including `default`.
/// `default` itself is never removed. Returns the touched feature names.
pub fn prune_empty_features(doc: &mut DocumentMut, candidates: &[String]) -> Result<Vec<String>> {
    let Some(features) = doc.get_mut("features").and_then(Item::as_table_mut) else {
        return Ok(Vec::new());
    };
    let mut removed: BTreeSet<String> = BTreeSet::new();
    for candidate in candidates {
        if candidate == "default" {
            continue;
        }
        let is_empty = features
            .get(candidate)
            .and_then(Item::as_array)
            .map(|arr| arr.is_empty())
            .unwrap_or(false);
        if is_empty {
            features.remove(candidate);
            removed.insert(candidate.clone());
        }
    }
    if removed.is_empty() {
        return Ok(Vec::new());
    }
    let keys: Vec<String> = features.iter().map(|(k, _)| k.to_string()).collect();
    for key in keys {
        let Some(arr) = features.get_mut(&key).and_then(Item::as_array_mut) else {
            continue;
        };
        let mut i = 0;
        while i < arr.len() {
            if arr
                .get(i)
                .and_then(Value::as_str)
                .is_some_and(|s| removed.contains(s))
            {
                arr.remove(i);
            } else {
                i += 1;
            }
        }
    }
    Ok(removed.into_iter().collect())
}

/// Удаляет зависимость `name` и её `dep:`-токены из всех фич.
///
/// Возвращает имена затронутых фич. Фичи, опустевшие в результате удаления
/// (кроме `default`), также удаляются; изначально пустые фичи сохраняются.
pub fn remove_dependency(doc: &mut DocumentMut, name: &str) -> Result<Vec<String>> {
    if let Some(deps) = doc.get_mut("dependencies").and_then(Item::as_table_mut) {
        deps.remove(name);
    }
    let mut touched = Vec::new();
    let token = format!("dep:{name}");
    let Some(features) = doc.get_mut("features").and_then(Item::as_table_mut) else {
        return Ok(touched);
    };
    let keys: Vec<String> = features.iter().map(|(k, _)| k.to_string()).collect();
    let mut removed_features: BTreeSet<String> = BTreeSet::new();
    for key in keys {
        let Some(arr) = features.get_mut(&key).and_then(Item::as_array_mut) else {
            continue;
        };
        let before = arr.len();
        let mut i = 0;
        while i < arr.len() {
            if arr.get(i).and_then(Value::as_str) == Some(token.as_str()) {
                arr.remove(i);
            } else {
                i += 1;
            }
        }
        if arr.len() != before {
            touched.push(key.clone());
        }
        if arr.len() != before && arr.is_empty() && key != "default" {
            features.remove(&key);
            removed_features.insert(key);
        }
    }
    // Опустевшая из-за удаления фича убирается из таблицы: её имя также
    // удаляем из всех остальных фич (включая `default`), чтобы не ссылаться на
    // несуществующую.
    if !removed_features.is_empty() {
        let keys: Vec<String> = features.iter().map(|(k, _)| k.to_string()).collect();
        for key in keys {
            let Some(arr) = features.get_mut(&key).and_then(Item::as_array_mut) else {
                continue;
            };
            let before = arr.len();
            let mut i = 0;
            while i < arr.len() {
                if arr
                    .get(i)
                    .and_then(Value::as_str)
                    .is_some_and(|s| removed_features.contains(s))
                {
                    arr.remove(i);
                } else {
                    i += 1;
                }
            }
            if arr.len() != before && key == "default" {
                touched.push(key);
            }
        }
    }
    Ok(touched)
}
