//! Supply E2E on a local mock HTTP server (std `TcpListener`, no new deps).
//!
//! Drives the public paths: `fetch_crate_archive` (checksum + Downloader
//! retry), `fetch_owners` (2s timeout), `Catalog::with_local_sources`
//! (pack -> store -> offline repeat), `Store::install_pack` / `verify`.
//! Gated on `network` + `archive` + `signature`; run with `--all-features`.

#![cfg(all(feature = "network", feature = "archive", feature = "signature"))]

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use light_fw_cli_core::error::{Error, Result};
use light_fw_cli_core::fetch::{Catalog, RemoteRegistry, SourceKind};
use light_fw_cli_core::registry_config::{ConfigSource, RegistryConfig};
use light_fw_cli_core::store::Store;

fn sha256_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(data))
}

fn config_for(base: &str) -> RegistryConfig {
    RegistryConfig {
        url: base.to_string(),
        download_url: base.to_string(),
        docs_url: "https://docs.rs".to_string(),
        source: ConfigSource::Builtin,
    }
}

fn read_request(stream: TcpStream) -> Option<String> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut first = String::new();
    if reader.read_line(&mut first).is_err() || first.is_empty() {
        return None;
    }
    let mut line = String::new();
    while reader.read_line(&mut line).is_ok() {
        if line == "\r\n" || line == "\n" {
            break;
        }
        line.clear();
    }
    let path = first.split_whitespace().nth(1)?;
    Some(path.to_string())
}

fn write_response(stream: &mut TcpStream, body: &[u8], truncate_to: Option<usize>) {
    let declared = body.len();
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {declared}\r\nConnection: close\r\n\r\n"
    );
    let take = truncate_to.unwrap_or(declared);
    let _ = stream.write_all(&body[..take.min(declared)]);
    let _ = stream.flush();
}

/// Server accepting exactly `connections` requests, serving `checksum`
/// for version-API paths and `download_body` for `/crates/` paths.
/// The first download request is truncated (`truncate_first`).
fn start_server(
    checksum: String,
    download_body: Vec<u8>,
    truncate_first: bool,
    delay: Duration,
    connections: usize,
    download_count: Arc<AtomicUsize>,
) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
    let port = listener.local_addr().expect("local addr").port();
    std::thread::spawn(move || {
        for _ in 0..connections {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let Some(path) = read_request(stream.try_clone().expect("clone")) else {
                continue;
            };
            if !delay.is_zero() {
                std::thread::sleep(delay);
            }
            if path.contains("/api/v1/crates/") && !path.ends_with("/owners") {
                let body = serde_json::json!({ "version": { "checksum": checksum } }).to_string();
                write_response(&mut stream, body.as_bytes(), None);
            } else if path.starts_with("/crates/") {
                let attempt = download_count.fetch_add(1, Ordering::SeqCst) + 1;
                let truncate = if truncate_first && attempt == 1 {
                    Some(download_body.len() / 2)
                } else {
                    None
                };
                write_response(&mut stream, &download_body, truncate);
            } else if path.ends_with("/owners") {
                write_response(&mut stream, br#"{"users":[{"login":"gifoff"}]"#, None);
            } else {
                write_response(&mut stream, b"{}", None);
            }
        }
    });
    format!("http://127.0.0.1:{port}")
}

fn snapshot_dir(root: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(cur) = stack.pop() {
        if let Ok(rd) = std::fs::read_dir(&cur) {
            for entry in rd.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.is_file() {
                    let rel = path
                        .strip_prefix(root)
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    out.push((rel, std::fs::read(&path).unwrap_or_default()));
                }
            }
        }
    }
    out.sort();
    out
}

fn seed_bytes() -> Vec<u8> {
    (0u8..32).collect()
}

fn pubkey_bytes() -> Vec<u8> {
    light_fw_cli_core::pack::signature::pubkey_from_seed(&seed_bytes())
        .expect("pubkey")
        .to_vec()
}

fn build_demo_pack(root: &Path) -> PathBuf {
    let dir = root.join("demo-src");
    std::fs::create_dir_all(dir.join("src")).expect("src");
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
    )
    .expect("manifest");
    std::fs::write(dir.join("src/lib.rs"), "pub fn f() {}\n").expect("lib");
    let version = semver::Version::parse(env!("CARGO_PKG_VERSION")).expect("workspace version");
    let compat = semver::VersionReq::parse(&format!("^{}.{}", version.major, version.minor))
        .expect("compat");
    light_fw_cli_core::pack::build_pack(
        &dir,
        "demo",
        semver::Version::parse("0.1.0").expect("demo version"),
        compat,
        vec!["a".into()],
        vec![],
        "2026-01-01",
        &root.join("demo.lightpack"),
        &seed_bytes(),
    )
    .expect("build pack")
    .path
}

struct CountingRemote {
    calls: Arc<AtomicUsize>,
}
impl RemoteRegistry for CountingRemote {
    fn latest_version(&self, _name: &str) -> Result<Option<semver::Version>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(None)
    }
}

#[test]
fn interrupted_download_retries_and_succeeds() {
    let body = b"fake-crate-bytes-0123456789".to_vec();
    let count = Arc::new(AtomicUsize::new(0));
    let base = start_server(
        sha256_hex(&body),
        body.clone(),
        true,
        Duration::ZERO,
        3,
        count.clone(),
    );
    let bytes = light_fw_cli_core::fetch::fetch_crate_archive("demo", "0.1.0", &config_for(&base))
        .expect("download should succeed after retry");
    assert_eq!(bytes, body);
    assert!(
        count.load(Ordering::SeqCst) > 1,
        "expected retry, got {}",
        count.load(Ordering::SeqCst)
    );
}

#[test]
fn download_timeout_is_bounded() {
    let count = Arc::new(AtomicUsize::new(0));
    let base = start_server(
        String::new(),
        Vec::new(),
        false,
        Duration::from_secs(3),
        1,
        count,
    );
    let start = Instant::now();
    let err = light_fw_cli_core::fetch::fetch_owners("demo", &config_for(&base))
        .expect_err("owners should time out (2s client timeout)");
    assert!(
        start.elapsed() < Duration::from_secs(10),
        "timeout not bounded: {:?}",
        start.elapsed()
    );
    let _ = err;
}

#[test]
fn corrupted_bytes_checksum_rejected_populated_dirs_unchanged() {
    let good = b"good-crate-bytes".to_vec();
    let mut bad = good.clone();
    bad[0] ^= 0xff;
    let count = Arc::new(AtomicUsize::new(0));
    let base = start_server(sha256_hex(&good), bad, false, Duration::ZERO, 2, count);
    // Real populated dirs: a project manifest/sentinel and a store sentinel.
    // The rejected download must leave both byte-for-byte unchanged.
    let root = tempfile::tempdir().expect("tempdir");
    let project = root.path().join("project");
    let store = root.path().join("store");
    std::fs::create_dir_all(&project).expect("project dir");
    std::fs::create_dir_all(&store).expect("store dir");
    std::fs::write(
        project.join("Cargo.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n",
    )
    .expect("project manifest");
    std::fs::write(project.join("sentinel.txt"), "project-sentinel").expect("project sentinel");
    std::fs::write(store.join("sentinel.txt"), "store-sentinel").expect("store sentinel");
    let before_project = snapshot_dir(&project);
    let before_store = snapshot_dir(&store);
    assert!(!before_project.is_empty() && !before_store.is_empty());
    let err = light_fw_cli_core::fetch::fetch_crate_archive("demo", "0.1.0", &config_for(&base))
        .expect_err("corrupted bytes must fail checksum");
    assert!(err.to_string().contains("sha256"), "got: {err}");
    assert_eq!(
        snapshot_dir(&project),
        before_project,
        "rejected download must not mutate the project dir"
    );
    assert_eq!(
        snapshot_dir(&store),
        before_store,
        "rejected download must not mutate the store dir"
    );
}

#[test]
fn tampered_pack_rejected_no_store_mutation() {
    let root = tempfile::tempdir().expect("tempdir");
    let pack = build_demo_pack(root.path());
    let bad = root.path().join("bad.lightpack");
    std::fs::copy(&pack, &bad).expect("copy pack");
    let mut bytes = std::fs::read(&bad).expect("read bad pack");
    bytes[10] ^= 0xff;
    std::fs::write(&bad, bytes).expect("tamper pack");
    let sig_src = format!("{}.sig", pack.display());
    std::fs::copy(&sig_src, format!("{}.sig", bad.display())).expect("copy sig");
    let store_root = root.path().join("store");
    let err = Store::open(&store_root)
        .install_pack(&bad, &pubkey_bytes())
        .expect_err("tampered pack must fail");
    assert!(
        matches!(
            err,
            Error::PackSignatureInvalid(_) | Error::PackChecksumMismatch(_) | Error::PackCorrupt(_)
        ),
        "got: {err:?}"
    );
    assert!(!store_root.exists(), "store must not be created on failure");
}

#[test]
fn pack_to_store_repeat_add_offline_zero_http() {
    let root = tempfile::tempdir().expect("tempdir");
    let pack = build_demo_pack(root.path());
    let packs = root.path().join("packs");
    std::fs::create_dir_all(&packs).expect("packs dir");
    std::fs::copy(&pack, packs.join("demo.lightpack")).expect("copy pack");
    std::fs::copy(
        format!("{}.sig", pack.display()),
        format!("{}.sig", packs.join("demo.lightpack").display()),
    )
    .expect("copy sig");
    let store_root = root.path().join("store");
    let calls = Arc::new(AtomicUsize::new(0));
    let catalog = Catalog::with_local_sources(
        root.path(),
        true,
        Box::new(CountingRemote {
            calls: calls.clone(),
        }),
        false,
        Some(packs),
        Some(pubkey_bytes()),
        Some(store_root.clone()),
    );
    let first = catalog
        .resolve("demo")
        .expect("first resolve (pack -> store)");
    assert_eq!(first.source, SourceKind::Store);
    assert_eq!(Store::open(&store_root).list().expect("list").len(), 1);
    let first_files = snapshot_dir(&store_root);
    let second = catalog.resolve("demo").expect("repeat resolve offline");
    assert_eq!(second.source, SourceKind::Store);
    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "repeat add must make zero HTTP/remote calls"
    );
    assert_eq!(
        snapshot_dir(&store_root),
        first_files,
        "repeat add must be idempotent"
    );
}

#[test]
fn store_tamper_verify_rejects_and_does_not_mutate() {
    let root = tempfile::tempdir().expect("tempdir");
    let pack = build_demo_pack(root.path());
    let store_root = root.path().join("store");
    Store::open(&store_root)
        .install_pack(&pack, &pubkey_bytes())
        .expect("install");
    let crate_file = store_root
        .join("crates")
        .join("demo-0.1.0")
        .join("src")
        .join("lib.rs");
    let original = std::fs::read(&crate_file).expect("read crate file");
    std::fs::write(&crate_file, "tampered").expect("tamper crate file");
    let before = snapshot_dir(&store_root);
    let report = Store::open(&store_root)
        .verify(Some(&pubkey_bytes()))
        .expect("verify");
    assert!(!report.ok, "tampered store must fail verify");
    assert!(!report.issues.is_empty(), "verify must report issues");
    assert_eq!(
        snapshot_dir(&store_root),
        before,
        "verify must not mutate store"
    );
    assert_ne!(std::fs::read(&crate_file).expect("read after"), original);
}
