#[cfg(feature = "signature")]
use super::*;
#[cfg(feature = "signature")]
use crate::error::Error;
#[cfg(feature = "signature")]
use base64::Engine;
#[cfg(feature = "signature")]
use signature::{generate_keypair, pubkey_from_seed, sign_bytes};

#[cfg(feature = "signature")]
fn seed() -> Vec<u8> {
    (0u8..32).collect()
}

#[cfg(feature = "signature")]
fn make_crate_dir(root: &Path, name: &str, version: &str) -> PathBuf {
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
fn compat() -> semver::VersionReq {
    let v = semver::Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
    semver::VersionReq::parse(&format!("^{}.{}", v.major, v.minor)).unwrap()
}

#[cfg(feature = "signature")]
fn build_fixture(root: &Path) -> PackBuildResult {
    let src = make_crate_dir(root, "demo", "0.1.0");
    build_pack(
        &src,
        "demo",
        semver::Version::parse("0.1.0").unwrap(),
        compat(),
        vec!["b".into(), "a".into(), "a".into()],
        vec!["z".into(), "y".into()],
        "2026-01-01",
        &root.join("demo.lightpack"),
        &seed(),
    )
    .unwrap()
}

#[cfg(feature = "signature")]
fn read_sig(path: &Path) -> Vec<u8> {
    parse_signature(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[cfg(feature = "signature")]
fn pubkey() -> [u8; 32] {
    pubkey_from_seed(&seed()).unwrap()
}

#[test]
#[cfg(feature = "signature")]
fn workspace_version_crate_discovered() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(
        root.path().join("Cargo.toml"),
        "[workspace.package]\nversion = \"0.24.0\"\n",
    )
    .unwrap();
    let src = root.path().join("demo");
    std::fs::create_dir_all(src.join("src")).unwrap();
    std::fs::write(
        src.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion.workspace = true\n",
    )
    .unwrap();
    std::fs::write(src.join("src/lib.rs"), "pub fn f() {}\n").unwrap();
    let r = build_pack(
        &src,
        "demo",
        semver::Version::parse("0.24.0").unwrap(),
        compat(),
        vec![],
        vec![],
        "2026-01-01",
        &root.path().join("demo.lightpack"),
        &seed(),
    )
    .unwrap();
    assert_eq!(r.manifest.crates[0].name, "demo");
    assert_eq!(r.manifest.crates[0].version.to_string(), "0.24.0");
}

#[test]
#[cfg(feature = "signature")]
fn generate_keypair_derives_verifiable_pubkey() {
    let (seed, pubkey) = generate_keypair().unwrap();
    assert_eq!(seed.len(), 32);
    assert_eq!(pubkey, pubkey_from_seed(&seed).unwrap());
    let sig = sign_bytes(&seed, b"hello").unwrap();
    assert!(
        Ed25519Verifier::from_pubkey_bytes(&pubkey)
            .unwrap()
            .verify(b"hello", &sig)
            .is_ok()
    );
}

#[test]
#[cfg(feature = "signature")]
fn manifest_roundtrip_and_sorted() {
    let root = tempfile::tempdir().unwrap();
    let r = build_fixture(root.path());
    assert_eq!(r.manifest.features, vec!["a", "b"]);
    assert_eq!(r.manifest.tags, vec!["y", "z"]);
    assert_eq!(r.manifest.pack_format, 1);
    let json = r.manifest.to_canonical_json().unwrap();
    let parsed: PackManifest = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, r.manifest);
    assert!(json.ends_with('\n'));
}

#[test]
#[cfg(feature = "signature")]
fn deterministic_build_twice() {
    let root = tempfile::tempdir().unwrap();
    let src = make_crate_dir(root.path(), "demo", "0.1.0");
    let args = |out: &Path| {
        build_pack(
            &src,
            "demo",
            semver::Version::parse("0.1.0").unwrap(),
            compat(),
            vec!["a".into()],
            vec![],
            "2026-01-01",
            out,
            &seed(),
        )
        .unwrap()
    };
    let a = args(&root.path().join("a.lightpack"));
    let b = args(&root.path().join("b.lightpack"));
    assert_eq!(
        std::fs::read(&a.path).unwrap(),
        std::fs::read(&b.path).unwrap()
    );
    assert_eq!(
        std::fs::read(&a.signature_path).unwrap(),
        std::fs::read(&b.signature_path).unwrap()
    );
    let result = inspect_pack(&a.path, &pubkey(), &read_sig(&a.signature_path)).unwrap();
    assert!(result.signature_verified && result.checksums_verified && result.compatible);
}

#[test]
#[cfg(feature = "signature")]
fn different_date_changes_archive() {
    let root = tempfile::tempdir().unwrap();
    let src = make_crate_dir(root.path(), "demo", "0.1.0");
    let mk = |date: &str, out: &Path| {
        build_pack(
            &src,
            "demo",
            semver::Version::parse("0.1.0").unwrap(),
            compat(),
            vec![],
            vec![],
            date,
            out,
            &seed(),
        )
        .unwrap()
    };
    let a = mk("2026-01-01", &root.path().join("a.lightpack"));
    let b = mk("2026-01-02", &root.path().join("b.lightpack"));
    assert_ne!(
        std::fs::read(&a.path).unwrap(),
        std::fs::read(&b.path).unwrap()
    );
}

#[test]
#[cfg(feature = "signature")]
fn tamper_archive_byte_fails() {
    let root = tempfile::tempdir().unwrap();
    let r = build_fixture(root.path());
    let mut bytes = std::fs::read(&r.path).unwrap();
    let mid = bytes.len() / 2;
    bytes[mid] ^= 0xff;
    let tampered = root.path().join("tamper.lightpack");
    std::fs::write(&tampered, &bytes).unwrap();
    let err = inspect_pack(&tampered, &pubkey(), &read_sig(&r.signature_path)).unwrap_err();
    assert!(
        matches!(err, Error::PackSignatureInvalid(_) | Error::PackCorrupt(_)),
        "expected signature/corrupt, got {err:?}"
    );
}

#[test]
#[cfg(feature = "signature")]
fn missing_and_wrong_signature() {
    let root = tempfile::tempdir().unwrap();
    let r = build_fixture(root.path());
    assert!(matches!(
        inspect_pack(&r.path, &pubkey(), &[0u8; 64]).unwrap_err(),
        Error::PackSignatureInvalid(_)
    ));
    assert!(matches!(
        inspect_pack(&r.path, &pubkey(), &[0u8; 10]).unwrap_err(),
        Error::PackSignatureInvalid(_)
    ));
    let wrong = [9u8; 32];
    assert!(matches!(
        inspect_pack(&r.path, &wrong, &read_sig(&r.signature_path)).unwrap_err(),
        Error::PackSignatureInvalid(_)
    ));
    assert!(matches!(
        inspect_pack(&r.path, &[0u8; 10], &read_sig(&r.signature_path)).unwrap_err(),
        Error::PackKeyInvalid(_)
    ));
}

#[test]
#[cfg(feature = "signature")]
fn key_and_sig_parsing() {
    assert_eq!(parse_hex_key("00").unwrap_err().code(), "pack_key_invalid");
    assert_eq!(parse_hex_key(&hex::encode(seed())).unwrap(), {
        let mut a = [0u8; 32];
        a.copy_from_slice(&seed());
        a
    });
    let bad = parse_signature("!!!not-base64!!!").unwrap_err();
    assert_eq!(bad.code(), "pack_signature_invalid");
    let commented = parse_signature("# comment\n").unwrap_err();
    assert_eq!(commented.code(), "pack_signature_invalid");
}

#[test]
#[cfg(feature = "signature")]
fn empty_and_bad_inputs() {
    let root = tempfile::tempdir().unwrap();
    let empty = root.path().join("empty");
    std::fs::create_dir(&empty).unwrap();
    assert!(matches!(
        build_pack(
            &empty,
            "x",
            semver::Version::parse("0.1.0").unwrap(),
            compat(),
            vec![],
            vec![],
            "2026-01-01",
            &root.path().join("x.lightpack"),
            &seed(),
        )
        .unwrap_err(),
        Error::Pack(_)
    ));
    assert!(matches!(
        build_pack(
            &root.path().join("nope"),
            "x",
            semver::Version::parse("0.1.0").unwrap(),
            compat(),
            vec![],
            vec![],
            "2026-01-01",
            &root.path().join("x.lightpack"),
            &seed(),
        )
        .unwrap_err(),
        Error::Pack(_)
    ));
    assert!(matches!(
        inspect_pack(
            &root.path().join("missing.lightpack"),
            &pubkey(),
            &[0u8; 64]
        )
        .unwrap_err(),
        Error::PackCorrupt(_)
    ));
    // truncated archive
    let r = build_fixture(root.path());
    let truncated = root.path().join("trunc.lightpack");
    std::fs::write(&truncated, &std::fs::read(&r.path).unwrap()[..10]).unwrap();
    assert!(matches!(
        inspect_pack(&truncated, &pubkey(), &read_sig(&r.signature_path)).unwrap_err(),
        Error::PackCorrupt(_)
    ));
    assert!(matches!(
        build_pack(
            &make_crate_dir(root.path(), "d2", "0.1.0"),
            "d2",
            semver::Version::parse("0.1.0").unwrap(),
            compat(),
            vec![],
            vec![],
            "2026-13-01",
            &root.path().join("d2.lightpack"),
            &seed(),
        )
        .unwrap_err(),
        Error::Pack(_)
    ));
}

#[test]
#[cfg(feature = "signature")]
fn verifier_strategy_fake() {
    struct Fake;
    impl SignatureVerifier for Fake {
        fn verify(&self, _m: &[u8], _s: &[u8]) -> crate::error::Result<()> {
            Err(Error::PackSignatureInvalid("fake".into()))
        }
    }
    assert!(matches!(
        Fake.verify(b"x", &[0u8; 64]).unwrap_err(),
        Error::PackSignatureInvalid(_)
    ));
    let v = Ed25519Verifier::from_pubkey_bytes(&pubkey()).unwrap();
    assert!(matches!(
        v.verify(b"x", &[0u8; 64]).unwrap_err(),
        Error::PackSignatureInvalid(_)
    ));
}

#[cfg(feature = "signature")]
fn read_pack_entries(path: &Path) -> (PackManifest, Vec<(String, Vec<u8>)>) {
    let mut dec = flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap());
    let mut tar_bytes = Vec::new();
    std::io::Read::read_to_end(&mut dec, &mut tar_bytes).unwrap();
    let mut manifest = None;
    let mut vendor = Vec::new();
    for entry in tar::Archive::new(&tar_bytes[..]).entries().unwrap() {
        let mut e = entry.unwrap();
        if e.header().entry_type() == tar::EntryType::Directory {
            continue;
        }
        let p = e.path().unwrap().to_string_lossy().into_owned();
        let mut data = Vec::new();
        std::io::Read::read_to_end(&mut e, &mut data).unwrap();
        if p == "manifest.json" {
            manifest = Some(serde_json::from_slice::<PackManifest>(&data).unwrap());
        } else if p.starts_with("vendor/") {
            vendor.push((p, data));
        }
    }
    (manifest.unwrap(), vendor)
}

#[test]
#[cfg(feature = "signature")]
fn tamper_manifest_hash_and_format_resign() {
    let root = tempfile::tempdir().unwrap();
    let r = build_fixture(root.path());
    let (mut m, vendor) = read_pack_entries(&r.path);
    // Tamper crate hash, re-sign: checksum mismatch.
    m.crates[0].sha256 = "00".repeat(32);
    let out = root.path().join("hash.lightpack");
    write_deterministic_pack(&out, &m, &vendor, &seed()).unwrap();
    let sig_path = out.with_extension("lightpack.sig");
    assert!(matches!(
        inspect_pack(&out, &pubkey(), &read_sig(&sig_path)).unwrap_err(),
        Error::PackChecksumMismatch(_)
    ));
    // Unsupported format, re-sign.
    let (mut m2, vendor2) = read_pack_entries(&r.path);
    m2.pack_format = 99;
    let out2 = root.path().join("fmt.lightpack");
    write_deterministic_pack(&out2, &m2, &vendor2, &seed()).unwrap();
    assert!(matches!(
        inspect_pack(
            &out2,
            &pubkey(),
            &read_sig(&out2.with_extension("lightpack.sig"))
        )
        .unwrap_err(),
        Error::PackUnsupportedFormat(_)
    ));
    // Tamper vendor bytes, re-sign (manifest hash unchanged): checksum mismatch.
    let (m3, mut vendor3) = read_pack_entries(&r.path);
    vendor3[0].1.push(b'x');
    let out3 = root.path().join("vendor.lightpack");
    // size also changes; still checksum error (size check first).
    write_deterministic_pack(&out3, &m3, &vendor3, &seed()).unwrap();
    assert!(matches!(
        inspect_pack(
            &out3,
            &pubkey(),
            &read_sig(&out3.with_extension("lightpack.sig"))
        )
        .unwrap_err(),
        Error::PackChecksumMismatch(_)
    ));
}

#[test]
#[cfg(feature = "signature")]
fn traversal_entry_rejected() {
    let root = tempfile::tempdir().unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut header = [0u8; 512];
        header[0..8].copy_from_slice(b"../evil\0");
        header[100..108].copy_from_slice(b"0000644\0");
        header[108..116].copy_from_slice(b"0000000\0");
        header[116..124].copy_from_slice(b"0000000\0");
        header[124..136].copy_from_slice(b"00000000003\0");
        header[136..148].copy_from_slice(b"00000000000\0");
        header[148..156].copy_from_slice(b"        ");
        header[156] = b'0';
        header[257..263].copy_from_slice(b"ustar\0");
        header[263..265].copy_from_slice(b"00");
        let sum: u32 = header.iter().map(|b| *b as u32).sum();
        header[148..154].copy_from_slice(format!("{sum:06o}").as_bytes());
        header[154] = 0;
        header[155] = b' ';
        tar_bytes.extend_from_slice(&header);
        tar_bytes.extend_from_slice(b"bad");
        tar_bytes.extend_from_slice(&[0u8; 512]);
        tar_bytes.extend_from_slice(&[0u8; 512]);
    }
    let mut gz = Vec::new();
    {
        let mut enc = flate2::GzBuilder::new()
            .mtime(0)
            .write(&mut gz, flate2::Compression::default());
        std::io::Write::write_all(&mut enc, &tar_bytes).unwrap();
        enc.finish().unwrap();
    }
    let out = root.path().join("evil.lightpack");
    std::fs::write(&out, &gz).unwrap();
    let sig = sign_bytes(&seed(), &gz).unwrap();
    std::fs::write(
        root.path().join("evil.lightpack.sig"),
        format!(
            "{}\n",
            base64::engine::general_purpose::STANDARD.encode(&sig)
        ),
    )
    .unwrap();
    assert!(matches!(
        inspect_pack(&out, &pubkey(), &sig).unwrap_err(),
        Error::PackCorrupt(_)
    ));
}

#[cfg(feature = "signature")]
#[test]
#[cfg(feature = "signature")]
fn resign_tamper_cases() {
    // Rebuild helper that rebuilds archive from a modified manifest is not
    // exposed; instead tamper via direct build with different compat/format
    // is tested through CLI-level helpers in integration tests. Here we
    // verify incompatible compat via building with ^9.0.
    let root = tempfile::tempdir().unwrap();
    let src = make_crate_dir(root.path(), "demo", "0.1.0");
    let bad = build_pack(
        &src,
        "demo",
        semver::Version::parse("0.1.0").unwrap(),
        semver::VersionReq::parse("^9.0").unwrap(),
        vec![],
        vec![],
        "2026-01-01",
        &root.path().join("bad.lightpack"),
        &seed(),
    )
    .unwrap();
    assert!(matches!(
        inspect_pack(&bad.path, &pubkey(), &read_sig(&bad.signature_path)).unwrap_err(),
        Error::PackIncompatible(_)
    ));
}
