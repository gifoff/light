use super::*;
#[cfg(feature = "signature")]
use crate::pack::signature::pubkey_from_seed;
#[cfg(feature = "signature")]
use crate::pack::{build_pack, parse_signature};
use std::path::PathBuf;

#[cfg(feature = "signature")]
fn seed() -> Vec<u8> {
    (0u8..32).collect()
}
#[cfg(feature = "signature")]
fn pubkey() -> [u8; 32] {
    pubkey_from_seed(&seed()).unwrap()
}
#[cfg(feature = "signature")]
fn compat() -> semver::VersionReq {
    let v = semver::Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
    semver::VersionReq::parse(&format!("^{}.{}", v.major, v.minor)).unwrap()
}
#[cfg(feature = "signature")]
fn make_crate(root: &Path, name: &str, version: &str) -> PathBuf {
    let dir = root.join(name);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        format!("[package]\nname = \"{name}\"\nversion = \"{version}\"\n"),
    )
    .unwrap();
    std::fs::write(dir.join("src/lib.rs"), "pub fn f() {}\n").unwrap();
    dir
}
#[cfg(feature = "signature")]
fn build_fixture(root: &Path) -> crate::pack::PackBuildResult {
    let src = make_crate(root, "demo", "0.1.0");
    build_pack(
        &src,
        "demo",
        semver::Version::parse("0.1.0").unwrap(),
        compat(),
        vec!["a".into()],
        vec![],
        "2026-01-01",
        &root.join("demo.lightpack"),
        &seed(),
    )
    .unwrap()
}

#[test]
fn root_resolver_all_branches() {
    let env = |k: &str| match k {
        "LIGHT_STORE" => Some("/custom/store".to_owned()),
        _ => None,
    };
    let (p, s) = resolve_store_root(&env, "windows").unwrap();
    assert_eq!(p, PathBuf::from("/custom/store"));
    assert_eq!(s, StoreRootSource::Env);
    let env2 = |k: &str| match k {
        "LIGHT_STORE" => Some(String::new()),
        "LOCALAPPDATA" => Some("C:\\AppData".to_owned()),
        _ => None,
    };
    let (p, s) = resolve_store_root(&env2, "windows").unwrap();
    assert_eq!(p, PathBuf::from("C:\\AppData").join("light").join("store"));
    assert_eq!(s, StoreRootSource::LocalAppData);
    let env3 = |k: &str| match k {
        "XDG_DATA_HOME" => Some("/xdg".to_owned()),
        "HOME" => Some("/home/u".to_owned()),
        _ => None,
    };
    let (p, s) = resolve_store_root(&env3, "linux").unwrap();
    assert_eq!(p, PathBuf::from("/xdg").join("light").join("store"));
    assert_eq!(s, StoreRootSource::Xdg);
    let env4 = |k: &str| match k {
        "HOME" => Some("/home/u".to_owned()),
        _ => None,
    };
    let (p, s) = resolve_store_root(&env4, "linux").unwrap();
    assert_eq!(
        p,
        PathBuf::from("/home/u")
            .join(".local")
            .join("share")
            .join("light")
            .join("store")
    );
    assert_eq!(s, StoreRootSource::Home);
    let none = |_: &str| None;
    assert_eq!(
        resolve_store_root(&none, "linux").unwrap_err().code(),
        "store_root_unavailable"
    );
    assert_eq!(
        resolve_store_root(&none, "windows").unwrap_err().code(),
        "store_root_unavailable"
    );
}

#[test]
fn validate_name_rejects_traversal() {
    assert!(validate_name("../x").is_err());
    assert!(validate_name("a/b").is_err());
    assert!(validate_name("").is_err());
    assert!(validate_name("demo").is_ok());
}

#[cfg(feature = "signature")]
#[test]
fn install_layout_and_idempotent_and_conflict() {
    let root = tempfile::tempdir().unwrap();
    let pack = build_fixture(root.path());
    let store = Store::open(root.path().join("store"));
    let report = store.install_pack(&pack.path, &pubkey()).unwrap();
    assert!(report.installed && !report.skipped);
    let entry = &report.entry;
    assert!(store.object_path(&entry.pack_sha256).exists());
    assert!(store.sig_path(&entry.pack_sha256).exists());
    assert!(
        store
            .crate_path("demo", "0.1.0")
            .join("src/lib.rs")
            .exists()
    );
    assert!(store.index_path("demo", "0.1.0").exists());
    let listed = store.list().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].manifest, pack.manifest);
    assert_eq!(listed[0].pack_sha256, entry.pack_sha256);
    // idempotent skip
    let again = store.install_pack(&pack.path, &pubkey()).unwrap();
    assert!(again.skipped && !again.installed);
    // conflict: different date => different pack bytes, same component/version
    let src = make_crate(root.path(), "demo2", "0.1.0");
    let other = build_pack(
        &src,
        "demo",
        semver::Version::parse("0.1.0").unwrap(),
        compat(),
        vec![],
        vec![],
        "2026-01-02",
        &root.path().join("other.lightpack"),
        &seed(),
    )
    .unwrap();
    assert_eq!(
        store
            .install_pack(&other.path, &pubkey())
            .unwrap_err()
            .code(),
        "store_conflict"
    );
    let verify = store.verify(Some(&pubkey())).unwrap();
    assert!(verify.ok, "{:?}", verify.issues);
    let verify_no_key = store.verify(None).unwrap();
    assert!(verify_no_key.ok);
}

#[cfg(feature = "signature")]
#[test]
fn verify_detects_tampering() {
    let root = tempfile::tempdir().unwrap();
    let pack = build_fixture(root.path());
    let store = Store::open(root.path().join("store"));
    store.install_pack(&pack.path, &pubkey()).unwrap();
    let entry = store.list().unwrap().remove(0);
    // modify crate file
    let crate_file = store.crate_path("demo", "0.1.0").join("src/lib.rs");
    std::fs::write(&crate_file, "tampered").unwrap();
    let v = store.verify(None).unwrap();
    assert!(!v.ok && v.issues.iter().any(|i| i.code == "store_checksum_mismatch"));
    // restore
    std::fs::write(&crate_file, "pub fn f() {}\n").unwrap();
    // add extra file
    std::fs::write(store.crate_path("demo", "0.1.0").join("extra.txt"), "x").unwrap();
    assert!(!store.verify(None).unwrap().ok);
    std::fs::remove_file(store.crate_path("demo", "0.1.0").join("extra.txt")).unwrap();
    // delete crate file
    std::fs::remove_file(&crate_file).unwrap();
    assert!(!store.verify(None).unwrap().ok);
    std::fs::write(&crate_file, "pub fn f() {}\n").unwrap();
    // modify object bytes
    let obj = store.object_path(&entry.pack_sha256);
    let mut bytes = std::fs::read(&obj).unwrap();
    bytes[0] ^= 0xff;
    std::fs::write(&obj, &bytes).unwrap();
    let v = store.verify(None).unwrap();
    assert!(!v.ok && v.issues.iter().any(|i| i.code == "store_checksum_mismatch"));
    // missing sig
    std::fs::remove_file(&obj).unwrap();
    std::fs::write(&obj, std::fs::read(&pack.path).unwrap()).unwrap();
    std::fs::remove_file(store.sig_path(&entry.pack_sha256)).unwrap();
    let v = store.verify(Some(&pubkey())).unwrap();
    assert!(!v.ok && v.issues.iter().any(|i| i.code == "store_missing"));
    // wrong pubkey
    let sig_text = std::fs::read_to_string(&pack.signature_path).unwrap();
    std::fs::write(store.sig_path(&entry.pack_sha256), &sig_text).unwrap();
    let v = store.verify(Some(&[9u8; 32])).unwrap();
    assert!(
        !v.ok && v.issues.iter().any(|i| i.code == "store_signature_invalid"),
        "{:?}",
        v.issues
    );
    assert!(store.verify(Some(&pubkey())).unwrap().ok);
    // edit index crate hash
    let idx = store.index_path("demo", "0.1.0");
    let mut text = std::fs::read_to_string(&idx).unwrap();
    text = text.replace(&entry.manifest.crates[0].sha256, &"00".repeat(32));
    std::fs::write(&idx, &text).unwrap();
    assert!(!store.verify(None).unwrap().ok);
    // invalid JSON index
    std::fs::write(&idx, "{bad").unwrap();
    assert_eq!(store.list().unwrap_err().code(), "store_corrupt");
}

#[cfg(feature = "signature")]
#[test]
fn clean_removes_orphans_and_dry_run() {
    let root = tempfile::tempdir().unwrap();
    let pack = build_fixture(root.path());
    let store = Store::open(root.path().join("store"));
    store.install_pack(&pack.path, &pubkey()).unwrap();
    std::fs::create_dir_all(store.tmp_dir()).unwrap();
    std::fs::write(store.tmp_dir().join("leftover"), "x").unwrap();
    std::fs::write(store.objects_dir().join("deadbeef.lightpack"), "orphan").unwrap();
    std::fs::create_dir_all(store.crates_dir().join("orphan-1.0")).unwrap();
    let dry = store.clean(true).unwrap();
    assert!(dry.removed.len() >= 3);
    assert!(store.tmp_dir().join("leftover").exists());
    let cleaned = store.clean(false).unwrap();
    assert!(cleaned.removed.len() >= 3);
    assert!(!store.tmp_dir().join("leftover").exists());
    assert_eq!(store.list().unwrap().len(), 1);
    assert!(store.verify(None).unwrap().ok);
    let second = store.clean(false).unwrap();
    assert!(second.removed.is_empty());
    // missing root
    let missing = Store::open(root.path().join("nope"));
    assert!(missing.clean(false).unwrap().removed.is_empty());
    assert!(missing.list().unwrap().is_empty());
}

#[cfg(feature = "signature")]
#[test]
fn install_missing_sig_leaves_store_empty() {
    let root = tempfile::tempdir().unwrap();
    let pack = build_fixture(root.path());
    std::fs::remove_file(&pack.signature_path).unwrap();
    let store = Store::open(root.path().join("store"));
    assert!(store.install_pack(&pack.path, &pubkey()).is_err());
    assert!(store.list().unwrap().is_empty());
    assert!(!store.root.exists());
    let _ = parse_signature("bad");
}

#[test]
fn configure_store_source_preserves_aliases() {
    let root = tempfile::tempdir().unwrap();
    let project = root.path().join("project");
    std::fs::create_dir_all(project.join(".cargo")).unwrap();
    std::fs::write(
        project.join(".cargo").join("config.toml"),
        "[alias]\nbuild = \"build --release\"\n",
    )
    .unwrap();
    let store = root.path().join("store");
    configure_project_store_source(&project, &store).unwrap();
    let text = std::fs::read_to_string(project.join(".cargo").join("config.toml")).unwrap();
    assert!(text.contains("[alias]"));
    assert!(text.contains("replace-with = \"light-store\""));
    assert!(text.contains("light-store"));
    assert!(text.contains("directory"));
}

#[cfg(feature = "signature")]
#[test]
fn checksum_written_and_tamper_detected() {
    let root = tempfile::tempdir().unwrap();
    let pack = build_fixture(root.path());
    let store = Store::open(root.path().join("store"));
    store.install_pack(&pack.path, &pubkey()).unwrap();
    let crate_dir = store.crate_path("demo", "0.1.0");
    assert!(crate_dir.join(".cargo-checksum.json").is_file());
    assert!(store.verify(None).unwrap().ok);
    std::fs::write(crate_dir.join("src").join("lib.rs"), "tampered").unwrap();
    assert!(!store.verify(None).unwrap().ok);
}
