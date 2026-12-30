//! Source chain (Chain of Responsibility + Strategy).
//!
//! Order: workspace -> vendor (handled in `Catalog`) -> `PackSource` ->
//! `StoreSource` -> `CratesIoSource`. Each source is a Strategy behind
//! [`ComponentSource`]; the chain tries sources in order and the first
//! match wins. `PackSource`/`StoreSource` are gated behind `archive`
//! (pack/store modules); `CratesIoSource` adapts the existing
//! `RemoteRegistry` without duplicating registry/download code.

#[cfg(feature = "archive")]
use std::path::Path;
use std::path::PathBuf;
use std::time::Instant;

use super::log::log_stage;
use super::types::{RemoteRegistry, SourceKind};
use crate::error::{Error, Result};
use crate::manifest::Provides;

/// Signature outcome for a candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureResult {
    /// Signature verified.
    Ok,
    /// Signature failed / pack unverifiable.
    Failed,
    /// No signature checked (local/store/remote).
    None,
}

impl SignatureResult {
    /// Stable log token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Failed => "failed",
            Self::None => "none",
        }
    }
}

/// Additive candidate metadata from a source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceCandidate {
    /// Component/crate name.
    pub name: String,
    /// Version.
    pub version: semver::Version,
    /// Core requirement.
    pub core: semver::VersionReq,
    /// `light-fw` features (from builtin registry when known).
    pub light_features: Vec<String>,
    /// What the component provides.
    pub provides: Provides,
    /// Tags (pack manifest).
    pub tags: Vec<String>,
    /// Features (pack manifest).
    pub features: Vec<String>,
    /// Source kind.
    pub source: SourceKind,
    /// Local crate directory (workspace/vendor/store).
    pub path: Option<PathBuf>,
    /// Pack file (pack source only).
    pub pack_path: Option<PathBuf>,
    /// Bytes known (pack file size / crate bytes).
    pub bytes: Option<u64>,
    /// Signature result.
    pub signature: SignatureResult,
}

/// One component source in the chain.
pub trait ComponentSource {
    /// Kind of this source.
    fn kind(&self) -> SourceKind;
    /// Resolve a component by name; `Ok(None)` = not present here.
    fn resolve(&self, name: &str) -> Result<Option<SourceCandidate>>;
    /// List candidates matching `query` (empty by default).
    fn list(&self, _query: &str) -> Result<Vec<SourceCandidate>> {
        Ok(Vec::new())
    }
}

/// Parses a pubkey from an env value: a file path (hex content) or hex text.
#[cfg(feature = "archive")]
pub fn pubkey_from_env_value(value: &str) -> Result<Vec<u8>> {
    let content = if Path::new(value).is_file() {
        std::fs::read_to_string(value)
            .map_err(|e| Error::Pack(format!("cannot read pubkey file: {e}")))?
    } else {
        value.to_string()
    };
    let bytes = crate::pack::parse_hex_key(content.trim())?;
    Ok(bytes.to_vec())
}

/// Reads `LIGHT_PACK_PUBKEY` (path or hex). `None` if unset/invalid (logged).
#[cfg(feature = "archive")]
pub fn pubkey_from_env() -> Option<Vec<u8>> {
    let value = match std::env::var("LIGHT_PACK_PUBKEY") {
        Ok(v) if !v.is_empty() => v,
        _ => return None,
    };
    match pubkey_from_env_value(&value) {
        Ok(bytes) => Some(bytes),
        Err(e) => {
            log_stage("pack", "-", None, true, "resolve", "failed", 0);
            eprintln!("light: warning: LIGHT_PACK_PUBKEY invalid: {e}");
            None
        }
    }
}

/// Pack source: scans `*.lightpack` in a directory, verifies each with
/// [`crate::pack::inspect_pack`]; only verified packs are candidates.
/// Invalid packs are skipped with a warning (not fatal).
#[cfg(feature = "archive")]
#[derive(Debug, Clone)]
pub struct PackSource {
    /// Directory scanned (`LIGHT_PACKS` or `<project>/packs`).
    pub dir: PathBuf,
    /// Pubkey bytes (`LIGHT_PACK_PUBKEY`); `None` => empty source.
    pub pubkey: Option<Vec<u8>>,
}

#[cfg(feature = "archive")]
impl PackSource {
    /// Creates a source for `dir` with optional pubkey.
    pub fn new(dir: impl Into<PathBuf>, pubkey: Option<Vec<u8>>) -> Self {
        Self {
            dir: dir.into(),
            pubkey,
        }
    }

    fn scan(&self) -> Vec<PathBuf> {
        if !self.dir.is_dir() {
            return Vec::new();
        }
        let mut packs: Vec<PathBuf> = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&self.dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().is_some_and(|e| e == "lightpack") && path.is_file() {
                    packs.push(path);
                }
            }
        }
        packs.sort();
        packs
    }

    fn inspect_one(&self, pack_path: &Path) -> Option<SourceCandidate> {
        let start = Instant::now();
        let Some(pubkey) = &self.pubkey else {
            log_stage(
                "pack",
                "-",
                None,
                true,
                "resolve",
                "none",
                start.elapsed().as_millis() as u64,
            );
            return None;
        };
        let sig_path = PathBuf::from(format!("{}.sig", pack_path.display()));
        let sig_text = match std::fs::read_to_string(&sig_path) {
            Ok(t) => t,
            Err(e) => {
                log_stage(
                    "pack",
                    "-",
                    None,
                    true,
                    "verify",
                    "failed",
                    start.elapsed().as_millis() as u64,
                );
                eprintln!(
                    "light: warning: pack {} skipped: signature sidecar unreadable: {e}",
                    pack_path.display()
                );
                return None;
            }
        };
        let signature = match crate::pack::parse_signature(&sig_text) {
            Ok(s) => s,
            Err(e) => {
                log_stage(
                    "pack",
                    "-",
                    None,
                    true,
                    "verify",
                    "failed",
                    start.elapsed().as_millis() as u64,
                );
                eprintln!(
                    "light: warning: pack {} skipped: invalid signature: {e}",
                    pack_path.display()
                );
                return None;
            }
        };
        match crate::pack::inspect_pack(pack_path, pubkey, &signature) {
            Ok(inspect) => {
                let bytes = std::fs::metadata(pack_path).ok().map(|m| m.len());
                log_stage(
                    "pack",
                    &inspect.manifest.component,
                    bytes,
                    false,
                    "verify",
                    "ok",
                    start.elapsed().as_millis() as u64,
                );
                Some(SourceCandidate {
                    name: inspect.manifest.component.clone(),
                    version: inspect.manifest.version.clone(),
                    core: inspect.manifest.light_compat.clone(),
                    light_features: Vec::new(),
                    provides: Provides::default(),
                    tags: inspect.manifest.tags.clone(),
                    features: inspect.manifest.features.clone(),
                    source: SourceKind::Pack,
                    path: None,
                    pack_path: Some(pack_path.to_path_buf()),
                    bytes,
                    signature: SignatureResult::Ok,
                })
            }
            Err(e) => {
                log_stage(
                    "pack",
                    "-",
                    None,
                    true,
                    "verify",
                    "failed",
                    start.elapsed().as_millis() as u64,
                );
                eprintln!(
                    "light: warning: pack {} skipped (unverified): {e}",
                    pack_path.display()
                );
                None
            }
        }
    }
}

#[cfg(feature = "archive")]
impl ComponentSource for PackSource {
    fn kind(&self) -> SourceKind {
        SourceKind::Pack
    }
    fn resolve(&self, name: &str) -> Result<Option<SourceCandidate>> {
        if self.pubkey.is_none() {
            if !self.scan().is_empty() {
                log_stage("pack", name, None, true, "resolve", "none", 0);
                eprintln!(
                    "light: warning: packs present but LIGHT_PACK_PUBKEY missing; PackSource empty"
                );
            }
            return Ok(None);
        }
        let mut best: Option<SourceCandidate> = None;
        for pack in self.scan() {
            if let Some(candidate) = self.inspect_one(&pack)
                && candidate.name == name
                && best
                    .as_ref()
                    .map(|b| candidate.version > b.version)
                    .unwrap_or(true)
            {
                best = Some(candidate);
            }
        }
        Ok(best)
    }
    fn list(&self, query: &str) -> Result<Vec<SourceCandidate>> {
        let mut out = Vec::new();
        for pack in self.scan() {
            if let Some(candidate) = self.inspect_one(&pack)
                && (candidate.name.contains(query)
                    || candidate.tags.iter().any(|t| t.contains(query))
                    || candidate.features.iter().any(|f| f.contains(query)))
            {
                out.push(candidate);
            }
        }
        Ok(out)
    }
}

/// Store source: reads installed store entries; no network.
#[cfg(feature = "archive")]
#[derive(Debug, Clone)]
pub struct StoreSource {
    /// Store root.
    pub root: PathBuf,
}

#[cfg(feature = "archive")]
impl StoreSource {
    /// Creates a source for a store root.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    fn candidate_for_entry(&self, entry: &crate::store::StoreEntry) -> Option<SourceCandidate> {
        let crate_entry = entry
            .manifest
            .crates
            .iter()
            .find(|c| c.name == entry.manifest.component)
            .or_else(|| entry.manifest.crates.first())?;
        let dir = crate::store::Store::open(&self.root)
            .crate_path_pub(&crate_entry.name, &crate_entry.version.to_string());
        if !dir.is_dir() {
            return None;
        }
        Some(SourceCandidate {
            name: entry.manifest.component.clone(),
            version: entry.manifest.version.clone(),
            core: entry.manifest.light_compat.clone(),
            light_features: Vec::new(),
            provides: Provides::default(),
            tags: entry.manifest.tags.clone(),
            features: entry.manifest.features.clone(),
            source: SourceKind::Store,
            path: Some(dir),
            pack_path: None,
            bytes: None,
            signature: SignatureResult::None,
        })
    }
}

#[cfg(feature = "archive")]
impl ComponentSource for StoreSource {
    fn kind(&self) -> SourceKind {
        SourceKind::Store
    }
    fn resolve(&self, name: &str) -> Result<Option<SourceCandidate>> {
        let start = Instant::now();
        let entries = crate::store::Store::open(&self.root).list()?;
        let mut best: Option<SourceCandidate> = None;
        for entry in &entries {
            if entry.manifest.component == name
                && let Some(candidate) = self.candidate_for_entry(entry)
                && best
                    .as_ref()
                    .map(|b| candidate.version > b.version)
                    .unwrap_or(true)
            {
                best = Some(candidate);
            }
        }
        let found = best.is_some();
        log_stage(
            "store",
            name,
            None,
            !found,
            "resolve",
            "none",
            start.elapsed().as_millis() as u64,
        );
        Ok(best)
    }
    fn list(&self, query: &str) -> Result<Vec<SourceCandidate>> {
        let mut out = Vec::new();
        for entry in crate::store::Store::open(&self.root).list()? {
            if entry.manifest.component.contains(query)
                && let Some(candidate) = self.candidate_for_entry(&entry)
            {
                out.push(candidate);
            }
        }
        Ok(out)
    }
}

/// crates.io source: adapter over the existing `RemoteRegistry`.
pub struct CratesIoSource {
    /// Remote registry (existing logic).
    pub remote: Box<dyn RemoteRegistry>,
    /// Offline disables this source.
    pub offline: bool,
    /// Include pre-release versions.
    pub include_pre: bool,
}

impl CratesIoSource {
    /// Creates a crates.io source.
    pub fn new(remote: Box<dyn RemoteRegistry>, offline: bool, include_pre: bool) -> Self {
        Self {
            remote,
            offline,
            include_pre,
        }
    }
}

impl ComponentSource for CratesIoSource {
    fn kind(&self) -> SourceKind {
        SourceKind::CratesIo
    }
    fn resolve(&self, name: &str) -> Result<Option<SourceCandidate>> {
        if self.offline {
            return Err(Error::Offline(format!(
                "offline: crates.io недоступен для {name}; используйте локальный источник (workspace/vendor/pack/store) или запустите с --online"
            )));
        }
        let start = Instant::now();
        let version = self.remote.latest_version_with(name, self.include_pre)?;
        let candidate = version.map(|version| SourceCandidate {
            name: name.to_string(),
            version,
            core: semver::VersionReq::STAR,
            light_features: Vec::new(),
            provides: Provides::default(),
            tags: Vec::new(),
            features: Vec::new(),
            source: SourceKind::CratesIo,
            path: None,
            pack_path: None,
            bytes: None,
            signature: SignatureResult::None,
        });
        log_stage(
            "crates.io",
            name,
            None,
            candidate.is_none(),
            "resolve",
            "none",
            start.elapsed().as_millis() as u64,
        );
        Ok(candidate)
    }
}

/// Resolves offline/online mode. `online` overrides `LIGHT_OFFLINE`.
pub fn resolve_offline(offline: bool, online: bool, env_offline: bool) -> Result<bool> {
    if offline && online {
        return Err(Error::FlagConflict(
            "--offline и --online взаимоисключающие; укажите только один".to_string(),
        ));
    }
    Ok(if online {
        false
    } else {
        offline || env_offline
    })
}

/// True when `LIGHT_OFFLINE=1`.
pub fn env_offline() -> bool {
    std::env::var("LIGHT_OFFLINE")
        .map(|v| v == "1")
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeSource {
        kind: SourceKind,
        candidates: Vec<SourceCandidate>,
    }
    impl ComponentSource for FakeSource {
        fn kind(&self) -> SourceKind {
            self.kind
        }
        fn resolve(&self, name: &str) -> Result<Option<SourceCandidate>> {
            Ok(self.candidates.iter().find(|c| c.name == name).cloned())
        }
    }

    fn candidate(name: &str, version: &str, kind: SourceKind) -> SourceCandidate {
        SourceCandidate {
            name: name.to_string(),
            version: semver::Version::parse(version).unwrap(),
            core: semver::VersionReq::STAR,
            light_features: Vec::new(),
            provides: Provides::default(),
            tags: Vec::new(),
            features: Vec::new(),
            source: kind,
            path: None,
            pack_path: None,
            bytes: None,
            signature: SignatureResult::None,
        }
    }

    #[test]
    fn chain_first_match_wins() {
        let pack = FakeSource {
            kind: SourceKind::Pack,
            candidates: vec![candidate("x", "0.2.0", SourceKind::Pack)],
        };
        let store = FakeSource {
            kind: SourceKind::Store,
            candidates: vec![candidate("x", "0.1.0", SourceKind::Store)],
        };
        let chain: Vec<&dyn ComponentSource> = vec![&pack, &store];
        let found = chain.iter().find_map(|s| s.resolve("x").unwrap()).unwrap();
        assert_eq!(found.source, SourceKind::Pack);
        assert_eq!(found.version, semver::Version::new(0, 2, 0));
    }

    #[test]
    fn offline_online_conflict() {
        let err = resolve_offline(true, true, false).expect_err("conflict");
        assert_eq!(err.code(), "flag_conflict");
        assert!(err.to_string().contains("взаимоисключающие"), "got: {err}");
        assert!(
            !err.to_string().contains("не найден в vendor"),
            "got: {err}"
        );
        assert!(!resolve_offline(false, true, true).unwrap());
        assert!(resolve_offline(false, false, true).unwrap());
        assert!(resolve_offline(true, false, false).unwrap());
        assert!(!resolve_offline(false, false, false).unwrap());
    }

    #[cfg(feature = "archive")]
    #[test]
    fn pack_missing_dir_is_empty() {
        let source = PackSource::new("/nonexistent-light-packs-dir", None);
        assert_eq!(source.resolve("anything").unwrap(), None);
        assert_eq!(source.list("x").unwrap().len(), 0);
    }

    #[cfg(feature = "archive")]
    #[test]
    fn pack_missing_pubkey_warns_and_empty() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("demo.lightpack"), b"fake").unwrap();
        let source = PackSource::new(dir.path(), None);
        assert_eq!(source.resolve("demo").unwrap(), None);
    }

    #[cfg(feature = "archive")]
    #[test]
    fn store_empty_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let source = StoreSource::new(dir.path().join("store"));
        assert_eq!(source.resolve("demo").unwrap(), None);
        assert_eq!(source.list("demo").unwrap().len(), 0);
    }
}
