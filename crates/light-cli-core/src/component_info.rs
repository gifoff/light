//! ТЗ 0.25.0 S2.6b-1: метаданные компонента для `light info` и
//! обогащённого `light search`.
//!
//! [`ComponentInfoView`] — чистая serde-структура, объединяющая данные
//! встроенного реестра, версии ядра проекта и данных удалённого реестра
//! (`RemoteRegistry::latest_version_with` / `owners` / `versions`).
//! Текстовый и JSON-вывод — только в бинарнике CLI.

use std::path::Path;

use crate::compatibility::{core_matches, project_core_or_cli};
use crate::fetch::RemoteRegistry;
use crate::registry::ComponentRegistry;
use crate::search::FeatureHint;

/// Вид метаданных компонента (встроенный реестр + данные реестра).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ComponentInfoView {
    /// Имя крейта.
    pub name: String,
    /// Версия (из реестра, если доступно; иначе из встроенного реестра).
    pub version: Option<String>,
    /// Описание (из встроенного реестра).
    pub description: Option<String>,
    /// Официальный компонент (owner содержит "gifoff").
    pub official: bool,
    /// Ссылка на страницу крейта.
    pub link: Option<String>,
    /// Совместим ли с ядром проекта (`None` — неизвестно).
    pub compatible: Option<bool>,
    /// Требование к версии ядра (из встроенного реестра).
    pub required_core: Option<String>,
    /// Версия ядра проекта (если известна).
    pub project_core: Option<String>,
    /// Фичи мета-крейта `light-fw`, которые включает компонент.
    pub light_features: Vec<String>,
    /// Фиче-подсказки из встроенного реестра.
    pub feature_hints: Vec<FeatureHint>,
    /// Элементы, которые предоставляет компонент.
    pub elements: Vec<String>,
    /// Атрибуты, которые предоставляет компонент.
    pub attributes: Vec<String>,
    /// Директивы, которые предоставляет компонент.
    pub directives: Vec<String>,
    /// Размер `.crate`-архива в байтах (из API; `None`, если неизвестно).
    pub size_bytes: Option<u64>,
}

impl ComponentInfoView {
    /// Строит вид компонента, известного встроенному реестру.
    ///
    /// Удалённые данные (`latest_version_with`, `owners`, `versions`) —
    /// опциональны: при сетевой ошибке или недоступности данных (офлайн-режим,
    /// реестр без метода) вид строится по встроенному реестру. Возвращает
    /// `None`, если имя неизвестно реестру.
    pub fn from_registry(
        registry: &ComponentRegistry,
        name: &str,
        project_root: &Path,
        remote: &dyn RemoteRegistry,
        include_pre: bool,
        registry_url: &str,
    ) -> Option<Self> {
        let info = registry.by_name(name)?;

        // Версия: реестр предпочтительнее встроенного реестра.
        let version = remote
            .latest_version_with(name, include_pre)
            .ok()
            .flatten()
            .unwrap_or_else(|| info.latest_version.clone());

        // Размер: `crate_size` выбранной версии (той, что стала `version`).
        let size_bytes = remote
            .versions(name, include_pre)
            .ok()
            .into_iter()
            .flatten()
            .find(|v| v.version == version)
            .and_then(|v| v.crate_size);

        // Официальный: по owners, если они получены и не пусты; встроенный
        // реестр — first-party (все крейты проекта Light), поэтому по
        // умолчанию — official.
        let official = match remote.owners(name).ok() {
            Some(list) if !list.is_empty() => list.iter().any(|o| o == "gifoff"),
            _ => true,
        };

        // Совместимость с ядром проекта (ядро проекта, иначе версия CLI).
        let project_core = project_core_or_cli(project_root);
        let compatible = project_core
            .as_ref()
            .map(|core| core_matches(&info.core_requirement, core));

        Some(Self {
            name: info.name.clone(),
            version: Some(version.to_string()),
            description: Some(info.display_name.clone()),
            official,
            link: Some(format!(
                "{}/crates/{}",
                registry_url.trim_end_matches('/'),
                info.name
            )),
            compatible,
            required_core: Some(info.core_requirement.to_string()),
            project_core: project_core.map(|v| v.to_string()),
            light_features: info.light_features.clone(),
            feature_hints: crate::search::feature_hints_for(&info.name),
            elements: info.provides.elements.clone(),
            attributes: info.provides.attributes.clone(),
            directives: info.provides.directives.clone(),
            size_bytes,
        })
    }

    /// Строит вид компонента, неизвестного встроенному реестру, по данным
    /// удалённого реестра. Возвращает `None`, если реестр не знает этот крейт
    /// (404 или сетевая ошибка).
    pub fn from_remote(
        name: &str,
        remote: &dyn RemoteRegistry,
        include_pre: bool,
        registry_url: &str,
    ) -> Option<Self> {
        let version = remote
            .latest_version_with(name, include_pre)
            .ok()
            .flatten()?;
        let official = remote
            .owners(name)
            .ok()
            .into_iter()
            .flatten()
            .any(|o| o == "gifoff");
        let size_bytes = remote
            .versions(name, include_pre)
            .ok()
            .into_iter()
            .flatten()
            .find(|v| v.version == version)
            .and_then(|v| v.crate_size);
        Some(Self {
            name: name.to_string(),
            version: Some(version.to_string()),
            description: None,
            official,
            link: Some(format!(
                "{}/crates/{}",
                registry_url.trim_end_matches('/'),
                name
            )),
            compatible: None,
            required_core: None,
            project_core: None,
            light_features: Vec::new(),
            feature_hints: Vec::new(),
            elements: Vec::new(),
            attributes: Vec::new(),
            directives: Vec::new(),
            size_bytes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Error;
    use crate::fetch::RegistryVersion;
    use crate::metadata::LIGHT_CORE_VERSION;
    use crate::registry::ComponentRegistry;
    use std::path::Path;

    /// Мока удалённого реестра: фиксированные данные либо единая сетевая
    /// ошибка.
    struct MockRemote {
        version: Option<semver::Version>,
        owners: Option<Vec<String>>,
        versions: Option<Vec<RegistryVersion>>,
        error: bool,
    }

    impl MockRemote {
        fn new(
            version: Option<semver::Version>,
            owners: Option<Vec<String>>,
            versions: Option<Vec<RegistryVersion>>,
        ) -> Self {
            Self {
                version,
                owners,
                versions,
                error: false,
            }
        }

        fn with_error(mut self) -> Self {
            self.error = true;
            self
        }
    }

    impl RemoteRegistry for MockRemote {
        fn latest_version_with(
            &self,
            _name: &str,
            _include_pre: bool,
        ) -> crate::Result<Option<semver::Version>> {
            if self.error {
                return Err(Error::Offline("mock: network".to_string()));
            }
            Ok(self.version.clone())
        }

        fn owners(&self, _name: &str) -> crate::Result<Vec<String>> {
            if self.error {
                return Err(Error::Offline("mock: network".to_string()));
            }
            Ok(self.owners.clone().unwrap_or_default())
        }

        fn versions(&self, _name: &str, _include_pre: bool) -> crate::Result<Vec<RegistryVersion>> {
            if self.error {
                return Err(Error::Offline("mock: network".to_string()));
            }
            Ok(self.versions.clone().unwrap_or_default())
        }
    }

    /// Пустой временный каталог без `Cargo.toml` (ядро проекта неизвестно →
    /// fallback на версию CLI).
    fn scratch_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "light-component-info-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn view_for_known(remote: &MockRemote, project_root: &Path) -> Option<ComponentInfoView> {
        let registry = ComponentRegistry::builtin();
        ComponentInfoView::from_registry(
            &registry,
            "light-fw-element-form",
            project_root,
            remote,
            false,
            "https://crates.io",
        )
    }

    #[test]
    fn builder_known_with_remote_data() {
        let remote = MockRemote::new(
            Some(semver::Version::new(0, 24, 0)),
            Some(vec!["gifoff".to_string()]),
            Some(vec![RegistryVersion {
                version: semver::Version::new(0, 24, 0),
                yanked: false,
                crate_size: Some(12345),
            }]),
        );
        let dir = scratch_dir("known");
        let view = view_for_known(&remote, &dir).expect("known component");
        assert_eq!(view.name, "light-fw-element-form");
        assert_eq!(view.version.as_deref(), Some("0.24.0"));
        assert_eq!(view.description.as_deref(), Some("Form elements"));
        assert!(view.official, "gifoff в owners");
        assert_eq!(
            view.link.as_deref(),
            Some("https://crates.io/crates/light-fw-element-form")
        );
        assert_eq!(view.required_core.as_deref(), Some("^0.25"));
        assert_eq!(view.size_bytes, Some(12345));
        assert_eq!(view.elements, vec!["select", "checkbox", "radio", "option"]);
        assert!(!view.light_features.is_empty());
        // `light-fw-element-form` — только default-фича → не-default подсказок нет.
        assert_eq!(
            view.feature_hints,
            crate::search::feature_hints_for("light-fw-element-form")
        );
        assert!(view.feature_hints.is_empty());
        // Проект без ядра → ядро = версия CLI, совместимо с ^0.24.
        assert_eq!(view.project_core.as_deref(), Some(LIGHT_CORE_VERSION));
        assert_eq!(view.compatible, Some(true));
    }

    #[test]
    fn builder_unknown_name_returns_none() {
        let remote = MockRemote::new(None, None, None);
        let dir = scratch_dir("unknown");
        let registry = ComponentRegistry::builtin();
        assert!(
            ComponentInfoView::from_registry(
                &registry,
                "nope",
                &dir,
                &remote,
                false,
                "https://crates.io",
            )
            .is_none()
        );
        assert!(
            view_for_known(&remote, &dir).is_some(),
            "известный крейт — Some"
        );
        assert!(
            ComponentInfoView::from_remote("nope", &remote, false, "https://crates.io").is_none()
        );
    }

    #[test]
    fn builder_fallback_on_network_error() {
        // Сетевая ошибка → вид строится по встроенному реестру.
        let remote = MockRemote::new(None, None, None).with_error();
        let dir = scratch_dir("neterr");
        let view = view_for_known(&remote, &dir).expect("known component");
        assert_eq!(view.version.as_deref(), Some("0.25.0-alpha.1"));
        assert_eq!(view.size_bytes, None, "размер неизвестен без сети");
        assert!(view.official, "встроенный реестр — first-party");
        assert_eq!(view.required_core.as_deref(), Some("^0.25"));
    }

    #[test]
    fn builder_incompatible_with_old_project_core() {
        // Проект с ядром 0.23.0 против требования ^0.25 → несовместимо.
        let dir = scratch_dir("old-core");
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [dependencies]\nlight-fw = \"0.23.0\"\n",
        )
        .expect("write Cargo.toml");
        let remote = MockRemote::new(None, None, None);
        let view = view_for_known(&remote, &dir).expect("known component");
        assert_eq!(view.compatible, Some(false));
        assert_eq!(view.project_core.as_deref(), Some("0.23.0"));
        assert_eq!(view.required_core.as_deref(), Some("^0.25"));
    }

    #[test]
    fn builder_remote_only_view() {
        let remote = MockRemote::new(
            Some(semver::Version::new(1, 2, 3)),
            Some(vec!["someone-else".to_string()]),
            Some(vec![RegistryVersion {
                version: semver::Version::new(1, 2, 3),
                yanked: false,
                crate_size: None,
            }]),
        );
        let view = ComponentInfoView::from_remote(
            "light-unknown-crate",
            &remote,
            false,
            "https://crates.io",
        )
        .expect("remote crate");
        assert_eq!(view.version.as_deref(), Some("1.2.3"));
        assert!(!view.official, "gifoff нет в owners");
        assert_eq!(
            view.link.as_deref(),
            Some("https://crates.io/crates/light-unknown-crate")
        );
        assert_eq!(view.compatible, None);
        assert_eq!(view.required_core, None);
        assert_eq!(view.project_core, None);
        assert!(view.light_features.is_empty());
        assert!(view.elements.is_empty());
        assert!(view.attributes.is_empty());
        assert!(view.directives.is_empty());
        assert_eq!(view.size_bytes, None);
    }

    #[test]
    fn builder_remote_404_returns_none() {
        // Крейт не найден в реестре (Ok(None)) → None.
        let remote = MockRemote::new(None, None, None);
        assert!(
            ComponentInfoView::from_remote("nope", &remote, false, "https://crates.io").is_none()
        );
    }
}
