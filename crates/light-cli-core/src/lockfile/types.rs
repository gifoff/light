use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::manifest::resolve_dependency_version;
use crate::registry::ComponentRegistry;

use super::project::{collect_project_components, relative_path, resolve_core_version};

/// Enrich components from the local store (best-effort: missing/empty store
/// or unreadable index never fails lock generation).
#[cfg(feature = "archive")]
fn enrich_from_store(components: &mut [LockComponent]) {
    let Ok((root, _)) = crate::store::default_store_root() else {
        return;
    };
    let store = crate::store::Store::open(&root);
    let Ok(entries) = store.list() else {
        return;
    };
    for component in components.iter_mut() {
        let Some(entry) = entries.iter().find(|e| {
            (e.manifest.component == component.name
                && e.manifest.version.to_string() == component.version)
                || e.manifest
                    .crates
                    .iter()
                    .any(|c| c.name == component.name && c.version.to_string() == component.version)
        }) else {
            continue;
        };
        component.format = Some(entry.manifest.pack_format);
        component.pack_sha256 = Some(entry.pack_sha256.clone());
        if let Some(crate_entry) = entry
            .manifest
            .crates
            .iter()
            .find(|c| c.name == component.name && c.version.to_string() == component.version)
        {
            component.sha256 = Some(crate_entry.sha256.clone());
        }
        let sig_path = store.sig_path_pub(&entry.pack_sha256);
        if let Ok(text) = std::fs::read_to_string(&sig_path) {
            for line in text.lines() {
                let t = line.trim();
                if !t.is_empty() && !t.starts_with('#') {
                    component.signature = Some(t.to_string());
                    break;
                }
            }
        }
    }
}

/// Exact resolved package versions from project `Cargo.lock` (empty when
/// absent/unparseable).
fn cargo_lock_versions(project_root: &Path) -> BTreeMap<String, String> {
    let path = project_root.join("Cargo.lock");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return BTreeMap::new();
    };
    let Ok(doc) = text.parse::<toml_edit::DocumentMut>() else {
        return BTreeMap::new();
    };
    let mut out = BTreeMap::new();
    if let Some(pkgs) = doc.get("package").and_then(|i| i.as_array_of_tables()) {
        for table in pkgs {
            if let (Some(name), Some(version)) = (
                table
                    .get("name")
                    .and_then(|i| i.as_str())
                    .map(str::to_string),
                table
                    .get("version")
                    .and_then(|i| i.as_str())
                    .map(str::to_string),
            ) {
                out.insert(name, version);
            }
        }
    }
    out
}

/// Does a version requirement target the current CLI/core major.minor
/// (`0.25` or `0.25.0-alpha` on `0.25.0-alpha.1`)? Used when there is no
/// `Cargo.lock` to record the exact current version instead of `min_version`.
fn req_matches_current(req: &str) -> bool {
    let Ok(current) = semver::Version::parse(crate::metadata::types::LIGHT_CORE_VERSION) else {
        return false;
    };
    let Ok(parsed) = semver::VersionReq::parse(req) else {
        return false;
    };
    let Some(first) = parsed.comparators.first() else {
        return false;
    };
    first.major == current.major && first.minor.unwrap_or(0) == current.minor
}

/// Core version: exact `Cargo.lock` entry (`light-fw-core`, else `light-fw`)
/// when present; otherwise exact current version when the core requirement
/// matches it, else the previous `min_version` resolution.
fn resolve_core_with_cargo_lock(
    project_root: &Path,
    cargo_lock: &BTreeMap<String, String>,
) -> Result<String> {
    if let Some(v) = cargo_lock
        .get("light-fw-core")
        .or_else(|| cargo_lock.get("light-fw"))
    {
        return Ok(v.clone());
    }
    let cargo = project_root.join("Cargo.toml");
    if let Ok(text) = std::fs::read_to_string(&cargo)
        && let Ok(details) = crate::manifest::collect_dependency_details(&text, project_root)
    {
        for name in ["light-fw-core", "light-fw", "light"] {
            if let Some(dep) = details.iter().find(|d| d.name == name)
                && let Some(req) = &dep.version
                && req_matches_current(req)
            {
                return Ok(crate::metadata::types::LIGHT_CORE_VERSION.to_string());
            }
        }
    }
    resolve_core_version(project_root)
}

/// Имя lock-файла в корне проекта.
pub const LOCKFILE_NAME: &str = "light.lock";

/// Заголовок, записываемый в начало файла.
const HEADER: &str = "# light.lock — генерируется автоматически, не редактировать вручную.\n";

/// Current `light.lock` format version (v2).
pub const LOCK_VERSION: u32 = 2;

/// Содержимое `light.lock`.
///
/// Format v2 (written by [`Lockfile::from_project`]): top-level `version`,
/// `core`, `[[component]]` and `[plugins]`. Additive component fields
/// (`format`, `sha256`, `pack_sha256`, `signature`) and dependency `sha256`
/// default to `None` when absent, so v1 files still parse (backward
/// compatibility). `signature` is the base64 Ed25519 signature line stored
/// in the store `.sig` sidecar (not a hash of it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lockfile {
    /// Версия формата.
    pub version: u32,
    /// Версия ядра, под которую зафиксированы компоненты.
    pub core: String,
    /// Зафиксированные компоненты.
    #[serde(rename = "component", default)]
    pub components: Vec<LockComponent>,
    /// Приоритет по тегам элемента при конфликте: тег → победитель (имя крейта).
    ///
    /// Этап 2 Plugin API: когда два установленных компонента предоставляют
    /// один и тот же элемент (`provides.elements`), `light add --force`
    /// фиксирует, какой из них «выигрывает». Секция `[plugins]` в `light.lock`,
    /// например `datepicker = "light-widget-datepicker"`. Старые файлы без
    /// секции разбираются как пустой набор ([`serde::default`](default)).
    #[serde(default)]
    pub plugins: BTreeMap<String, String>,
}

/// Один зафиксированный компонент.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockComponent {
    /// Имя крейта.
    pub name: String,
    /// Версия.
    pub version: String,
    /// Источник: `workspace` | `crates.io` | `vendor`.
    pub source: String,
    /// Путь к локальному компоненту (для `workspace`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Зависимости компонента.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<LockDependency>,
    /// Pack format version (v2, additive; `None` for workspace/crates.io).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<u32>,
    /// Canonical crate-tree sha256 (v2, additive; `None` when unknown).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// Sha256 of the source `.lightpack` object (v2, additive).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack_sha256: Option<String>,
    /// Base64 Ed25519 signature from the store `.sig` sidecar (v2, additive).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
}

/// Зависимость компонента.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockDependency {
    /// Имя крейта.
    pub name: String,
    /// Требование/версия.
    pub version: String,
    /// Sha256 of the dependency crate (v2, additive; `None` when unknown).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

impl Lockfile {
    /// Путь к lock-файлу в проекте.
    pub fn path_in(project_root: &Path) -> PathBuf {
        project_root.join(LOCKFILE_NAME)
    }

    /// Читает lock-файл с диска.
    pub fn read(project_root: &Path) -> Result<Lockfile> {
        let path = Self::path_in(project_root);
        let text = std::fs::read_to_string(&path)?;
        Self::from_toml(&text)
    }

    /// Разбирает lock-файл из TOML-текста.
    pub fn from_toml(text: &str) -> Result<Lockfile> {
        toml_edit::de::from_str(text).map_err(|e| crate::Error::Lockfile(e.to_string()))
    }

    /// Сериализует lock-файл в TOML-текст (с заголовком-комментарием).
    pub fn to_toml(&self) -> Result<String> {
        let body = toml_edit::ser::to_string_pretty(self)?;
        Ok(format!("{HEADER}{body}"))
    }

    /// Записывает lock-файл на диск.
    pub fn write(&self, project_root: &Path) -> Result<()> {
        let path = Self::path_in(project_root);
        std::fs::write(path, self.to_toml()?)?;
        Ok(())
    }

    /// Строит lock-файл из текущего `Cargo.toml` проекта.
    ///
    /// Секция `[plugins]` (приоритеты по тегам) **переносится** из
    /// существующего `light.lock`, если он есть: она не выводится из
    /// `Cargo.toml`, а живёт только в lock-файле и пишется `light add --force`.
    /// Если `light.lock` ещё не существует — приоритетов нет (пустой набор).
    pub fn from_project(project_root: &Path) -> Result<Lockfile> {
        let registry = ComponentRegistry::builtin();
        let cargo_lock = cargo_lock_versions(project_root);
        let core = resolve_core_with_cargo_lock(project_root, &cargo_lock)?;
        let details = collect_project_components(project_root)?;
        let existing_plugins = Self::read(project_root)
            .map(|lf| lf.plugins)
            .unwrap_or_default();

        let mut components = Vec::new();
        for dep in details {
            let info = registry.by_name(&dep.name);
            let fallback = resolve_dependency_version(project_root, &dep.name)?
                .or_else(|| info.map(|i| i.latest_version.clone()))
                .map(|v| v.to_string());
            let version = cargo_lock
                .get(&dep.name)
                .cloned()
                .or_else(|| {
                    dep.version
                        .as_ref()
                        .filter(|req| req_matches_current(req))
                        .map(|_| crate::metadata::types::LIGHT_CORE_VERSION.to_string())
                })
                .or(fallback)
                .unwrap_or_else(|| "0.0.0".to_string());
            let source = if dep.workspace || dep.path.is_some() {
                "workspace"
            } else {
                "crates.io"
            };
            components.push(LockComponent {
                name: dep.name.clone(),
                version,
                source: source.to_string(),
                path: dep.path.as_ref().map(|p| relative_path(project_root, p)),
                dependencies: vec![LockDependency {
                    name: "light-fw-core".to_string(),
                    version: core.clone(),
                    sha256: None,
                }],
                format: None,
                sha256: None,
                pack_sha256: None,
                signature: None,
            });
        }
        components.sort_by(|a, b| a.name.cmp(&b.name));
        #[cfg(feature = "archive")]
        enrich_from_store(&mut components);
        Ok(Lockfile {
            version: LOCK_VERSION,
            core,
            components,
            plugins: existing_plugins,
        })
    }

    /// Фиксирует приоритет по тегу: победителем (владельцем тега) становится
    /// `crate_name`. Этап 2 Plugin API: вызывается при `light add --force`,
    /// когда новый компонент «вытесняет» уже установленный владельца общего
    /// элемента. Повторный вызов перезаписывает прежнего победителя.
    pub fn set_plugin_priority(&mut self, tag: &str, crate_name: &str) {
        self.plugins.insert(tag.to_string(), crate_name.to_string());
    }

    /// Победитель по тегу (если приоритет был зафиксирован).
    pub fn plugin_priority(&self, tag: &str) -> Option<&str> {
        self.plugins.get(tag).map(String::as_str)
    }

    /// Сравнивает set компонентов (имя+версия) с другим lock-файлом.
    pub fn same_components(&self, other: &Lockfile) -> bool {
        let key = |l: &Lockfile| {
            let mut v: Vec<(String, String)> = l
                .components
                .iter()
                .map(|c| (c.name.clone(), c.version.clone()))
                .collect();
            v.sort();
            v
        };
        key(self) == key(other)
    }
}

/// Разница между двумя `light.lock`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LockDiff {
    /// Компоненты, появившиеся в новом lock.
    pub added: Vec<String>,
    /// Компоненты, исчезнувшие из нового lock.
    pub removed: Vec<String>,
    /// Компоненты с изменившейся версией.
    pub changed: Vec<String>,
}

impl LockDiff {
    /// Нет ли изменений.
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.changed.is_empty()
    }

    /// Человекочитаемое описание.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for name in &self.added {
            out.push_str(&format!("  + {name}\n"));
        }
        for name in &self.removed {
            out.push_str(&format!("  - {name}\n"));
        }
        for name in &self.changed {
            out.push_str(&format!("  ~ {name}\n"));
        }
        out
    }
}

/// Сравнивает два lock-файла по составу компонентов и их версиям.
pub fn diff(old: &Lockfile, new: &Lockfile) -> LockDiff {
    use std::collections::BTreeMap;

    let old_map: BTreeMap<&str, &str> = old
        .components
        .iter()
        .map(|c| (c.name.as_str(), c.version.as_str()))
        .collect();
    let new_map: BTreeMap<&str, &str> = new
        .components
        .iter()
        .map(|c| (c.name.as_str(), c.version.as_str()))
        .collect();

    let mut diff = LockDiff::default();
    for (name, version) in &new_map {
        match old_map.get(name) {
            None => diff.added.push((*name).to_string()),
            Some(old_version) if old_version != version => {
                diff.changed.push((*name).to_string());
            }
            Some(_) => {}
        }
    }
    for name in old_map.keys() {
        if !new_map.contains_key(name) {
            diff.removed.push((*name).to_string());
        }
    }
    diff
}
