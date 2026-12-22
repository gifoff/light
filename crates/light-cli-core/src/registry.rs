use std::collections::{BTreeMap, HashMap};

use serde::Deserialize;

use crate::manifest::{ComponentKind, Provides};

/// Встроенная таблица известных компонентов.
///
/// Файл `registry.toml` компилируется в бинарник через `include_str!`, поэтому
/// CLI работает офлайн и не требует сетевого доступа.
const REGISTRY_TOML: &str = include_str!("../registry.toml");

/// Описание одного компонента из реестра.
#[derive(Debug, Clone)]
pub struct ComponentInfo {
    /// Имя крейта-компонента (например, `light-fw-element-form`).
    pub name: String,
    /// Тип компонента.
    pub kind: ComponentKind,
    /// Человекочитаемое имя.
    pub display_name: String,
    /// Последняя известная версия.
    pub latest_version: semver::Version,
    /// Требование к версии ядра.
    pub core_requirement: semver::VersionReq,
    /// Фичи мета-крейта `light-fw`, которые включает компонент.
    pub light_features: Vec<String>,
    /// Что компонент предоставляет (теги, атрибуты, директивы).
    pub provides: Provides,
    /// Фичи крейта → элементы, которые они открывают. Ключ `"default"` —
    /// элементы, доступные при включённых default-фичах зависимости. Пустая
    /// карта — старые реестры: все элементы доступны всегда.
    pub features: BTreeMap<String, Vec<String>>,
}

impl ComponentInfo {
    /// Строка для рекомендации CLI, например `light-fw-element-form ^0.3`.
    pub fn requirement(&self) -> String {
        format!("{} {}", self.name, self.core_requirement)
    }

    /// Фича, открывающая элемент: не-default фича предпочтительнее default.
    /// `None` — элемент не привязан ни к одной фиче (доступен всегда) или отсутствует.
    pub fn feature_for_element(&self, element: &str) -> Option<&str> {
        self.features
            .iter()
            .filter(|(key, _)| key.as_str() != "default")
            .find(|(_, elements)| elements_contains(element, elements))
            .map(|(key, _)| key.as_str())
            .or_else(|| {
                self.features
                    .get("default")
                    .filter(|elements| elements_contains(element, elements))
                    .map(|_| "default")
            })
    }

    /// Доступен ли элемент при данных default-фичах и списке включённых фич.
    /// Если элемент не упомянут в `features` — `true` (всегда доступен).
    /// Если карта `features` пуста — `true` (старое поведение).
    pub fn is_element_enabled(
        &self,
        element: &str,
        default_features: bool,
        enabled_features: &[String],
    ) -> bool {
        // Элемент не привязан ни к одной фиче — всегда доступен.
        let gated = self
            .features
            .iter()
            .any(|(_, elements)| elements_contains(element, elements));
        if !gated {
            return true;
        }
        // Гейтируемый: включён через default-фичи или через явно включённую фичу.
        if default_features
            && self
                .features
                .get("default")
                .is_some_and(|e| elements_contains(element, e))
        {
            return true;
        }
        enabled_features.iter().any(|f| {
            self.features
                .get(f)
                .is_some_and(|e| elements_contains(element, e))
        })
    }

    /// Все не-default фичи с непустыми списками элементов (для `search`).
    /// Порядок — по имени фичи (итерация `BTreeMap`).
    pub fn feature_hints(&self) -> Vec<(&str, &[String])> {
        self.features
            .iter()
            .filter(|(key, elements)| key.as_str() != "default" && !elements.is_empty())
            .map(|(key, elements)| (key.as_str(), elements.as_slice()))
            .collect()
    }
}

/// Содержится ли элемент в списке элементов фичи (сравнение `String` с `&str`).
fn elements_contains(element: &str, elements: &[String]) -> bool {
    elements.iter().any(|e| e == element)
}

/// Реестр компонентов с индексами по элементам, атрибутам и директивам.
#[derive(Debug, Clone)]
pub struct ComponentRegistry {
    components: Vec<ComponentInfo>,
    by_name: HashMap<String, usize>,
    by_element: HashMap<String, usize>,
    by_attribute: HashMap<String, usize>,
    by_directive: HashMap<String, usize>,
}

#[derive(Debug, Deserialize)]
struct RegistryFile {
    #[serde(default)]
    components: Vec<RegistryEntry>,
}

#[derive(Debug, Deserialize)]
struct RegistryEntry {
    name: String,
    kind: ComponentKind,
    #[serde(rename = "display-name")]
    display_name: String,
    version: String,
    core: String,
    #[serde(default, rename = "light-features")]
    light_features: Vec<String>,
    #[serde(default)]
    elements: Vec<String>,
    #[serde(default)]
    attributes: Vec<String>,
    #[serde(default)]
    directives: Vec<String>,
    /// Фичи крейта → элементы (см. [`ComponentInfo::features`]).
    #[serde(default)]
    features: BTreeMap<String, Vec<String>>,
}

impl ComponentRegistry {
    /// Загружает встроенный реестр.
    ///
    /// Встроенный `registry.toml` корректен по построению; если бы он не
    /// разбирался, это ошибка сборки, поэтому здесь допустимо ожидать
    /// успешного разбора.
    pub fn builtin() -> Self {
        Self::from_toml(REGISTRY_TOML).expect("встроенный registry.toml должен разбираться")
    }

    /// Создаёт реестр из TOML-описания.
    pub fn from_toml(text: &str) -> crate::Result<Self> {
        let file: RegistryFile =
            toml_edit::de::from_str(text).map_err(|e| crate::Error::Manifest(e.to_string()))?;
        let mut registry = ComponentRegistry {
            components: Vec::new(),
            by_name: HashMap::new(),
            by_element: HashMap::new(),
            by_attribute: HashMap::new(),
            by_directive: HashMap::new(),
        };
        for entry in file.components {
            let latest_version = semver::Version::parse(&entry.version)
                .map_err(|e| crate::Error::Manifest(format!("invalid version: {e}")))?;
            let core_requirement = semver::VersionReq::parse(&entry.core)
                .map_err(|e| crate::Error::Manifest(format!("invalid core range: {e}")))?;
            let provides = Provides {
                elements: entry.elements,
                attributes: entry.attributes,
                directives: entry.directives,
            };
            registry.insert(ComponentInfo {
                name: entry.name,
                kind: entry.kind,
                display_name: entry.display_name,
                latest_version,
                core_requirement,
                light_features: entry.light_features,
                provides,
                features: entry.features,
            });
        }
        Ok(registry)
    }

    fn insert(&mut self, info: ComponentInfo) {
        let idx = self.components.len();
        for tag in &info.provides.elements {
            self.by_element.insert(tag.clone(), idx);
        }
        for attr in &info.provides.attributes {
            self.by_attribute.insert(attr.clone(), idx);
        }
        for dir in &info.provides.directives {
            self.by_directive.insert(dir.clone(), idx);
        }
        self.by_name.insert(info.name.clone(), idx);
        self.components.push(info);
    }

    /// Все компоненты, известные реестру.
    pub fn all(&self) -> &[ComponentInfo] {
        &self.components
    }

    /// Компонент по имени крейта.
    pub fn by_name(&self, name: &str) -> Option<&ComponentInfo> {
        self.by_name.get(name).map(|&i| &self.components[i])
    }

    /// Компонент, предоставляющий тег.
    pub fn component_for_element(&self, tag: &str) -> Option<&ComponentInfo> {
        self.by_element.get(tag).map(|&i| &self.components[i])
    }

    /// Компонент, предоставляющий атрибут.
    pub fn component_for_attribute(&self, attr: &str) -> Option<&ComponentInfo> {
        self.by_attribute.get(attr).map(|&i| &self.components[i])
    }

    /// Компонент, предоставляющий директиву.
    pub fn component_for_directive(&self, dir: &str) -> Option<&ComponentInfo> {
        self.by_directive.get(dir).map(|&i| &self.components[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_registry_is_valid() {
        let r = ComponentRegistry::builtin();
        assert!(r.all().len() >= 2);
        assert!(r.by_name("light-fw-element-form").is_some());
    }

    #[test]
    fn resolves_elements() {
        let r = ComponentRegistry::builtin();
        let form = r.component_for_element("checkbox").expect("checkbox");
        assert_eq!(form.name, "light-fw-element-form");
        assert!(
            r.component_for_element("text").is_none(),
            "текстовые поля входят в ядро и компонента не требуют"
        );
    }

    #[test]
    fn resolves_attributes_and_directives() {
        let r = ComponentRegistry::builtin();
        assert_eq!(
            r.component_for_attribute("required")
                .map(|c| c.name.as_str()),
            Some("light-fw-behavior-validation")
        );
        assert_eq!(
            r.component_for_directive("@validate")
                .map(|c| c.name.as_str()),
            Some("light-fw-behavior-validation")
        );
    }

    #[test]
    fn unknown_component_is_none() {
        let r = ComponentRegistry::builtin();
        assert!(r.component_for_element("definitely-not-real").is_none());
    }

    /// Старый реестр без поля `features` (или с пустой картой) читается
    /// корректно: `features` пуст, все элементы считаются доступными.
    #[test]
    fn old_registry_without_features_is_empty_and_everything_enabled() {
        let toml = r#"
            [[components]]
            name = "light-fw-ui"
            kind = "widget"
            display-name = "UI Widgets"
            version = "0.24.0"
            core = "^0.24"
            elements = ["tooltip", "progress"]
        "#;
        let r = ComponentRegistry::from_toml(toml).expect("parse old registry");
        let ui = r.by_name("light-fw-ui").expect("ui");
        assert!(ui.features.is_empty());
        // Нет фич → элементы всегда доступны.
        assert!(ui.is_element_enabled("tooltip", false, &[]));
        assert!(ui.is_element_enabled("progress", false, &[]));
        // Непривязанные элементы не имеют фичи.
        assert!(ui.feature_for_element("tooltip").is_none());
        assert!(ui.feature_hints().is_empty());
    }

    /// Новый реестр с `features`: методы `feature_for_element` /
    /// `is_element_enabled` / `feature_hints` работают по §1 TSD.
    #[test]
    fn new_registry_with_features_works() {
        let toml = r#"
            [[components]]
            name = "light-fw-ui"
            kind = "widget"
            display-name = "UI Widgets"
            version = "0.24.0"
            core = "^0.24"
            elements = ["tooltip", "progress", "table", "list"]
            features = { default = ["progress"], widget-progress = ["progress"], widget-table = ["table"], widget-list = ["list"] }
        "#;
        let r = ComponentRegistry::from_toml(toml).expect("parse new registry");
        let ui = r.by_name("light-fw-ui").expect("ui");
        assert!(!ui.features.is_empty());

        // feature_for_element: не-default фича предпочтительнее default.
        assert_eq!(ui.feature_for_element("progress"), Some("widget-progress"));
        assert_eq!(ui.feature_for_element("list"), Some("widget-list"));
        assert_eq!(ui.feature_for_element("table"), Some("widget-table"));
        // tooltip не привязан ни к одной фиче → None.
        assert!(ui.feature_for_element("tooltip").is_none());

        // is_element_enabled: progress включён через default.
        assert!(ui.is_element_enabled("progress", true, &[]));
        // progress выключен (default off, feature не включена) → недоступен.
        assert!(!ui.is_element_enabled("progress", false, &[]));
        // progress с явной фичей widget-progress → доступен.
        assert!(ui.is_element_enabled("progress", false, &["widget-progress".to_string()]));
        // list недоступен без widget-list, доступен с ней.
        assert!(!ui.is_element_enabled("list", true, &[]));
        assert!(ui.is_element_enabled("list", true, &["widget-list".to_string()]));
        // tooltip всегда доступен.
        assert!(ui.is_element_enabled("tooltip", false, &[]));

        // feature_hints: только не-default фичи с непустыми списками, по имени.
        let hints = ui.feature_hints();
        let list = vec!["list".to_string()];
        let progress = vec!["progress".to_string()];
        let table = vec!["table".to_string()];
        let expected: Vec<(&str, &[String])> = vec![
            ("widget-list", &list),
            ("widget-progress", &progress),
            ("widget-table", &table),
        ];
        assert_eq!(hints, expected);
    }

    /// Регрессия FIX14: workspace-компоненты bundled-реестра (`light-fw-*`)
    /// обязаны трекить версию рабочего пространства: `version` равен версии
    /// крейта cli-core (`env!("CARGO_PKG_VERSION")`), а `core` — `^0.<minor>`.
    /// `light-widget-datepicker` — внешний крейт (examples/plugin-demo,
    /// 0.1.0/^0.24): его version/core зеркалят собственный манифест, поэтому
    /// он исключён из assert-ов ниже.
    #[test]
    fn bundled_registry_versions_track_workspace() {
        let workspace_version =
            semver::Version::parse(env!("CARGO_PKG_VERSION")).expect("workspace version");
        let expected_core = semver::VersionReq::parse(&format!("^0.{}", workspace_version.minor))
            .expect("core requirement");

        // Компоненты workspace, которые обязаны совпадать с версией workspace.
        let covered = [
            "light-fw-element-form",
            "light-fw-behavior-validation",
            "light-fw-ui",
            "light-fw-icons",
        ];
        let r = ComponentRegistry::builtin();
        for name in covered {
            let entry = r.by_name(name).expect("bundled component");
            assert_eq!(
                entry.latest_version, workspace_version,
                "{name}: version must track the workspace version"
            );
            assert_eq!(
                entry.core_requirement, expected_core,
                "{name}: core must track the workspace minor"
            );
        }

        // Дрейф-гард: новый workspace-компонент (`light-fw-*`), появившийся в
        // registry.toml, но не добавленный в covered set выше, должен падать
        // тестом, чтобы его сразу добавили в covered set.
        for entry in r.all() {
            if entry.name.starts_with("light-fw-") && !covered.contains(&entry.name.as_str()) {
                panic!(
                    "новый компонент воркспейса в registry.toml: добавь в covered set теста bundled_registry_versions_track_workspace: {}",
                    entry.name
                );
            }
        }

        // Дрейф-гард (FIX14): любой workspace-крейт с `[package.metadata.light]`
        // обязан объявлять `core == "^0.<minor>"` — предотвращает рассинхрон
        // registry/manifest (устаревшее `core = "^0.17"` в
        // `light-fw-element-form`).
        // `CARGO_MANIFEST_DIR` — `crates/light-cli-core`, т.е. каталог
        // `crates` находится на уровень выше.
        let crates_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        let entries = std::fs::read_dir(&crates_dir).expect("crates dir");
        for entry in entries {
            let entry = entry.expect("dir entry");
            let cargo = entry.path().join("Cargo.toml");
            if !cargo.is_file() {
                continue;
            }
            let text = std::fs::read_to_string(&cargo).expect("Cargo.toml");
            let manifest: CrateManifestProbe =
                toml_edit::de::from_str(&text).expect("valid Cargo.toml");
            let Some(package) = manifest.package.as_ref() else {
                continue;
            };
            let Some(name) = package.name.as_deref() else {
                continue;
            };
            let Some(light) = package.metadata.as_ref().and_then(|m| m.light.as_ref()) else {
                continue;
            };
            assert_eq!(
                light.core.as_deref(),
                Some(format!("^0.{}", workspace_version.minor).as_str()),
                "{name}: [package.metadata.light] core must track the workspace minor"
            );

            // Дрейф-гард (S4): registry-запись компонента должна совпадать с
            // манифестом workspace-крейта: множество `elements` равно
            // `provides.elements`, а `features` — с `[features]` Cargo.toml.
            let Some(entry) = r.by_name(name) else {
                continue;
            };
            let elements = light
                .provides
                .as_ref()
                .map(|p| p.elements.clone())
                .unwrap_or_default();
            let registry_elements: std::collections::BTreeSet<&str> =
                entry.provides.elements.iter().map(|s| s.as_str()).collect();
            let manifest_elements: std::collections::BTreeSet<&str> =
                elements.iter().map(|s| s.as_str()).collect();
            assert_eq!(
                registry_elements, manifest_elements,
                "{name}: registry elements must match [package.metadata.light.provides].elements"
            );
            // Фичи проверяются только если реестр их объявляет (старые
            // компоненты с пустым `features` не требуют проверки).
            if !entry.features.is_empty() {
                let manifest_features = &manifest.features;
                for key in entry.features.keys() {
                    assert!(
                        manifest_features.contains_key(key),
                        "{name}: registry feature `{key}` must exist in [features]"
                    );
                }
                for (key, feature_elements) in &entry.features {
                    for el in feature_elements {
                        assert!(
                            registry_elements.contains(el.as_str()),
                            "{name}: feature `{key}` element `{el}` must be in registry elements"
                        );
                        assert!(
                            manifest_elements.contains(el.as_str()),
                            "{name}: feature `{key}` element `{el}` must be in provides.elements"
                        );
                    }
                }
                // `features["default"]` равно объединению `features[f]` по всем
                // `f` из `[features].default` (фичи без registry-записи — пусто).
                if let Some(default_list) = entry.features.get("default") {
                    let default_names: Vec<&String> = manifest_features
                        .get("default")
                        .map(|def| def.iter().collect())
                        .unwrap_or_default();
                    let mut union: std::collections::BTreeSet<&str> =
                        std::collections::BTreeSet::new();
                    for f in &default_names {
                        if let Some(els) = entry.features.get(*f) {
                            for el in els {
                                union.insert(el.as_str());
                            }
                        }
                    }
                    let registry_default: std::collections::BTreeSet<&str> =
                        default_list.iter().map(|s| s.as_str()).collect();
                    assert_eq!(
                        registry_default, union,
                        "{name}: registry features[\"default\"] must equal the union of features[f] for f in [features].default"
                    );
                }
            }
        }
    }

    /// Проби для разбора `Cargo.toml`: имя пакета, `[package.metadata.light]`
    /// (`core`, `provides.elements`) и `[features]`.
    #[derive(Debug, Deserialize)]
    struct CrateManifestProbe {
        #[serde(default)]
        package: Option<CrateManifestPackage>,
        #[serde(default)]
        features: BTreeMap<String, Vec<String>>,
    }

    #[derive(Debug, Deserialize)]
    struct CrateManifestPackage {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        metadata: Option<CrateManifestMetadata>,
    }

    #[derive(Debug, Deserialize)]
    struct CrateManifestMetadata {
        #[serde(default)]
        light: Option<CrateManifestLight>,
    }

    #[derive(Debug, Deserialize)]
    struct CrateManifestLight {
        #[serde(default)]
        core: Option<String>,
        #[serde(default)]
        provides: Option<CrateManifestProvides>,
    }

    #[derive(Debug, Deserialize)]
    struct CrateManifestProvides {
        #[serde(default)]
        elements: Vec<String>,
    }
}
