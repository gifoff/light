//! ТЗ 0.25.0 S3.2: формат signed deterministic component pack (`.lightpack`).
//!
//! Layout: `manifest.json` + `vendor/<crate>/<files>` + detached `.sig`.
//! Crate-tree hash: for each crate, sorted relative paths; for each file
//! feed `path` + NUL + decimal length + NUL + file bytes into SHA-256;
//! hex lowercase. `size` is total vendored file bytes. Tar entries sorted
//! by forward-slash path, mtime 0, uid/gid 0, no names, modes 0644/0755,
//! gzip header mtime 0 and no filename.

pub mod signature;

pub use signature::{Ed25519Verifier, SignatureVerifier};

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use base64::Engine;

use crate::error::Error;

/// Current pack format version.
pub const PACK_FORMAT: u32 = 1;

/// One vendor file: `(archive path, bytes)`.
pub type VendorEntry = (String, Vec<u8>);

/// One vendored crate in a manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackCrate {
    /// Crate name.
    pub name: String,
    /// Crate version.
    pub version: semver::Version,
    /// SHA-256 of the deterministic canonical crate tree (see module docs).
    pub sha256: String,
}

/// Pack manifest (`manifest.json` inside the archive).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackManifest {
    /// Format version (must be [`PACK_FORMAT`]).
    pub pack_format: u32,
    /// Component/crate name.
    pub component: String,
    /// Component version.
    pub version: semver::Version,
    /// Core compatibility requirement.
    pub light_compat: semver::VersionReq,
    /// Sorted/deduped features.
    pub features: Vec<String>,
    /// Sorted/deduped tags.
    pub tags: Vec<String>,
    /// Crates sorted by name then version; non-empty.
    pub crates: Vec<PackCrate>,
    /// Total uncompressed bytes of vendored files.
    pub size: u64,
    /// Build date `YYYY-MM-DD`.
    pub date: String,
}

impl PackManifest {
    /// Canonical pretty JSON plus trailing newline.
    pub fn to_canonical_json(&self) -> crate::error::Result<String> {
        let mut s = serde_json::to_string_pretty(self)?;
        s.push('\n');
        Ok(s)
    }
}

/// Result of [`build_pack`].
#[derive(Debug, Clone)]
pub struct PackBuildResult {
    /// Manifest written into the archive.
    pub manifest: PackManifest,
    /// Archive path.
    pub path: PathBuf,
    /// Detached signature path (`<path>.sig`).
    pub signature_path: PathBuf,
}

/// Result of [`inspect_pack`].
#[derive(Debug, Clone)]
pub struct PackInspectResult {
    /// Manifest from the archive.
    pub manifest: PackManifest,
    /// Signature verified over exact archive bytes.
    pub signature_verified: bool,
    /// Crate hashes and size recomputed.
    pub checksums_verified: bool,
    /// `light_compat` matches the current core version.
    pub compatible: bool,
    /// Format version.
    pub format: u32,
}

/// Stable machine code for a pack error.
pub fn pack_code(err: &Error) -> &'static str {
    match err {
        Error::PackSignatureInvalid(_) => "pack_signature_invalid",
        Error::PackChecksumMismatch(_) => "pack_checksum_mismatch",
        Error::PackIncompatible(_) => "pack_incompatible",
        Error::PackUnsupportedFormat(_) => "pack_unsupported_format",
        Error::PackCorrupt(_) => "pack_corrupt",
        Error::PackKeyInvalid(_) => "pack_key_invalid",
        Error::Pack(_) => "pack",
        _ => "pack",
    }
}

fn corrupt(msg: impl Into<String>) -> Error {
    Error::PackCorrupt(msg.into())
}
fn checksum(msg: impl Into<String>) -> Error {
    Error::PackChecksumMismatch(msg.into())
}

fn sorted_dedup(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v.dedup();
    v
}

fn validate_date(date: &str) -> crate::error::Result<()> {
    let parts: Vec<&str> = date.split('-').collect();
    if parts.len() != 3 || parts[0].len() != 4 || parts[1].len() != 2 || parts[2].len() != 2 {
        return Err(Error::Pack(format!(
            "invalid date {date:?}: expected YYYY-MM-DD"
        )));
    }
    let (y, m, d) = (
        parts[0].parse::<u32>(),
        parts[1].parse::<u32>(),
        parts[2].parse::<u32>(),
    );
    let (y, m, d) = match (y, m, d) {
        (Ok(y), Ok(m), Ok(d)) => (y, m, d),
        _ => return Err(Error::Pack(format!("invalid date {date:?}"))),
    };
    let dim = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => return Err(Error::Pack(format!("invalid month in date {date:?}"))),
    };
    if !(1..=dim).contains(&d) {
        return Err(Error::Pack(format!("invalid day in date {date:?}")));
    }
    Ok(())
}

/// Current UTC date as `YYYY-MM-DD` (no chrono dependency).
pub fn today_utc() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    // Civil date from days since epoch (Howard Hinnant algorithm).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_097) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

pub(crate) fn crate_tree_hash(files: &[(String, Vec<u8>)]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    for (path, bytes) in files {
        h.update(path.as_bytes());
        h.update(b"\0");
        h.update(bytes.len().to_string().as_bytes());
        h.update(b"\0");
        h.update(bytes);
    }
    hex::encode(h.finalize())
}

fn relative_slash(base: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(base).ok()?;
    let mut parts = Vec::new();
    for c in rel.components() {
        parts.push(c.as_os_str().to_string_lossy().into_owned());
    }
    Some(parts.join("/"))
}

struct DiscoveredCrate {
    name: String,
    version: semver::Version,
    dir: PathBuf,
}

fn workspace_version(parent: &Path) -> Option<semver::Version> {
    let text = std::fs::read_to_string(parent.join("Cargo.toml")).ok()?;
    let mut in_ws = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_ws = t == "[workspace.package]";
            continue;
        }
        if in_ws
            && let Some(rest) = t.strip_prefix("version")
            && let Some(v) = rest.trim_start().strip_prefix('=')
        {
            return semver::Version::parse(v.trim().trim_matches('"')).ok();
        }
    }
    None
}

fn read_crate_toml(dir: &Path) -> Option<(String, semver::Version)> {
    let text = std::fs::read_to_string(dir.join("Cargo.toml")).ok()?;
    let mut workspace = false;
    let mut in_package = false;
    let mut name = None;
    let mut version = None;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_package = t == "[package]";
            continue;
        }
        if !in_package {
            continue;
        }
        if let Some(rest) = t.strip_prefix("name") {
            if let Some(v) = rest.trim_start().strip_prefix('=') {
                name = Some(v.trim().trim_matches('"').to_owned());
            }
        } else if let Some(rest) = t.strip_prefix("version")
            && let Some(v) = rest.trim_start().strip_prefix('=')
        {
            version = semver::Version::parse(v.trim().trim_matches('"')).ok();
        } else if t.starts_with("version.workspace") {
            workspace = true;
        }
    }
    let version = version.or_else(|| {
        if workspace {
            dir.ancestors().find_map(workspace_version)
        } else {
            None
        }
    })?;
    Some((name?, version))
}

fn discover_crates(source_dir: &Path) -> crate::error::Result<Vec<DiscoveredCrate>> {
    if !source_dir.is_dir() {
        return Err(Error::Pack(format!(
            "source dir does not exist or is not a directory: {}",
            source_dir.display()
        )));
    }
    if let Some((name, version)) = read_crate_toml(source_dir) {
        return Ok(vec![DiscoveredCrate {
            name,
            version,
            dir: source_dir.to_owned(),
        }]);
    }
    let mut out = Vec::new();
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(source_dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            entries.push(entry.path());
        }
    }
    entries.sort();
    for dir in entries {
        if let Some((name, version)) = read_crate_toml(&dir) {
            out.push(DiscoveredCrate { name, version, dir });
        }
    }
    if out.is_empty() {
        return Err(Error::Pack(
            "no crates found: source dir must contain Cargo.toml or crate subdirectories"
                .to_owned(),
        ));
    }
    out.sort_by(|a, b| a.name.cmp(&b.name).then(a.version.cmp(&b.version)));
    Ok(out)
}

fn collect_files(dir: &Path) -> crate::error::Result<Vec<(String, Vec<u8>)>> {
    let mut files = Vec::new();
    let mut stack = vec![dir.to_owned()];
    while let Some(current) = stack.pop() {
        for entry in std::fs::read_dir(&current)? {
            let entry = entry?;
            let ft = entry.file_type()?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if ft.is_dir() {
                if name != "target" && name != ".git" {
                    stack.push(entry.path());
                }
            } else if ft.is_file() {
                let rel = relative_slash(dir, &entry.path())
                    .ok_or_else(|| Error::Pack("file outside source dir".to_owned()))?;
                files.push((rel, std::fs::read(entry.path())?));
            } else {
                return Err(Error::Pack(format!(
                    "non-file entry not allowed in pack source: {}",
                    entry.path().display()
                )));
            }
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(files)
}

/// Build a deterministic signed pack.
///
/// `seed` is a 32-byte Ed25519 seed. Requires the `signature` feature for
/// signing; without it returns a `pack_signature_invalid`-adjacent clear error.
#[allow(clippy::too_many_arguments)]
pub fn build_pack(
    source_dir: &Path,
    component: &str,
    version: semver::Version,
    light_compat: semver::VersionReq,
    features: Vec<String>,
    tags: Vec<String>,
    date: &str,
    out: &Path,
    seed: &[u8],
) -> crate::error::Result<PackBuildResult> {
    if component.trim().is_empty() {
        return Err(Error::Pack("component name must not be empty".to_owned()));
    }
    validate_date(date)?;
    if seed.len() != 32 {
        return Err(Error::PackKeyInvalid(
            "signing key seed must be 32 bytes (64 hex chars)".to_owned(),
        ));
    }
    let crates = discover_crates(source_dir)?;
    let mut pack_crates = Vec::new();
    let mut vendor: Vec<(String, Vec<u8>)> = Vec::new(); // (archive path, bytes)
    let mut total_size: u64 = 0;
    for c in &crates {
        let files = collect_files(&c.dir)?;
        if files.is_empty() {
            return Err(Error::Pack(format!("crate {} has no files", c.name)));
        }
        total_size += files.iter().map(|(_, b)| b.len() as u64).sum::<u64>();
        pack_crates.push(PackCrate {
            name: c.name.clone(),
            version: c.version.clone(),
            sha256: crate_tree_hash(&files),
        });
        for (rel, bytes) in files {
            vendor.push((format!("vendor/{}/{}", c.name, rel), bytes));
        }
    }
    pack_crates.sort_by(|a, b| a.name.cmp(&b.name).then(a.version.cmp(&b.version)));
    let manifest = PackManifest {
        pack_format: PACK_FORMAT,
        component: component.to_owned(),
        version,
        light_compat,
        features: sorted_dedup(features),
        tags: sorted_dedup(tags),
        crates: pack_crates,
        size: total_size,
        date: date.to_owned(),
    };
    vendor.sort_by(|a, b| a.0.cmp(&b.0));
    let signature_path = write_deterministic_pack(out, &manifest, &vendor, seed)?;
    Ok(PackBuildResult {
        manifest,
        path: out.to_owned(),
        signature_path,
    })
}

/// Write a deterministic signed archive for `manifest` + `vendor` entries.
/// Public so tests (and future tooling) can re-sign tampered archives.
pub fn write_deterministic_pack(
    out: &Path,
    manifest: &PackManifest,
    vendor: &[(String, Vec<u8>)],
    seed: &[u8],
) -> crate::error::Result<PathBuf> {
    let manifest_bytes = manifest.to_canonical_json()?.into_bytes();
    let mut sorted_vendor = vendor.to_vec();
    sorted_vendor.sort_by(|a, b| a.0.cmp(&b.0));
    let mut paths: Vec<(String, Option<Vec<u8>>)> =
        vec![("manifest.json".to_owned(), Some(manifest_bytes))];
    let mut dirs: Vec<String> = Vec::new();
    for (p, _) in &sorted_vendor {
        let mut acc = String::new();
        for part in p.split('/').take(p.split('/').count() - 1) {
            acc.push_str(part);
            dirs.push(acc.clone());
            acc.push('/');
        }
    }
    dirs.sort();
    dirs.dedup();
    for d in &dirs {
        paths.push((d.clone(), None));
    }
    for (p, bytes) in &sorted_vendor {
        paths.push((p.clone(), Some(bytes.clone())));
    }
    paths.sort_by(|a, b| a.0.cmp(&b.0));
    let mut tar_bytes = Vec::new();
    {
        let mut builder = tar::Builder::new(&mut tar_bytes);
        for (path, data) in &paths {
            let mut header = tar::Header::new_ustar();
            header.set_path(path)?;
            header.set_mtime(0);
            header.set_uid(0);
            header.set_gid(0);
            header.set_username("")?;
            header.set_groupname("")?;
            match data {
                Some(bytes) => {
                    header.set_size(bytes.len() as u64);
                    header.set_mode(0o644);
                    header.set_cksum();
                    builder.append(&header, bytes.as_slice())?;
                }
                None => {
                    header.set_size(0);
                    header.set_mode(0o755);
                    header.set_entry_type(tar::EntryType::Directory);
                    header.set_cksum();
                    builder.append(&header, &[] as &[u8])?;
                }
            }
        }
        builder.finish()?;
    }
    let mut gz_bytes = Vec::new();
    {
        let mut enc = flate2::GzBuilder::new()
            .mtime(0)
            .write(&mut gz_bytes, flate2::Compression::default());
        use std::io::Write;
        enc.write_all(&tar_bytes)?;
        enc.finish()?;
    }
    if let Some(parent) = out.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(out, &gz_bytes)?;
    let sig_path = PathBuf::from(format!("{}.sig", out.display()));
    let sig = signature::sign_bytes(seed, &gz_bytes)?;
    std::fs::write(
        &sig_path,
        format!(
            "{}\n",
            base64::engine::general_purpose::STANDARD.encode(sig)
        ),
    )?;
    Ok(sig_path)
}

/// Parse a hex 32-byte key file.
pub fn parse_hex_key(content: &str) -> crate::error::Result<[u8; 32]> {
    let trimmed = content.trim();
    let bytes = hex::decode(trimmed).map_err(|e| Error::PackKeyInvalid(e.to_string()))?;
    if bytes.len() != 32 {
        return Err(Error::PackKeyInvalid(
            "key must be 32 bytes (64 hex chars)".to_owned(),
        ));
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(&bytes);
    Ok(out)
}

/// Parse a `.sig` sidecar: first non-comment, non-empty line, base64 64 bytes.
pub fn parse_signature(content: &str) -> crate::error::Result<Vec<u8>> {
    for line in content.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(t)
            .map_err(|e| Error::PackSignatureInvalid(e.to_string()))?;
        if bytes.len() != 64 {
            return Err(Error::PackSignatureInvalid(
                "signature must be 64 bytes".to_owned(),
            ));
        }
        return Ok(bytes);
    }
    Err(Error::PackSignatureInvalid(
        "signature file is empty".to_owned(),
    ))
}

fn effective_core_version() -> Option<semver::Version> {
    semver::Version::parse(env!("CARGO_PKG_VERSION"))
        .ok()
        .map(|mut v| {
            v.pre = semver::Prerelease::EMPTY;
            v.build = semver::BuildMetadata::EMPTY;
            v
        })
}

fn safe_path(path: &Path) -> bool {
    if path.is_absolute() {
        return false;
    }
    for c in path.components() {
        match c {
            std::path::Component::Normal(_) => {}
            std::path::Component::CurDir => return false,
            std::path::Component::ParentDir => return false,
            _ => return false,
        }
    }
    true
}

/// Extract manifest + vendor entries from a pack archive (no signature/
/// checksum/compat checks). Used by the local store for manifest parsing.
pub fn extract_pack(path: &Path) -> crate::error::Result<(PackManifest, Vec<VendorEntry>)> {
    let archive_bytes =
        std::fs::read(path).map_err(|e| corrupt(format!("cannot read pack: {e}")))?;
    let decoded = {
        let mut dec = flate2::read::GzDecoder::new(&archive_bytes[..]);
        let mut buf = Vec::new();
        std::io::Read::read_to_end(&mut dec, &mut buf)
            .map_err(|e| corrupt(format!("gzip decompress failed: {e}")))?;
        buf
    };
    let mut seen = BTreeMap::new();
    let mut manifest_bytes: Option<Vec<u8>> = None;
    let mut vendor: Vec<(String, Vec<u8>)> = Vec::new();
    {
        let mut archive = tar::Archive::new(&decoded[..]);
        let entries = archive
            .entries()
            .map_err(|e| corrupt(format!("tar read failed: {e}")))?;
        for entry in entries {
            let mut entry = entry.map_err(|e| corrupt(format!("tar entry failed: {e}")))?;
            let p_path = entry
                .path()
                .map_err(|_| corrupt("invalid tar path"))?
                .into_owned();
            let p = p_path.to_string_lossy().into_owned();
            if !safe_path(&p_path) {
                return Err(corrupt(format!("unsafe tar path: {p}")));
            }
            if seen.contains_key(&p) {
                return Err(corrupt(format!("duplicate tar entry: {p}")));
            }
            seen.insert(p.clone(), ());
            match entry.header().entry_type() {
                tar::EntryType::Regular => {}
                tar::EntryType::Directory => continue,
                _ => return Err(corrupt(format!("forbidden tar entry type for {p}"))),
            }
            let mut data = Vec::new();
            std::io::Read::read_to_end(&mut entry, &mut data)
                .map_err(|e| corrupt(format!("tar read failed for {p}: {e}")))?;
            if p == "manifest.json" {
                manifest_bytes = Some(data);
            } else if p.starts_with("vendor/") {
                vendor.push((p, data));
            } else {
                return Err(corrupt(format!("unexpected archive entry: {p}")));
            }
        }
    }
    let manifest_bytes = manifest_bytes.ok_or_else(|| corrupt("manifest.json missing"))?;
    let manifest: PackManifest = serde_json::from_slice(&manifest_bytes).map_err(|e| {
        if e.to_string().contains("pack_format") {
            Error::PackUnsupportedFormat(e.to_string())
        } else {
            corrupt(format!("manifest.json parse failed: {e}"))
        }
    })?;
    if manifest.pack_format != PACK_FORMAT {
        return Err(Error::PackUnsupportedFormat(format!(
            "unsupported pack_format {} (expected {})",
            manifest.pack_format, PACK_FORMAT
        )));
    }
    Ok((manifest, vendor))
}

/// Inspect and verify a pack. `pubkey` and `signature` are raw bytes
/// (32-byte pubkey, 64-byte signature).
pub fn inspect_pack(
    path: &Path,
    pubkey: &[u8],
    signature: &[u8],
) -> crate::error::Result<PackInspectResult> {
    if pubkey.len() != 32 {
        return Err(Error::PackKeyInvalid(
            "public key must be 32 bytes".to_owned(),
        ));
    }
    if signature.len() != 64 {
        return Err(Error::PackSignatureInvalid(
            "signature must be 64 bytes".to_owned(),
        ));
    }
    let archive_bytes =
        std::fs::read(path).map_err(|e| corrupt(format!("cannot read pack: {e}")))?;
    let (manifest, vendor) = extract_pack(path)?;
    if manifest.crates.is_empty() {
        return Err(checksum("manifest has no crates"));
    }
    let core = effective_core_version()
        .ok_or_else(|| Error::PackIncompatible("cannot parse current core version".to_owned()))?;
    if !manifest.light_compat.matches(&core) {
        return Err(Error::PackIncompatible(format!(
            "light_compat {} does not match core {core}",
            manifest.light_compat
        )));
    }
    // Checksums: group vendor by crate, recompute, ensure no unlisted/missing.
    let total: u64 = vendor.iter().map(|(_, b)| b.len() as u64).sum();
    if total != manifest.size {
        return Err(checksum(format!(
            "size mismatch: manifest {} vs actual {total}",
            manifest.size
        )));
    }
    let mut by_crate: BTreeMap<String, Vec<(String, Vec<u8>)>> = BTreeMap::new();
    for (p, bytes) in &vendor {
        let rest = p.strip_prefix("vendor/").unwrap_or(p);
        let (crate_name, rel) = rest
            .split_once('/')
            .ok_or_else(|| checksum(format!("vendor entry without relative path: {p}")))?;
        by_crate
            .entry(crate_name.to_owned())
            .or_default()
            .push((rel.to_owned(), bytes.clone()));
    }
    let listed: std::collections::BTreeSet<String> =
        manifest.crates.iter().map(|c| c.name.clone()).collect();
    for name in by_crate.keys() {
        if !listed.contains(name) {
            return Err(checksum(format!("unlisted crate in vendor: {name}")));
        }
    }
    for pack_crate in &manifest.crates {
        let files = by_crate
            .get(&pack_crate.name)
            .ok_or_else(|| checksum(format!("missing vendor files for {}", pack_crate.name)))?;
        if files.is_empty() {
            return Err(checksum(format!("no vendor files for {}", pack_crate.name)));
        }
        let mut sorted = files.clone();
        sorted.sort_by(|a, b| a.0.cmp(&b.0));
        if crate_tree_hash(&sorted) != pack_crate.sha256 {
            return Err(checksum(format!(
                "checksum mismatch for crate {}",
                pack_crate.name
            )));
        }
    }
    let verifier = signature::Ed25519Verifier::from_pubkey_bytes(pubkey)
        .map_err(|e| Error::PackKeyInvalid(e.to_string()))?;
    verifier.verify(&archive_bytes, signature)?;
    Ok(PackInspectResult {
        manifest,
        signature_verified: true,
        checksums_verified: true,
        compatible: true,
        format: PACK_FORMAT,
    })
}

#[cfg(test)]
mod tests;
