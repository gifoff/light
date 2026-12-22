use std::collections::BTreeSet;

use crate::check::helpers::is_standard_tag;
use crate::registry::ComponentRegistry;
use crate::scan::ScanResult;

/// Компонент, необходимый проекту (используется в шаблонах).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequiredComponent {
    /// Имя крейта-компонента.
    pub name: String,
}

/// Определяет компоненты, необходимые по результатам сканирования шаблонов.
///
/// Для каждого использованного тега, атрибута и директивы ищет компонент в
/// реестре; результат отсортирован и без дубликатов.
pub fn needed_components(
    scan: &ScanResult,
    registry: &ComponentRegistry,
) -> Vec<RequiredComponent> {
    let mut names: BTreeSet<String> = BTreeSet::new();
    for tag in scan.tags.keys() {
        // Стандартные теги — ядро, компоненты не требуют (иначе после
        // синхронизации реестра `<table>`/`<dialog>` ложно требовали бы
        // `light-fw-ui`).
        if is_standard_tag(tag) {
            continue;
        }
        if let Some(component) = registry.component_for_element(tag) {
            names.insert(component.name.clone());
        }
    }
    for attr in scan.attributes.keys() {
        if let Some(component) = registry.component_for_attribute(attr) {
            names.insert(component.name.clone());
            continue;
        }
        if is_directive(attr)
            && let Some(component) = registry.component_for_directive(attr)
        {
            names.insert(component.name.clone());
        }
    }
    names
        .into_iter()
        .map(|name| RequiredComponent { name })
        .collect()
}

/// Атрибут похож на директиву (`@click`, `v-model`, `:disabled`).
fn is_directive(attr: &str) -> bool {
    attr.starts_with('@') || attr.starts_with(':') || attr.starts_with("v-")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::ScanResult;

    fn scan_with(tags: &[&str], attrs: &[&str]) -> ScanResult {
        let mut scan = ScanResult::default();
        for t in tags {
            scan.tags.insert((*t).to_string(), 1);
        }
        for a in attrs {
            scan.attributes.insert((*a).to_string(), 1);
        }
        scan
    }

    #[test]
    fn resolves_needed_components_from_tags() {
        let registry = ComponentRegistry::builtin();
        let scan = scan_with(&["text", "checkbox", "div"], &[]);
        let needed = needed_components(&scan, &registry);
        let names: Vec<_> = needed.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["light-fw-element-form"],
            "text и div входят в ядро и не сопоставляются с компонентами"
        );
    }

    #[test]
    fn resolves_directives_and_attributes() {
        let registry = ComponentRegistry::builtin();
        let scan = scan_with(&[], &["required", "@validate"]);
        let needed = needed_components(&scan, &registry);
        assert_eq!(needed.len(), 1);
        assert_eq!(needed[0].name, "light-fw-behavior-validation");
    }

    #[test]
    fn no_duplicates_for_shared_component() {
        let registry = ComponentRegistry::builtin();
        let scan = scan_with(&["checkbox", "radio"], &["required"]);
        let needed = needed_components(&scan, &registry);
        assert_eq!(needed.len(), 2, "form + validation, без дублей");
    }

    /// Регрессия S4 (issue #11): после синхронизации `light-fw-ui` в
    /// реестре (`table`/`list` в `elements`) стандартные теги `<table>` и
    /// `<dialog>` не должны требовать компонент, а `<list>` — должен
    /// требовать `light-fw-ui`.
    #[test]
    fn standard_tags_do_not_require_components_but_list_does() {
        let registry = ComponentRegistry::builtin();
        let scan = scan_with(&["table", "dialog"], &[]);
        let needed = needed_components(&scan, &registry);
        assert!(
            needed.is_empty(),
            "standard tags не должны требовать компонент: {needed:?}"
        );

        let scan = scan_with(&["list"], &[]);
        let needed = needed_components(&scan, &registry);
        assert_eq!(
            needed.len(),
            1,
            "<list> требует light-fw-ui (фича widget-list): {needed:?}"
        );
        assert_eq!(needed[0].name, "light-fw-ui");
    }
}
