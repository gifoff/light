//! Shared `light.lock` verification (single source of truth for
//! `lock --check`, `check` and `doctor`).
//!
//! Checks: lock exists/parses/is v2, components/core match
//! [`Lockfile::from_project`], `Cargo.lock` package versions match, and
//! store objects/crate hashes/signatures match the additive v2 fields.
//! Deterministic order: lock-level, then components sorted by name.

use std::path::Path;

use serde::Serialize;

use super::types::{LOCK_VERSION, LockComponent, Lockfile};

/// Severity of a lock issue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LockSeverity {
    /// Error: blocks (doctor `has_errors`, `lock --check` exit 1).
    Error,
    /// Warning: reported; `lock --check` still exits 1.
    Warning,
}

/// One typed lock verification issue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LockIssue {
    /// Stable machine code (`lock_missing`, `lock_outdated`, ...).
    pub code: String,
    /// Severity.
    pub severity: LockSeverity,
    /// Human-readable message.
    pub message: String,
    /// Action to fix (e.g. `light lock`).
    pub action: String,
    /// Component name when the issue is component-specific.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub component: Option<String>,
}

/// Lock section of a `check` report (additive).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct LockCheck {
    /// `light.lock` present.
    pub present: bool,
    /// Lock format version (when parseable).
    pub version: Option<u32>,
    /// No lock issues.
    pub actual: bool,
    /// Lock issues.
    pub issues: Vec<LockIssue>,
}

fn issue(
    code: &str,
    severity: LockSeverity,
    message: String,
    action: &str,
    component: Option<String>,
) -> LockIssue {
    LockIssue {
        code: code.to_string(),
        severity,
        message,
        action: action.to_string(),
        component,
    }
}

/// Resolve the default store root when the `archive` feature is enabled.
/// Returns `None` when unavailable (best-effort, never fails).
#[cfg(feature = "archive")]
pub fn default_store_root_opt() -> Option<std::path::PathBuf> {
    crate::store::default_store_root()
        .ok()
        .map(|(root, _)| root)
}

/// `None` without the `archive` feature (store checks are skipped).
#[cfg(not(feature = "archive"))]
pub fn default_store_root_opt() -> Option<std::path::PathBuf> {
    None
}

fn parse_cargo_lock(path: &Path) -> Option<Vec<(String, String)>> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return None;
    };
    let Ok(doc) = text.parse::<toml_edit::DocumentMut>() else {
        return None;
    };
    let mut out = Vec::new();
    if let Some(pkgs) = doc.get("package").and_then(|i| i.as_array_of_tables()) {
        for table in pkgs {
            let name = table
                .get("name")
                .and_then(|i| i.as_str())
                .map(str::to_string);
            let version = table
                .get("version")
                .and_then(|i| i.as_str())
                .map(str::to_string);
            if let (Some(name), Some(version)) = (name, version) {
                out.push((name, version));
            }
        }
    }
    Some(out)
}

#[cfg(feature = "archive")]
fn first_sig_line(text: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let t = l.trim();
        if t.is_empty() || t.starts_with('#') {
            None
        } else {
            Some(t.to_string())
        }
    })
}

#[cfg(feature = "archive")]
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(bytes))
}

/// Verify `light.lock` against `Cargo.toml`, `Cargo.lock` and (optionally)
/// the local store at `store_root`. Returns deterministic issues; empty
/// means up-to-date v2.
pub fn verify_project_lock(project_root: &Path, store_root: Option<&Path>) -> Vec<LockIssue> {
    let mut issues = Vec::new();
    let path = Lockfile::path_in(project_root);
    if !path.is_file() {
        issues.push(issue(
            "lock_missing",
            LockSeverity::Warning,
            "light.lock отсутствует".to_string(),
            "light lock",
            None,
        ));
        return issues;
    }
    let current = match Lockfile::read(project_root) {
        Ok(l) => l,
        Err(e) => {
            issues.push(issue(
                "lock_invalid",
                LockSeverity::Error,
                format!("light.lock не разбирается: {e}"),
                "light lock",
                None,
            ));
            return issues;
        }
    };
    if current.version != LOCK_VERSION {
        issues.push(issue(
            "lock_outdated",
            LockSeverity::Warning,
            format!(
                "light.lock устарел (версия {}, требуется {})",
                current.version, LOCK_VERSION
            ),
            "light lock",
            None,
        ));
    }
    // Expected from Cargo.toml (best-effort).
    let expected = Lockfile::from_project(project_root).ok();
    if let Some(expected) = &expected {
        let d = super::types::diff(&current, expected);
        if !d.is_empty() || current.core != expected.core {
            let mut msg = String::from("light.lock устарел (не соответствует Cargo.toml)");
            if !d.is_empty() {
                msg.push('\n');
                msg.push_str(&d.to_text());
            }
            if current.core != expected.core {
                msg.push_str(&format!(
                    "  ~ light-fw-core: {} → {}\n",
                    current.core, expected.core
                ));
            }
            issues.push(issue(
                "lock_mismatch",
                LockSeverity::Warning,
                msg.trim().to_string(),
                "light lock",
                None,
            ));
        }
    }

    // Cargo.lock (only when present).
    let cargo_lock = project_root.join("Cargo.lock");
    if cargo_lock.is_file() {
        if let Some(pkgs) = parse_cargo_lock(&cargo_lock) {
            let by_name: std::collections::BTreeMap<String, String> = pkgs.into_iter().collect();
            for comp in &current.components {
                match by_name.get(&comp.name) {
                    None => issues.push(issue(
                        "lock_mismatch",
                        LockSeverity::Warning,
                        format!("Cargo.lock не содержит пакет {}", comp.name),
                        "light lock",
                        Some(comp.name.clone()),
                    )),
                    Some(v) if *v != comp.version => issues.push(issue(
                        "lock_mismatch",
                        LockSeverity::Warning,
                        format!(
                            "Cargo.lock: {} {} != light.lock {}",
                            comp.name, v, comp.version
                        ),
                        "light lock",
                        Some(comp.name.clone()),
                    )),
                    _ => {}
                }
            }
            // Extra component packages in Cargo.lock not recorded in light.lock.
            let recorded: std::collections::BTreeSet<&str> =
                current.components.iter().map(|c| c.name.as_str()).collect();
            for (name, version) in &by_name {
                if !recorded.contains(name.as_str())
                    && (crate::registry::ComponentRegistry::builtin()
                        .by_name(name)
                        .is_some()
                        || crate::fetch::is_component_crate_name(name))
                {
                    issues.push(issue(
                        "lock_mismatch",
                        LockSeverity::Warning,
                        format!(
                            "Cargo.lock содержит компонент {} {} без записи в light.lock",
                            name, version
                        ),
                        "light lock",
                        Some(name.clone()),
                    ));
                }
            }
        } else {
            issues.push(issue(
                "lock_invalid",
                LockSeverity::Error,
                "Cargo.lock не разбирается".to_string(),
                "light lock",
                None,
            ));
        }
    }

    // Store checks for components with additive provenance fields.
    let claimed: Vec<&LockComponent> = current
        .components
        .iter()
        .filter(|c| c.pack_sha256.is_some() || c.sha256.is_some() || c.signature.is_some())
        .collect();
    if !claimed.is_empty() {
        #[cfg(feature = "archive")]
        {
            let entries = store_root
                .filter(|root| root.is_dir())
                .and_then(|root| crate::store::Store::open(root).list().ok());
            for comp in &claimed {
                let Some(entries) = &entries else {
                    issues.push(issue(
                        "lock_store_missing",
                        LockSeverity::Warning,
                        format!(
                            "store недоступен, но light.lock заявляет происхождение для {}",
                            comp.name
                        ),
                        "light store verify",
                        Some(comp.name.clone()),
                    ));
                    continue;
                };
                let Some(entry) = entries.iter().find(|e| {
                    (e.manifest.component == comp.name
                        && e.manifest.version.to_string() == comp.version)
                        || e.manifest
                            .crates
                            .iter()
                            .any(|c| c.name == comp.name && c.version.to_string() == comp.version)
                }) else {
                    issues.push(issue(
                        "lock_store_missing",
                        LockSeverity::Warning,
                        format!("store entry для {} {} не найден", comp.name, comp.version),
                        "light store verify",
                        Some(comp.name.clone()),
                    ));
                    continue;
                };
                if let Some(f) = comp.format
                    && f != entry.manifest.pack_format
                {
                    issues.push(issue(
                        "lock_mismatch",
                        LockSeverity::Warning,
                        format!(
                            "{}: формат {} != store {}",
                            comp.name, f, entry.manifest.pack_format
                        ),
                        "light lock",
                        Some(comp.name.clone()),
                    ));
                }
                let store = crate::store::Store::open(store_root.unwrap());
                if let Some(pack_sha) = &comp.pack_sha256
                    && pack_sha != &entry.pack_sha256
                {
                    issues.push(issue(
                        "lock_store_corrupt",
                        LockSeverity::Error,
                        format!("{}: pack_sha256 не совпадает со store", comp.name),
                        "light store verify",
                        Some(comp.name.clone()),
                    ));
                }
                if let Some(pack_sha) = &comp.pack_sha256 {
                    let obj = store.object_path_pub(pack_sha);
                    match std::fs::read(&obj) {
                        Ok(bytes) if sha256_hex(&bytes) != *pack_sha => issues.push(issue(
                            "lock_store_corrupt",
                            LockSeverity::Error,
                            format!("{}: объект store повреждён (sha256)", comp.name),
                            "light store verify",
                            Some(comp.name.clone()),
                        )),
                        Ok(_) => {}
                        Err(_) => issues.push(issue(
                            "lock_store_missing",
                            LockSeverity::Error,
                            format!("{}: объект store отсутствует", comp.name),
                            "light store verify",
                            Some(comp.name.clone()),
                        )),
                    }
                }
                if let Some(crate_entry) = entry
                    .manifest
                    .crates
                    .iter()
                    .find(|c| c.name == comp.name && c.version.to_string() == comp.version)
                {
                    if let Some(sha) = &comp.sha256
                        && *sha != crate_entry.sha256
                    {
                        issues.push(issue(
                            "lock_store_corrupt",
                            LockSeverity::Error,
                            format!("{}: sha256 не совпадает со store manifest", comp.name),
                            "light store verify",
                            Some(comp.name.clone()),
                        ));
                    }
                    let crate_dir = store.crate_path_pub(&comp.name, &comp.version);
                    if !crate_dir.is_dir() {
                        issues.push(issue(
                            "lock_store_missing",
                            LockSeverity::Error,
                            format!("{}: crate в store отсутствует", comp.name),
                            "light store verify",
                            Some(comp.name.clone()),
                        ));
                    } else if let Ok(actual) = store.crate_dir_hash(&comp.name, &comp.version)
                        && actual != crate_entry.sha256
                    {
                        issues.push(issue(
                            "lock_store_corrupt",
                            LockSeverity::Error,
                            format!("{}: crate в store повреждён (sha256)", comp.name),
                            "light store verify",
                            Some(comp.name.clone()),
                        ));
                    }
                }
                if let Some(sig) = &comp.signature {
                    let sig_path = store
                        .sig_path_pub(comp.pack_sha256.as_deref().unwrap_or(&entry.pack_sha256));
                    match std::fs::read_to_string(&sig_path) {
                        Ok(text) => {
                            if first_sig_line(&text).as_deref() != Some(sig.as_str()) {
                                issues.push(issue(
                                    "lock_signature_mismatch",
                                    LockSeverity::Error,
                                    format!("{}: подпись не совпадает с store .sig", comp.name),
                                    "light store verify",
                                    Some(comp.name.clone()),
                                ));
                            }
                        }
                        Err(_) => issues.push(issue(
                            "lock_store_missing",
                            LockSeverity::Error,
                            format!("{}: .sig в store отсутствует", comp.name),
                            "light store verify",
                            Some(comp.name.clone()),
                        )),
                    }
                }
            }
        }
        #[cfg(not(feature = "archive"))]
        {
            let _ = store_root;
            for comp in &claimed {
                issues.push(issue(
                    "lock_store_missing",
                    LockSeverity::Warning,
                    format!(
                        "store-проверка недоступна (нет фичи archive) для {}",
                        comp.name
                    ),
                    "light store verify",
                    Some(comp.name.clone()),
                ));
            }
        }
    }
    issues
}
