use toml_edit::{Array, DocumentMut, Item, Table, Value};

use crate::error::{Error, Result};

/// Ensures a nested table `key` in `parent`, creating it when absent.
fn ensure_table<'a>(parent: &'a mut Table, key: &str) -> Result<&'a mut Table> {
    let entry = parent
        .entry(key)
        .or_insert_with(|| Item::Table(Table::new()));
    entry
        .as_table_mut()
        .ok_or_else(|| Error::Manifest(format!("секция `{key}` не является таблицей")))
}

/// Adds `tags` to `[package.metadata.light.provides] elements` as an idempotent
/// set union: existing order/values and unrelated formatting are preserved,
/// duplicates are skipped. Returns only the newly added tags (in input order);
/// an empty return means the caller must not rewrite the file.
pub fn add_provides_elements(doc: &mut DocumentMut, tags: &[String]) -> Result<Vec<String>> {
    if tags.is_empty() {
        return Ok(Vec::new());
    }
    let package = doc
        .get_mut("package")
        .and_then(Item::as_table_mut)
        .ok_or_else(|| Error::Manifest("секция [package] не является таблицей".to_string()))?;
    let metadata = ensure_table(package, "metadata")?;
    let light = ensure_table(metadata, "light")?;
    let provides = ensure_table(light, "provides")?;

    let mut added: Vec<String> = Vec::new();
    let entry = provides
        .entry("elements")
        .or_insert_with(|| Item::Value(Value::Array(Array::new())));
    let array = entry
        .as_array_mut()
        .ok_or_else(|| Error::Manifest("`elements` в provides не является массивом".to_string()))?;
    let existing: Vec<String> = array
        .iter()
        .filter_map(|v| v.as_str())
        .map(str::to_string)
        .collect();
    for tag in tags {
        if !existing.iter().any(|e| e == tag) && !added.iter().any(|a| a == tag) {
            array.push(Value::from(tag.clone()));
            added.push(tag.clone());
        }
    }
    Ok(added)
}

/// Reads existing `[package.metadata.light.provides] elements` from manifest text.
/// Missing section/array → empty vec; non-array `elements` → error.
pub fn existing_provides_elements(text: &str) -> Result<Vec<String>> {
    let doc = crate::edit::parse(text)?;
    let Some(elements) = doc
        .get("package")
        .and_then(Item::as_table_like)
        .and_then(|package| package.get("metadata"))
        .and_then(Item::as_table_like)
        .and_then(|metadata| metadata.get("light"))
        .and_then(Item::as_table_like)
        .and_then(|light| light.get("provides"))
        .and_then(Item::as_table_like)
        .and_then(|provides| provides.get("elements"))
    else {
        return Ok(Vec::new());
    };
    elements
        .as_array()
        .map(|array| {
            array
                .iter()
                .filter_map(|v| v.as_str())
                .map(str::to_string)
                .collect()
        })
        .ok_or_else(|| Error::Manifest("`elements` в provides не является массивом".to_string()))
}
