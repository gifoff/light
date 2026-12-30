use std::path::{Path, PathBuf};

use super::helpers::DependencyEntry;
use super::helpers::{is_component_crate_name, relative_to};
#[cfg(feature = "archive")]
use super::sources::ComponentSource;
use super::types::{CratesIoRegistry, RemoteRegistry, ResolvedComponent, SourceKind};
use crate::error::{Error, Result};
use crate::manifest::{
    DepDetail, Provides, absolute, find_workspace_root, parse_manifest_from_text, read_cargo_toml,
    read_package_name_from_text, read_package_version, read_workspace_dependencies,
};
use crate::registry::ComponentRegistry;
/// Каталог разрешения компонентов для проекта.
pub struct Catalog {
    project_root: PathBuf,
    workspace_root: Option<PathBuf>,
    vendor_dir: Option<PathBuf>,
    offline: bool,
    registry: ComponentRegistry,
    remote: Box<dyn RemoteRegistry>,
    /// Учитывать pre-release версии при выборе последней версии из
    /// remote-реестра (`--pre`).
    include_pre: bool,
    /// Pack source directory (`LIGHT_PACKS` or `<project>/packs`).
    pack_dir: Option<PathBuf>,
    /// Pack pubkey (`LIGHT_PACK_PUBKEY`).
    pubkey: Option<Vec<u8>>,
    /// Store root (`LIGHT_STORE` or default store root).
    store_root: Option<PathBuf>,
}

#[cfg(feature = "archive")]
fn local_source_defaults(
    project_root: &Path,
) -> (Option<PathBuf>, Option<Vec<u8>>, Option<PathBuf>) {
    let pack_dir = std::env::var("LIGHT_PACKS")
        .ok()
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            let candidate = project_root.join("packs");
            candidate.is_dir().then_some(candidate)
        });
    let pubkey = super::sources::pubkey_from_env();
    let store_root = crate::store::default_store_root()
        .ok()
        .map(|(root, _)| root);
    (pack_dir, pubkey, store_root)
}

#[cfg(not(feature = "archive"))]
fn local_source_defaults(
    _project_root: &Path,
) -> (Option<PathBuf>, Option<Vec<u8>>, Option<PathBuf>) {
    (None, None, None)
}

impl Catalog {
    /// Создаёт каталог для проекта, автоматически находя workspace и `vendor/`.
    pub fn discover(project_root: &Path, offline: bool) -> Self {
        Self::with_remote(project_root, offline, Box::new(CratesIoRegistry))
    }

    /// Создаёт каталог для проекта, автоматически находя workspace и
    /// `vendor/`; при выборе версии из remote-реестра учитывает
    /// pre-release (`include_pre`).
    pub fn discover_with_pre(project_root: &Path, offline: bool, include_pre: bool) -> Self {
        Self::with_remote_pre(
            project_root,
            offline,
            Box::new(CratesIoRegistry),
            include_pre,
        )
    }

    /// Создаёт каталог с подменяемым источником crates.io (для тестов и
    /// встраивания).
    pub fn with_remote(
        project_root: &Path,
        offline: bool,
        remote: Box<dyn RemoteRegistry>,
    ) -> Self {
        Self::with_remote_pre(project_root, offline, remote, false)
    }

    /// Создаёт каталог с подменяемым источником crates.io, включая
    /// pre-release версии при выборе версии из remote-реестра.
    pub fn with_remote_pre(
        project_root: &Path,
        offline: bool,
        remote: Box<dyn RemoteRegistry>,
        include_pre: bool,
    ) -> Self {
        let project_root = absolute(project_root);
        let vendor = project_root.join("vendor");
        let (pack_dir, pubkey, store_root) = local_source_defaults(&project_root);
        Self {
            workspace_root: find_workspace_root(&project_root),
            vendor_dir: vendor.is_dir().then_some(vendor),
            project_root,
            offline,
            registry: ComponentRegistry::builtin(),
            remote,
            include_pre,
            pack_dir,
            pubkey,
            store_root,
        }
    }

    /// Catalog with explicit local sources (pack/store) for tests and embedding.
    pub fn with_local_sources(
        project_root: &Path,
        offline: bool,
        remote: Box<dyn RemoteRegistry>,
        include_pre: bool,
        pack_dir: Option<PathBuf>,
        pubkey: Option<Vec<u8>>,
        store_root: Option<PathBuf>,
    ) -> Self {
        let mut catalog = Self::with_remote_pre(project_root, offline, remote, include_pre);
        catalog.pack_dir = pack_dir;
        catalog.pubkey = pubkey;
        catalog.store_root = store_root;
        catalog
    }

    /// Встроенный реестр.
    pub fn registry(&self) -> &ComponentRegistry {
        &self.registry
    }

    /// Разрешает компонент по имени.
    pub fn resolve(&self, name: &str) -> Result<ResolvedComponent> {
        if let Some(component) = self.resolve_local(name)? {
            return Ok(component);
        }
        self.resolve_remote(name)
    }

    /// Разрешает компонент только среди локальных источников, без сети:
    /// workspace -> vendor -> pack (materialized into store) -> store.
    pub fn resolve_local(&self, name: &str) -> Result<Option<ResolvedComponent>> {
        if let Some(component) = self.resolve_workspace(name)? {
            return Ok(Some(component));
        }
        if let Some(component) = self.resolve_vendor(name)? {
            return Ok(Some(component));
        }
        if let Some(component) = self.resolve_pack(name)? {
            return Ok(Some(component));
        }
        self.resolve_store(name)
    }

    /// Pack candidate without materializing (for search/info).
    pub fn resolve_pack_candidate(
        &self,
        name: &str,
    ) -> Result<Option<super::sources::SourceCandidate>> {
        #[cfg(feature = "archive")]
        {
            let Some(dir) = &self.pack_dir else {
                return Ok(None);
            };
            super::sources::PackSource::new(dir, self.pubkey.clone()).resolve(name)
        }
        #[cfg(not(feature = "archive"))]
        {
            let _ = name;
            Ok(None)
        }
    }

    /// Pack resolution: verify, then materialize via `Store::install_pack`
    /// when a store root is available; returns a Store-sourced component.
    fn resolve_pack(&self, name: &str) -> Result<Option<ResolvedComponent>> {
        #[cfg(feature = "archive")]
        {
            let Some(candidate) = self.resolve_pack_candidate(name)? else {
                return Ok(None);
            };
            let Some(store_root) = &self.store_root else {
                super::log::log_stage("pack", name, candidate.bytes, true, "install", "ok", 0);
                eprintln!("light: warning: pack found but no store root; pack not materialized");
                return Ok(None);
            };
            let Some(pack_path) = &candidate.pack_path else {
                return Ok(None);
            };
            let Some(pubkey) = &self.pubkey else {
                return Ok(None);
            };
            let start = std::time::Instant::now();
            match crate::store::Store::open(store_root).install_pack(pack_path, pubkey) {
                Ok(report) => {
                    super::log::log_stage(
                        "pack",
                        name,
                        candidate.bytes,
                        report.skipped,
                        "install",
                        "ok",
                        start.elapsed().as_millis() as u64,
                    );
                    if let Some(store_candidate) = self.resolve_store(name)? {
                        return Ok(Some(store_candidate));
                    }
                    Ok(Some(self.resolved_from_candidate(&candidate)))
                }
                Err(e) => {
                    super::log::log_stage(
                        "pack",
                        name,
                        candidate.bytes,
                        true,
                        "install",
                        "failed",
                        start.elapsed().as_millis() as u64,
                    );
                    eprintln!("light: warning: pack install failed: {e}");
                    Ok(None)
                }
            }
        }
        #[cfg(not(feature = "archive"))]
        {
            let _ = name;
            Ok(None)
        }
    }

    /// Store resolution (no network).
    pub fn resolve_store(&self, name: &str) -> Result<Option<ResolvedComponent>> {
        #[cfg(feature = "archive")]
        {
            let Some(root) = &self.store_root else {
                return Ok(None);
            };
            let Some(candidate) = super::sources::StoreSource::new(root).resolve(name)? else {
                return Ok(None);
            };
            Ok(Some(self.resolved_from_candidate(&candidate)))
        }
        #[cfg(not(feature = "archive"))]
        {
            let _ = name;
            Ok(None)
        }
    }

    /// Converts a source candidate to a `ResolvedComponent`, filling
    /// `light_features` from the builtin registry when known.
    #[cfg(feature = "archive")]
    fn resolved_from_candidate(
        &self,
        candidate: &super::sources::SourceCandidate,
    ) -> ResolvedComponent {
        ResolvedComponent {
            name: candidate.name.clone(),
            version: candidate.version.clone(),
            core: candidate.core.clone(),
            light_features: self
                .registry
                .by_name(&candidate.name)
                .map(|info| info.light_features.clone())
                .unwrap_or_else(|| candidate.light_features.clone()),
            provides: candidate.provides.clone(),
            requires: Vec::new(),
            conflicts: Vec::new(),
            source: candidate.source,
            path: candidate.path.clone(),
        }
    }

    /// Local-only search (pack + store + builtin registry), no network.
    /// Used by `search --offline`.
    pub fn local_search(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<super::sources::SourceCandidate>> {
        let mut out: Vec<super::sources::SourceCandidate> = Vec::new();
        #[cfg(feature = "archive")]
        if let Some(dir) = &self.pack_dir {
            out.extend(super::sources::PackSource::new(dir, self.pubkey.clone()).list(query)?);
        }
        #[cfg(feature = "archive")]
        if let Some(root) = &self.store_root {
            out.extend(super::sources::StoreSource::new(root).list(query)?);
        }
        for info in self.registry.all() {
            if info.name.contains(query) || info.name.to_lowercase().contains(&query.to_lowercase())
            {
                out.push(super::sources::SourceCandidate {
                    name: info.name.clone(),
                    version: info.latest_version.clone(),
                    core: info.core_requirement.clone(),
                    light_features: info.light_features.clone(),
                    provides: info.provides.clone(),
                    tags: Vec::new(),
                    features: Vec::new(),
                    source: SourceKind::CratesIo,
                    path: None,
                    pack_path: None,
                    bytes: None,
                    signature: super::sources::SignatureResult::None,
                });
            }
        }
        let mut seen = std::collections::BTreeSet::new();
        out.retain(|c| seen.insert((c.name.clone(), c.version.clone(), c.source)));
        out.truncate(limit);
        Ok(out)
    }

    fn resolve_workspace(&self, name: &str) -> Result<Option<ResolvedComponent>> {
        let Some(root) = &self.workspace_root else {
            return Ok(None);
        };
        let deps = read_workspace_dependencies(root)?;
        let dir = match deps.into_iter().find(|d| d.name == name) {
            Some(dep) => match dep.path {
                Some(p) => p,
                None => root.join("crates").join(name),
            },
            // Даже если зависимости нет в `[workspace.dependencies]`, компонент
            // может быть членом workspace по соглашению `crates/<name>`.
            None => {
                let candidate = root.join("crates").join(name);
                if candidate.join("Cargo.toml").is_file() {
                    candidate
                } else {
                    return Ok(None);
                }
            }
        };
        let cargo = dir.join("Cargo.toml");
        if !cargo.is_file() {
            return Ok(None);
        }
        // Убеждаемся, что это тот самый компонент (а не одноимённый каталог).
        let text = read_cargo_toml(&cargo)?;
        if read_package_name_from_text(&text)?.as_deref() != Some(name) {
            return Ok(None);
        }
        if parse_manifest_from_text(&text)?.is_none() {
            return Ok(None);
        }
        Ok(Some(self.component_from_dir(
            name,
            &dir,
            SourceKind::Workspace,
        )?))
    }

    fn resolve_vendor(&self, name: &str) -> Result<Option<ResolvedComponent>> {
        let Some(vendor) = &self.vendor_dir else {
            return Ok(None);
        };
        let dir = vendor.join(name);
        if !dir.join("Cargo.toml").is_file() {
            return Ok(None);
        }
        Ok(Some(self.component_from_dir(
            name,
            &dir,
            SourceKind::Vendor,
        )?))
    }

    fn component_from_dir(
        &self,
        name: &str,
        dir: &Path,
        source: SourceKind,
    ) -> Result<ResolvedComponent> {
        let text = read_cargo_toml(&dir.join("Cargo.toml"))?;
        let manifest = parse_manifest_from_text(&text)?
            .ok_or_else(|| Error::Manifest(format!("в {name} нет [package.metadata.light]")))?;
        let version = read_package_version(dir)?
            .or_else(|| {
                self.registry
                    .by_name(name)
                    .map(|i| i.latest_version.clone())
            })
            .ok_or_else(|| Error::Manifest(format!("не удалось определить версию {name}")))?;
        Ok(ResolvedComponent {
            name: name.to_string(),
            version,
            core: manifest.core.parse()?,
            light_features: self
                .registry
                .by_name(name)
                .map(|info| info.light_features.clone())
                .unwrap_or_default(),
            provides: manifest.provides,
            requires: manifest.requires.components,
            conflicts: manifest.conflicts,
            source,
            path: Some(dir.to_path_buf()),
        })
    }

    fn resolve_remote(&self, name: &str) -> Result<ResolvedComponent> {
        let info = self.registry.by_name(name);
        if info.is_none() && !is_component_crate_name(name) {
            return Err(Error::NotComponent(name.to_string()));
        }
        if self.offline {
            return Err(Error::Offline(name.to_string()));
        }
        match self.remote.latest_version_with(name, self.include_pre)? {
            Some(version) => {
                let (core, light_features, provides) = match info {
                    Some(i) => (
                        i.core_requirement.clone(),
                        i.light_features.clone(),
                        i.provides.clone(),
                    ),
                    None => (semver::VersionReq::STAR, Vec::new(), Provides::default()),
                };
                Ok(ResolvedComponent {
                    name: name.to_string(),
                    version,
                    core,
                    light_features,
                    provides,
                    requires: Vec::new(),
                    conflicts: Vec::new(),
                    source: SourceKind::CratesIo,
                    path: None,
                })
            }
            None => match info {
                Some(i) => Ok(ResolvedComponent::from_registry(i)),
                None => Err(Error::ComponentNotFound(name.to_string())),
            },
        }
    }

    /// Подразумеваемое требование ядра для версии компонента, когда метаданные
    /// конкретной версии недоступны: версия компонента отслеживает ядро
    /// (`0.N` → `^0.N`, `M` → `^M`).
    pub fn implied_core_req(version: &semver::Version) -> semver::VersionReq {
        let text = if version.major == 0 {
            format!("^0.{}", version.minor)
        } else {
            format!("^{}", version.major)
        };
        semver::VersionReq::parse(&text).unwrap_or(semver::VersionReq::STAR)
    }

    /// Есть ли у `remote` список версий (не пустой `versions()`).
    pub fn has_remote_versions(&self, name: &str) -> Result<bool> {
        if self.offline {
            return Ok(false);
        }
        Ok(!self.remote.versions(name, self.include_pre)?.is_empty())
    }

    /// Самая высокая версия из `remote.versions()` (по убыванию semver,
    /// без yanked, pre-release только при `include_pre`), совместимая с
    /// ядром проекта. Для версии, равной записи встроенного реестра, берётся
    /// её `core_requirement`; для остальных — подразумеваемое требование
    /// [`implied_core_req`]. `None` — ни одна версия не совместима (или
    /// список пуст/офлайн).
    pub fn resolve_remote_compatible(
        &self,
        name: &str,
        core: &semver::Version,
    ) -> Result<Option<ResolvedComponent>> {
        if self.offline {
            return Ok(None);
        }
        let info = self.registry.by_name(name);
        let mut versions = self.remote.versions(name, self.include_pre)?;
        versions.sort_by(|a, b| b.version.cmp(&a.version));
        for entry in versions {
            if entry.yanked {
                continue;
            }
            if !self.include_pre && !entry.version.pre.is_empty() {
                continue;
            }
            let req = if info.is_some_and(|i| i.latest_version == entry.version) {
                info.map(|i| i.core_requirement.clone())
                    .unwrap_or_else(|| Self::implied_core_req(&entry.version))
            } else {
                Self::implied_core_req(&entry.version)
            };
            if !crate::compatibility::core_matches(&req, core) {
                continue;
            }
            let (light_features, provides) = match info {
                Some(i) => (i.light_features.clone(), i.provides.clone()),
                None => (Vec::new(), crate::manifest::Provides::default()),
            };
            return Ok(Some(ResolvedComponent {
                name: name.to_string(),
                version: entry.version.clone(),
                core: req,
                light_features,
                provides,
                requires: Vec::new(),
                conflicts: Vec::new(),
                source: SourceKind::CratesIo,
                path: None,
            }));
        }
        Ok(None)
    }

    /// Последняя версия компонента на crates.io (через `remote`), без учёта
    /// локальных workspace/vendor. Используется при несовместимости реестра с
    /// ядром проекта: берём свежую версию, которая может уже поддерживать это
    /// ядро. Без фичи `network` возвращает `None` (сеть недоступна).
    pub fn resolve_remote_latest(&self, name: &str) -> Result<Option<ResolvedComponent>> {
        if self.offline {
            return Ok(None);
        }
        let info = self.registry.by_name(name);
        match self.remote.latest_version_with(name, self.include_pre)? {
            Some(version) => {
                let (core, light_features, provides) = match info {
                    Some(i) => (
                        i.core_requirement.clone(),
                        i.light_features.clone(),
                        i.provides.clone(),
                    ),
                    None => (semver::VersionReq::STAR, Vec::new(), Provides::default()),
                };
                Ok(Some(ResolvedComponent {
                    name: name.to_string(),
                    version,
                    core,
                    light_features,
                    provides,
                    requires: Vec::new(),
                    conflicts: Vec::new(),
                    source: SourceKind::CratesIo,
                    path: None,
                }))
            }
            None => Ok(None),
        }
    }

    /// Описание зависимости, как её следует записать в `Cargo.toml` проекта.
    pub fn dependency_entry(&self, component: &ResolvedComponent) -> Result<DependencyEntry> {
        // Если workspace определяет зависимость — используем `workspace = true`.
        if matches!(component.source, SourceKind::Workspace)
            && let Some(root) = &self.workspace_root
        {
            let deps = read_workspace_dependencies(root)?;
            if deps.iter().any(|d| d.name == component.name) {
                return Ok(DependencyEntry::Workspace);
            }
        }
        if let Some(path) = &component.path {
            return Ok(DependencyEntry::Path(relative_to(&self.project_root, path)));
        }
        Ok(DependencyEntry::Version(component.version.to_string()))
    }

    /// Возвращает `DepDetail`-совместимое описание (для проверок), если задано в workspace.
    pub fn workspace_detail(&self, name: &str) -> Result<Option<DepDetail>> {
        let Some(root) = &self.workspace_root else {
            return Ok(None);
        };
        Ok(read_workspace_dependencies(root)?
            .into_iter()
            .find(|d| d.name == name))
    }

    /// Корень проекта.
    pub fn project_root(&self) -> &Path {
        &self.project_root
    }

    /// Корень workspace (если найден).
    pub fn workspace_root(&self) -> Option<&Path> {
        self.workspace_root.as_deref()
    }

    /// Режим `--offline`.
    pub fn is_offline(&self) -> bool {
        self.offline
    }
}
