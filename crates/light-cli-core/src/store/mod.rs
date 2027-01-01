//! ТЗ 0.25.0 S3.3: local content-addressed store for signed packs.
//!
//! Layout under root: `objects/sha256/<hash>.lightpack` (+ `.sig`),
//! `crates/<name>-<version>/`, `index/<component>-<version>.json`, `tmp/`.
//! Install is atomic: stage in `tmp/`, fsync, rename data first, index last.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::pack::{PackManifest, SignatureVerifier, extract_pack, inspect_pack, parse_signature};

static STAGING_COUNTER: AtomicUsize = AtomicUsize::new(0);

/// Staged crate: `(name, version, vendor files)`.
type StagedCrate = (String, String, Vec<crate::pack::VendorEntry>);

/// Where the store root came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StoreRootSource {
    /// `LIGHT_STORE` env.
    #[serde(rename = "env")]
    Env,
    /// Windows `LOCALAPPDATA\light\store`.
    #[serde(rename = "localappdata")]
    LocalAppData,
    /// Unix `XDG_DATA_HOME/light/store`.
    #[serde(rename = "xdg")]
    Xdg,
    /// Unix `HOME/.local/share/light/store`.
    #[serde(rename = "home")]
    Home,
}

impl StoreRootSource {
    /// Stable lowercase name.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Env => "env",
            Self::LocalAppData => "localappdata",
            Self::Xdg => "xdg",
            Self::Home => "home",
        }
    }
}

/// Pure root resolver: `LIGHT_STORE` > Windows `LOCALAPPDATA` > `XDG_DATA_HOME`
/// > `HOME`. `LIGHT_STORE` is kept as given (relative stays relative).
pub fn resolve_store_root(
    env: &dyn Fn(&str) -> Option<String>,
    os: &str,
) -> Result<(PathBuf, StoreRootSource)> {
    if let Some(v) = env("LIGHT_STORE")
        && !v.is_empty()
    {
        return Ok((PathBuf::from(v), StoreRootSource::Env));
    }
    if os == "windows" {
        return match env("LOCALAPPDATA") {
            Some(v) if !v.is_empty() => Ok((
                PathBuf::from(v).join("light").join("store"),
                StoreRootSource::LocalAppData,
            )),
            _ => Err(Error::StoreRootUnavailable(
                "store root unavailable: set LIGHT_STORE or LOCALAPPDATA (windows)".to_owned(),
            )),
        };
    }
    if let Some(v) = env("XDG_DATA_HOME")
        && !v.is_empty()
    {
        return Ok((
            PathBuf::from(v).join("light").join("store"),
            StoreRootSource::Xdg,
        ));
    }
    if let Some(v) = env("HOME")
        && !v.is_empty()
    {
        return Ok((
            PathBuf::from(v)
                .join(".local")
                .join("share")
                .join("light")
                .join("store"),
            StoreRootSource::Home,
        ));
    }
    Err(Error::StoreRootUnavailable(
        "store root unavailable: set LIGHT_STORE, XDG_DATA_HOME or HOME".to_owned(),
    ))
}

/// Resolve using process env and OS.
pub fn default_store_root() -> Result<(PathBuf, StoreRootSource)> {
    resolve_store_root(&|k: &str| std::env::var(k).ok(), std::env::consts::OS)
}

/// One stored pack entry (canonical JSON in `index/`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoreEntry {
    /// Pack manifest.
    pub manifest: PackManifest,
    /// Lowercase hex SHA-256 of exact stored pack bytes.
    pub pack_sha256: String,
}

/// Result of `Store::install_pack`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoreInstallReport {
    /// True if data was installed.
    pub installed: bool,
    /// True if already installed (no rewrite).
    pub skipped: bool,
    /// Entry.
    pub entry: StoreEntry,
}

/// One verify issue.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoreIssue {
    /// Stable code.
    pub code: String,
    /// Entry identifier `component-version` (if known).
    pub entry: Option<String>,
    /// Path involved (if known).
    pub path: Option<String>,
    /// Message.
    pub message: String,
}

/// Verify report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoreVerifyReport {
    /// True iff no issues.
    pub ok: bool,
    /// Root.
    pub root: PathBuf,
    /// Entries checked.
    pub checked: usize,
    /// All issues collected.
    pub issues: Vec<StoreIssue>,
}

/// One removed item.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoreRemoved {
    /// Path removed (or would be removed).
    pub path: PathBuf,
    /// Kind: `tmp`, `object`, `signature`, `crate`.
    pub kind: String,
    /// Bytes freed.
    pub bytes: u64,
}

/// Clean report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoreCleanReport {
    /// Always true on success.
    pub ok: bool,
    /// Root.
    pub root: PathBuf,
    /// Dry run.
    pub dry_run: bool,
    /// Removed items.
    pub removed: Vec<StoreRemoved>,
    /// Freed bytes.
    pub freed_bytes: u64,
}

/// Stable machine code for a store error.
pub fn store_code(err: &Error) -> &'static str {
    match err {
        Error::StoreCorrupt(_) => "store_corrupt",
        Error::StoreChecksumMismatch(_) => "store_checksum_mismatch",
        Error::StoreMissing(_) => "store_missing",
        Error::StoreConflict(_) => "store_conflict",
        Error::StoreInvalidName(_) => "store_invalid_name",
        Error::StoreRootUnavailable(_) => "store_root_unavailable",
        Error::StoreSignatureInvalid(_) => "store_signature_invalid",
        Error::PackSignatureInvalid(_) => "pack_signature_invalid",
        Error::PackChecksumMismatch(_) => "pack_checksum_mismatch",
        Error::PackIncompatible(_) => "pack_incompatible",
        Error::PackUnsupportedFormat(_) => "pack_unsupported_format",
        Error::PackCorrupt(_) => "pack_corrupt",
        Error::PackKeyInvalid(_) => "pack_key_invalid",
        Error::Pack(_) => "pack",
        _ => err.code(),
    }
}

pub(crate) fn validate_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
        || name == "."
        || name.starts_with('.')
    {
        return Err(Error::StoreInvalidName(format!(
            "invalid store name: {name:?}"
        )));
    }
    Ok(())
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(bytes))
}

fn write_fsynced(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut f = std::fs::File::create(path)?;
    std::io::Write::write_all(&mut f, bytes)?;
    f.sync_all()?;
    Ok(())
}

fn sync_dir_best_effort(path: &Path) {
    if let Ok(f) = std::fs::File::open(path) {
        let _ = f.sync_all();
    }
}

/// Collect files excluding the top-level `.cargo-checksum.json` (so the
/// canonical tree hash is stable when the checksum file is present).
fn collect_dir_files(base: &Path) -> Result<Vec<(String, Vec<u8>)>> {
    let mut files = Vec::new();
    let mut stack = vec![base.to_owned()];
    while let Some(cur) = stack.pop() {
        for entry in std::fs::read_dir(&cur)? {
            let entry = entry?;
            let ft = entry.file_type()?;
            if ft.is_dir() {
                stack.push(entry.path());
            } else if ft.is_file() {
                let file_path = entry.path();
                let rel = file_path
                    .strip_prefix(base)
                    .map_err(|_| Error::StoreCorrupt("file outside crate dir".to_owned()))?;
                let mut parts = Vec::new();
                for c in rel.components() {
                    parts.push(c.as_os_str().to_string_lossy().into_owned());
                }
                let rel_path = parts.join("/");
                if rel_path != ".cargo-checksum.json" {
                    files.push((rel_path, std::fs::read(entry.path())?));
                }
            }
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(files)
}

fn dir_bytes(path: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![path.to_owned()];
    while let Some(cur) = stack.pop() {
        if let Ok(rd) = std::fs::read_dir(&cur) {
            for e in rd.flatten() {
                let Ok(ft) = e.file_type() else { continue };
                if ft.is_dir() {
                    stack.push(e.path());
                } else if ft.is_file() {
                    total += e.metadata().map(|m| m.len()).unwrap_or(0);
                }
            }
        }
    }
    total
}

/// Local store repository.
pub struct Store {
    /// Root directory.
    pub root: PathBuf,
}

impl Store {
    /// Open store at `root` (no directory creation).
    pub fn open(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    fn objects_dir(&self) -> PathBuf {
        self.root.join("objects").join("sha256")
    }
    fn crates_dir(&self) -> PathBuf {
        self.root.join("crates")
    }
    fn index_dir(&self) -> PathBuf {
        self.root.join("index")
    }
    fn tmp_dir(&self) -> PathBuf {
        self.root.join("tmp")
    }
    fn object_path(&self, hash: &str) -> PathBuf {
        self.objects_dir().join(format!("{hash}.lightpack"))
    }
    fn sig_path(&self, hash: &str) -> PathBuf {
        self.objects_dir().join(format!("{hash}.sig"))
    }
    fn crate_path(&self, name: &str, version: &str) -> PathBuf {
        self.crates_dir().join(format!("{name}-{version}"))
    }

    /// Public crate directory path for sources/catalogs.
    pub fn crate_path_pub(&self, name: &str, version: &str) -> PathBuf {
        self.crate_path(name, version)
    }
    /// Public object path for a pack hash.
    pub fn object_path_pub(&self, hash: &str) -> PathBuf {
        self.object_path(hash)
    }
    /// Public signature sidecar path for a pack hash.
    pub fn sig_path_pub(&self, hash: &str) -> PathBuf {
        self.sig_path(hash)
    }
    /// Canonical crate-tree hash of an installed crate directory.
    pub fn crate_dir_hash(&self, name: &str, version: &str) -> Result<String> {
        let files = collect_dir_files(&self.crate_path(name, version))?;
        Ok(crate::pack::crate_tree_hash(&files))
    }

    /// Directory containing installed crates (for `.cargo/config.toml`).
    pub fn crates_root(&self) -> PathBuf {
        self.crates_dir()
    }
    fn index_path(&self, component: &str, version: &str) -> PathBuf {
        self.index_dir().join(format!("{component}-{version}.json"))
    }

    fn entry_intact(&self, entry: &StoreEntry) -> bool {
        let obj = self.object_path(&entry.pack_sha256);
        (match std::fs::read(&obj) {
            Ok(bytes) => sha256_hex(&bytes) == entry.pack_sha256,
            Err(_) => false,
        }) && entry
            .manifest
            .crates
            .iter()
            .all(|c| self.crate_path(&c.name, &c.version.to_string()).is_dir())
    }

    /// Install a signed pack atomically.
    pub fn install_pack(&self, pack_path: &Path, pubkey: &[u8]) -> Result<StoreInstallReport> {
        if cfg!(not(feature = "signature")) {
            return Err(Error::StoreSignatureInvalid(
                "signature feature not enabled".to_owned(),
            ));
        }
        if pubkey.len() != 32 {
            return Err(Error::PackKeyInvalid(
                "public key must be 32 bytes".to_owned(),
            ));
        }
        let sig_path = PathBuf::from(format!("{}.sig", pack_path.display()));
        let sig_text = std::fs::read_to_string(&sig_path).map_err(|e| {
            Error::StoreMissing(format!(
                "signature sidecar missing: {} ({e})",
                sig_path.display()
            ))
        })?;
        let signature = parse_signature(&sig_text)
            .map_err(|e| Error::StoreSignatureInvalid(format!("invalid signature sidecar: {e}")))?;
        let inspected = inspect_pack(pack_path, pubkey, &signature)?;
        let manifest = inspected.manifest;
        validate_name(&manifest.component)?;
        for c in &manifest.crates {
            validate_name(&c.name)?;
            validate_name(&c.version.to_string())?;
        }
        let archive_bytes = std::fs::read(pack_path)?;
        let pack_sha256 = sha256_hex(&archive_bytes);
        let idx = self.index_path(&manifest.component, &manifest.version.to_string());
        if idx.exists() {
            let existing: StoreEntry = serde_json::from_str(
                &std::fs::read_to_string(&idx)
                    .map_err(|e| Error::StoreCorrupt(format!("cannot read index: {e}")))?,
            )
            .map_err(|e| Error::StoreCorrupt(format!("index parse failed: {e}")))?;
            if existing.pack_sha256 == pack_sha256 && self.entry_intact(&existing) {
                return Ok(StoreInstallReport {
                    installed: false,
                    skipped: true,
                    entry: existing,
                });
            }
            if existing.pack_sha256 != pack_sha256 {
                return Err(Error::StoreConflict(format!(
                    "store conflict: {} {} already stored with different pack_sha256",
                    manifest.component, manifest.version
                )));
            }
            // Same hash but not intact: fall through and reinstall.
        }
        let (_, vendor) = extract_pack(pack_path)?;
        // Stage
        std::fs::create_dir_all(self.tmp_dir())?;
        let counter = STAGING_COUNTER.fetch_add(1, Ordering::Relaxed);
        let staging = self.tmp_dir().join(format!(
            "install-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0),
            counter
        ));
        std::fs::create_dir_all(&staging)?;
        let result = self.stage_and_commit(
            &staging,
            &manifest,
            &pack_sha256,
            &archive_bytes,
            &sig_text,
            &vendor,
        );
        if result.is_err() {
            let _ = std::fs::remove_dir_all(&staging);
        }
        result
    }

    fn stage_and_commit(
        &self,
        staging: &Path,
        manifest: &PackManifest,
        pack_sha256: &str,
        archive_bytes: &[u8],
        sig_text: &str,
        vendor: &[(String, Vec<u8>)],
    ) -> Result<StoreInstallReport> {
        let mut moved: Vec<PathBuf> = Vec::new();
        let cleanup = |moved: &[PathBuf]| {
            for p in moved {
                let _ = std::fs::remove_dir_all(p);
                let _ = std::fs::remove_file(p);
            }
        };
        // Stage object + sig
        let stage_obj = staging.join("object.lightpack");
        let stage_sig = staging.join("object.sig");
        write_fsynced(&stage_obj, archive_bytes)?;
        write_fsynced(&stage_sig, sig_text.as_bytes())?;
        // Stage crates
        let mut by_crate: Vec<StagedCrate> = Vec::new();
        for c in &manifest.crates {
            by_crate.push((c.name.clone(), c.version.to_string(), Vec::new()));
        }
        for (p, bytes) in vendor {
            let rest = p
                .strip_prefix("vendor/")
                .ok_or_else(|| Error::StoreCorrupt(format!("vendor entry without prefix: {p}")))?;
            let (name, rel) = rest.split_once('/').ok_or_else(|| {
                Error::StoreCorrupt(format!("vendor entry without relative path: {p}"))
            })?;
            if rel.contains("..") || rel.starts_with('/') || rel.is_empty() {
                return Err(Error::StoreCorrupt(format!("unsafe vendor path: {p}")));
            }
            let entry = by_crate
                .iter_mut()
                .find(|(n, _, _)| n == name)
                .ok_or_else(|| Error::StoreCorrupt(format!("unlisted crate in vendor: {name}")))?;
            entry.2.push((rel.to_owned(), bytes.clone()));
        }
        for (name, version, files) in &by_crate {
            let dest_stage = staging.join("crates").join(format!("{name}-{version}"));
            for (rel, bytes) in files {
                write_fsynced(&dest_stage.join(rel), bytes)?;
            }
        }
        sync_dir_best_effort(staging);
        // Move crates (reuse if existing hash matches)
        std::fs::create_dir_all(self.crates_dir())?;
        std::fs::create_dir_all(self.objects_dir())?;
        for c in &manifest.crates {
            let stage = staging
                .join("crates")
                .join(format!("{}-{}", c.name, c.version));
            let dest = self.crate_path(&c.name, &c.version.to_string());
            if dest.exists() {
                let existing_files = collect_dir_files(&dest)?;
                if crate::pack::crate_tree_hash(&existing_files) == c.sha256 {
                    continue;
                }
                cleanup(&moved);
                return Err(Error::StoreConflict(format!(
                    "store conflict: crate {} {} exists with different content",
                    c.name, c.version
                )));
            }
            std::fs::rename(&stage, &dest)?;
            moved.push(dest.clone());
        }
        // Write .cargo-checksum.json for each installed/reused crate dir.
        for c in &manifest.crates {
            write_cargo_checksum(&self.crate_path(&c.name, &c.version.to_string()))?;
        }
        // Move object/sig
        let obj_dest = self.object_path(pack_sha256);
        if !obj_dest.exists() {
            std::fs::rename(&stage_obj, &obj_dest)?;
            moved.push(obj_dest.clone());
        } else if sha256_hex(&std::fs::read(&obj_dest)?) != pack_sha256 {
            cleanup(&moved);
            return Err(Error::StoreConflict(
                "store conflict: object exists with different bytes".to_owned(),
            ));
        }
        let sig_dest = self.sig_path(pack_sha256);
        if !sig_dest.exists() {
            std::fs::rename(&stage_sig, &sig_dest)?;
            moved.push(sig_dest.clone());
        } else if std::fs::read_to_string(&sig_dest)
            .map(|s| s != sig_text)
            .unwrap_or(false)
        {
            cleanup(&moved);
            return Err(Error::StoreConflict(
                "store conflict: signature exists with different content".to_owned(),
            ));
        }
        // Index last
        let entry = StoreEntry {
            manifest: manifest.clone(),
            pack_sha256: pack_sha256.to_owned(),
        };
        std::fs::create_dir_all(self.index_dir())?;
        let json = serde_json::to_string_pretty(&entry)?;
        let mut text = json;
        text.push('\n');
        let tmp_idx = self.index_dir().join(format!(
            "{}-{}-tmp-{}",
            manifest.component,
            manifest.version,
            std::process::id()
        ));
        write_fsynced(&tmp_idx, text.as_bytes())?;
        let final_idx = self.index_path(&manifest.component, &manifest.version.to_string());
        if final_idx.exists() {
            let _ = std::fs::remove_file(&final_idx);
        }
        std::fs::rename(&tmp_idx, &final_idx)?;
        let _ = std::fs::remove_dir_all(staging);
        Ok(StoreInstallReport {
            installed: true,
            skipped: false,
            entry,
        })
    }

    /// List entries sorted by component/version; missing index => empty.
    pub fn list(&self) -> Result<Vec<StoreEntry>> {
        if !self.index_dir().is_dir() {
            return Ok(Vec::new());
        }
        let mut paths: Vec<PathBuf> = Vec::new();
        for entry in std::fs::read_dir(self.index_dir())? {
            let entry = entry?;
            if entry.file_type()?.is_file() && entry.path().extension().is_some_and(|e| e == "json")
            {
                paths.push(entry.path());
            }
        }
        paths.sort();
        let mut out = Vec::new();
        for p in paths {
            let text = std::fs::read_to_string(&p).map_err(|e| {
                Error::StoreCorrupt(format!("cannot read index {}: {e}", p.display()))
            })?;
            let entry: StoreEntry = serde_json::from_str(&text).map_err(|e| {
                Error::StoreCorrupt(format!("index parse failed {}: {e}", p.display()))
            })?;
            out.push(entry);
        }
        out.sort_by(|a, b| {
            a.manifest
                .component
                .cmp(&b.manifest.component)
                .then(a.manifest.version.cmp(&b.manifest.version))
        });
        Ok(out)
    }

    /// Verify all entries, collecting all issues.
    pub fn verify(&self, pubkey: Option<&[u8]>) -> Result<StoreVerifyReport> {
        #[cfg(not(feature = "signature"))]
        if pubkey.is_some() {
            return Err(Error::StoreSignatureInvalid(
                "signature feature not enabled".to_owned(),
            ));
        }
        if let Some(k) = pubkey
            && k.len() != 32
        {
            return Err(Error::PackKeyInvalid(
                "public key must be 32 bytes".to_owned(),
            ));
        }
        let entries = self.list()?;
        let mut issues: Vec<StoreIssue> = Vec::new();
        for entry in &entries {
            let label = format!("{}-{}", entry.manifest.component, entry.manifest.version);
            let obj = self.object_path(&entry.pack_sha256);
            let bytes_opt = if obj.is_file() {
                match std::fs::read(&obj) {
                    Ok(b) => Some(b),
                    Err(e) => {
                        issues.push(StoreIssue {
                            code: "store_missing".to_owned(),
                            entry: Some(label.clone()),
                            path: Some(obj.display().to_string()),
                            message: format!("cannot read object: {e}"),
                        });
                        None
                    }
                }
            } else {
                issues.push(StoreIssue {
                    code: "store_missing".to_owned(),
                    entry: Some(label.clone()),
                    path: Some(obj.display().to_string()),
                    message: "object missing".to_owned(),
                });
                None
            };
            if let Some(bytes) = &bytes_opt
                && sha256_hex(bytes) != entry.pack_sha256
            {
                issues.push(StoreIssue {
                    code: "store_checksum_mismatch".to_owned(),
                    entry: Some(label.clone()),
                    path: Some(obj.display().to_string()),
                    message: "object sha256 does not match entry".to_owned(),
                });
            }
            // Manifest from object
            if obj.is_file() {
                match extract_pack(&obj) {
                    Ok((m, _)) => {
                        if m != entry.manifest {
                            issues.push(StoreIssue {
                                code: "store_corrupt".to_owned(),
                                entry: Some(label.clone()),
                                path: Some(obj.display().to_string()),
                                message: "object manifest does not match index entry".to_owned(),
                            });
                        }
                    }
                    Err(e) => issues.push(StoreIssue {
                        code: "store_corrupt".to_owned(),
                        entry: Some(label.clone()),
                        path: Some(obj.display().to_string()),
                        message: format!("object parse failed: {e}"),
                    }),
                }
            }
            // Signature
            let sig = self.sig_path(&entry.pack_sha256);
            if !sig.is_file() {
                issues.push(StoreIssue {
                    code: "store_missing".to_owned(),
                    entry: Some(label.clone()),
                    path: Some(sig.display().to_string()),
                    message: "signature sidecar missing".to_owned(),
                });
            } else if let (Some(pk), Some(bytes)) = (pubkey, &bytes_opt) {
                let check = (|| -> Result<()> {
                    let text = std::fs::read_to_string(&sig)?;
                    let signature = parse_signature(&text)?;
                    crate::pack::Ed25519Verifier::from_pubkey_bytes(pk)?.verify(bytes, &signature)
                })();
                if let Err(e) = check {
                    issues.push(StoreIssue {
                        code: "store_signature_invalid".to_owned(),
                        entry: Some(label.clone()),
                        path: Some(sig.display().to_string()),
                        message: e.to_string(),
                    });
                }
            }
            // Crates
            for c in &entry.manifest.crates {
                let dir = self.crate_path(&c.name, &c.version.to_string());
                if !dir.is_dir() {
                    issues.push(StoreIssue {
                        code: "store_missing".to_owned(),
                        entry: Some(label.clone()),
                        path: Some(dir.display().to_string()),
                        message: format!("crate {} {} missing", c.name, c.version),
                    });
                    continue;
                }
                match collect_dir_files(&dir) {
                    Ok(files) => {
                        if crate::pack::crate_tree_hash(&files) != c.sha256 {
                            issues.push(StoreIssue {
                                code: "store_checksum_mismatch".to_owned(),
                                entry: Some(label.clone()),
                                path: Some(dir.display().to_string()),
                                message: format!("crate {} {} hash mismatch", c.name, c.version),
                            });
                        }
                    }
                    Err(e) => issues.push(StoreIssue {
                        code: "store_corrupt".to_owned(),
                        entry: Some(label.clone()),
                        path: Some(dir.display().to_string()),
                        message: format!("crate read failed: {e}"),
                    }),
                }
                if let Err(e) = validate_cargo_checksum(&dir) {
                    issues.push(StoreIssue {
                        code: "store_checksum_mismatch".to_owned(),
                        entry: Some(label.clone()),
                        path: Some(dir.display().to_string()),
                        message: e.to_string(),
                    });
                }
            }
        }
        Ok(StoreVerifyReport {
            ok: issues.is_empty(),
            root: self.root.clone(),
            checked: entries.len(),
            issues,
        })
    }

    /// Clean tmp/orphans; dry-run reports without mutation.
    pub fn clean(&self, dry_run: bool) -> Result<StoreCleanReport> {
        let mut removed: Vec<StoreRemoved> = Vec::new();
        if !self.root.is_dir() {
            return Ok(StoreCleanReport {
                ok: true,
                root: self.root.clone(),
                dry_run,
                removed,
                freed_bytes: 0,
            });
        }
        let entries = self.list()?;
        let referenced_hashes: BTreeSet<String> =
            entries.iter().map(|e| e.pack_sha256.clone()).collect();
        let referenced_crates: BTreeSet<String> = entries
            .iter()
            .flat_map(|e| e.manifest.crates.iter())
            .map(|c| format!("{}-{}", c.name, c.version))
            .collect();
        let mut handle = |path: PathBuf, kind: &str, keep: bool| {
            if keep {
                return;
            }
            let bytes = if path.is_dir() {
                dir_bytes(&path)
            } else {
                path.metadata().map(|m| m.len()).unwrap_or(0)
            };
            removed.push(StoreRemoved {
                path: path.clone(),
                kind: kind.to_owned(),
                bytes,
            });
            if !dry_run {
                if path.is_dir() {
                    let _ = std::fs::remove_dir_all(&path);
                } else {
                    let _ = std::fs::remove_file(&path);
                }
            }
        };
        // tmp/*
        if self.tmp_dir().is_dir() {
            for e in std::fs::read_dir(self.tmp_dir())? {
                let e = e?;
                handle(e.path(), "tmp", false);
            }
        }
        // objects/sha256/*
        if self.objects_dir().is_dir() {
            for e in std::fs::read_dir(self.objects_dir())? {
                let e = e?;
                let name = e.file_name().to_string_lossy().into_owned();
                let stem = name.split('.').next().unwrap_or("");
                let keep = referenced_hashes.contains(stem);
                let kind = if name.ends_with(".sig") {
                    "signature"
                } else {
                    "object"
                };
                handle(e.path(), kind, keep);
            }
        }
        // crates/*
        if self.crates_dir().is_dir() {
            for e in std::fs::read_dir(self.crates_dir())? {
                let e = e?;
                let keep =
                    referenced_crates.contains(&e.file_name().to_string_lossy().into_owned());
                handle(e.path(), "crate", keep);
            }
        }
        let freed_bytes = removed.iter().map(|r| r.bytes).sum();
        Ok(StoreCleanReport {
            ok: true,
            root: self.root.clone(),
            dry_run,
            removed,
            freed_bytes,
        })
    }
}

/// Writes a valid `.cargo-checksum.json` for a crate directory (directory
/// source): `files` maps every file (except the checksum itself) to its
/// sha256 hex; `package` is the sha256 of `Cargo.toml`.
pub fn write_cargo_checksum(crate_dir: &Path) -> Result<()> {
    let files = collect_dir_files(crate_dir)?;
    let mut map = serde_json::Map::new();
    for (path, bytes) in &files {
        map.insert(path.clone(), serde_json::Value::String(sha256_hex(bytes)));
    }
    let package = match std::fs::read(crate_dir.join("Cargo.toml")) {
        Ok(bytes) => sha256_hex(&bytes),
        Err(_) => String::new(),
    };
    let doc = serde_json::json!({ "files": map, "package": package });
    let mut text = serde_json::to_string_pretty(&doc)?;
    text.push('\n');
    write_fsynced(&crate_dir.join(".cargo-checksum.json"), text.as_bytes())?;
    Ok(())
}

/// Validates `.cargo-checksum.json` against the files on disk.
pub fn validate_cargo_checksum(crate_dir: &Path) -> Result<()> {
    let path = crate_dir.join(".cargo-checksum.json");
    let text = std::fs::read_to_string(&path)
        .map_err(|e| Error::StoreChecksumMismatch(format!("missing .cargo-checksum.json: {e}")))?;
    let parsed: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| Error::StoreChecksumMismatch(format!("invalid .cargo-checksum.json: {e}")))?;
    let files_map = parsed
        .get("files")
        .and_then(|v| v.as_object())
        .ok_or_else(|| Error::StoreChecksumMismatch("missing files map".to_string()))?;
    let actual = collect_dir_files(crate_dir)?;
    let mut actual_paths = std::collections::BTreeSet::new();
    for (path, bytes) in &actual {
        actual_paths.insert(path.clone());
        match files_map.get(path) {
            Some(serde_json::Value::String(expected)) if expected == &sha256_hex(bytes) => {}
            _ => {
                return Err(Error::StoreChecksumMismatch(format!(
                    ".cargo-checksum.json mismatch for {path}"
                )));
            }
        }
    }
    for key in files_map.keys() {
        if !actual_paths.contains(key) {
            return Err(Error::StoreChecksumMismatch(format!(
                ".cargo-checksum.json lists missing file {key}"
            )));
        }
    }
    Ok(())
}

/// Writes/updates project `.cargo/config.toml` preserving existing sections
/// (e.g. `[alias]`) and adding a directory source for the store crates:
/// `[source.crates-io] replace-with = "light-store"` and
/// `[source.light-store] directory = "<absolute store crates dir>"`.
/// Cargo directory sources are the mechanism (no `[patch]` needed).
pub fn configure_project_store_source(project_root: &Path, store_root: &Path) -> Result<()> {
    let config_path = project_root.join(".cargo").join("config.toml");
    let mut doc = if config_path.is_file() {
        let text = std::fs::read_to_string(&config_path)?;
        text.parse::<toml_edit::DocumentMut>()
            .map_err(|e| Error::StoreCorrupt(format!("invalid .cargo/config.toml: {e}")))?
    } else {
        toml_edit::DocumentMut::new()
    };
    let store_crates = if store_root.is_absolute() {
        store_root.join("crates")
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(store_root).join("crates"))
            .unwrap_or_else(|_| store_root.join("crates"))
    };
    // Preserve existing tables; only set/replace the two source tables.
    let source = doc
        .entry("source")
        .or_insert(toml_edit::Item::Table(toml_edit::Table::new()));
    if let toml_edit::Item::Table(table) = source {
        let crates_io = table
            .entry("crates-io")
            .or_insert(toml_edit::Item::Table(toml_edit::Table::new()));
        if let toml_edit::Item::Table(t) = crates_io {
            t.insert("replace-with", toml_edit::value("light-store"));
        }
        let light_store = table
            .entry("light-store")
            .or_insert(toml_edit::Item::Table(toml_edit::Table::new()));
        if let toml_edit::Item::Table(t) = light_store {
            t.insert(
                "directory",
                toml_edit::value(store_crates.display().to_string()),
            );
        }
    }
    std::fs::create_dir_all(project_root.join(".cargo"))?;
    std::fs::write(&config_path, doc.to_string())?;
    crate::fetch::log::log_stage("store", "-", None, false, "config", "none", 0);
    Ok(())
}

#[cfg(test)]
mod tests;
