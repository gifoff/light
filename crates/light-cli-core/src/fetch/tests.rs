#[cfg(test)]
#[allow(clippy::module_inception)]
mod tests {
    use crate::error::Error;
    #[cfg(feature = "network")]
    use crate::fetch::http::parse_search_response;
    use crate::fetch::{Catalog, DependencyEntry, RemoteRegistry, SourceKind};
    use crate::registry::ComponentRegistry;
    use std::fs;
    use std::path::{Path, PathBuf};

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("light-fw-cli-fetch-{name}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn write_component(dir: &Path, name: &str) {
        fs::create_dir_all(dir.join("src")).expect("src");
        fs::write(dir.join("src/lib.rs"), "").expect("lib");
        fs::write(
            dir.join("Cargo.toml"),
            format!(
                "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
                 [package.metadata.light]\nkind = \"element\"\ndisplay-name = \"Test\"\ncore = \"^0.1\"\n\n\
                 [package.metadata.light.provides]\nelements = [\"checkbox\"]\n"
            ),
        )
        .expect("write component");
    }

    #[test]
    fn resolves_workspace_component() {
        let root = temp_dir("workspace");
        fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers = [\"app\", \"comp\"]\n\n\
             [workspace.dependencies]\nlight-fw-element-form = { path = \"comp\", version = \"0.1.0\" }\n",
        )
        .expect("root manifest");
        let app = root.join("app");
        fs::create_dir_all(&app).expect("app");
        fs::write(
            app.join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        )
        .expect("app manifest");
        write_component(&root.join("comp"), "light-fw-element-form");

        let catalog = Catalog::discover(&app, false);
        let resolved = catalog.resolve("light-fw-element-form").expect("resolve");
        assert_eq!(resolved.source, SourceKind::Workspace);
        assert_eq!(resolved.version, semver::Version::new(0, 1, 0));
        assert_eq!(resolved.provides.elements, vec!["checkbox"]);
        assert_eq!(
            catalog.dependency_entry(&resolved).expect("entry"),
            DependencyEntry::Workspace
        );
    }

    struct NoRemote;

    impl RemoteRegistry for NoRemote {}

    #[test]
    fn resolves_registry_fallback_without_network() {
        let dir = temp_dir("registry-fallback");
        fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[workspace]\n",
        )
        .expect("manifest");
        let catalog = Catalog::with_remote(&dir, false, Box::new(NoRemote));
        let resolved = catalog
            .resolve("light-fw-element-form")
            .expect("registry fallback");
        assert_eq!(resolved.source, SourceKind::CratesIo);
        // Ожидаемая версия — из bundled-реестра (CLI резолвит её офлайн).
        let expected = ComponentRegistry::builtin()
            .by_name("light-fw-element-form")
            .expect("bundled component")
            .latest_version
            .clone();
        assert_eq!(resolved.version, expected);
    }

    #[test]
    fn offline_without_local_is_error() {
        let dir = temp_dir("offline");
        fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[workspace]\n",
        )
        .expect("manifest");
        let catalog = Catalog::discover(&dir, true);
        let err = catalog
            .resolve("light-fw-element-form")
            .expect_err("offline error");
        assert!(matches!(err, Error::Offline(_)));
    }

    #[test]
    fn unknown_component_is_not_found() {
        let dir = temp_dir("unknown");
        fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[workspace]\n",
        )
        .expect("manifest");
        let catalog = Catalog::discover(&dir, false);
        let err = catalog
            .resolve("light-fw-datepicker")
            .expect_err("not found");
        assert!(matches!(err, Error::ComponentNotFound(_)));
    }

    #[test]
    fn non_component_crate_name_is_rejected() {
        let dir = temp_dir("not-component");
        fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[workspace]\n",
        )
        .expect("manifest");
        let catalog = Catalog::discover(&dir, false);
        let err = catalog.resolve("serde").expect_err("not a component");
        assert!(matches!(err, Error::NotComponent(_)));
    }

    struct MockRemote {
        name: &'static str,
        version: semver::Version,
    }

    impl RemoteRegistry for MockRemote {
        fn latest_version(
            &self,
            name: &str,
        ) -> std::result::Result<Option<semver::Version>, crate::error::Error> {
            if name == self.name {
                Ok(Some(self.version.clone()))
            } else {
                Ok(None)
            }
        }
    }

    /// S3/T17: мока, которая отличает stable и pre-выбор через
    /// `latest_version_with` (новый метод `--pre`).
    #[derive(Clone)]
    struct MockRemoteWithPre {
        name: &'static str,
        stable: semver::Version,
        pre: semver::Version,
    }

    impl RemoteRegistry for MockRemoteWithPre {
        fn latest_version(
            &self,
            name: &str,
        ) -> std::result::Result<Option<semver::Version>, crate::error::Error> {
            self.latest_version_with(name, false)
        }

        fn latest_version_with(
            &self,
            name: &str,
            include_pre: bool,
        ) -> std::result::Result<Option<semver::Version>, crate::error::Error> {
            if name == self.name {
                Ok(Some(if include_pre {
                    self.pre.clone()
                } else {
                    self.stable.clone()
                }))
            } else {
                Ok(None)
            }
        }
    }

    #[test]
    fn catalog_with_remote_pre_selects_version_by_flag() {
        let dir = temp_dir("remote-pre");
        fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[workspace]\n",
        )
        .expect("manifest");
        let remote = MockRemoteWithPre {
            name: "light-fw-datepicker",
            stable: semver::Version::new(1, 2, 3),
            pre: semver::Version::parse("1.3.0-alpha.1").expect("parse pre"),
        };
        // `with_remote` — stable по умолчанию.
        let catalog = Catalog::with_remote(&dir, false, Box::new(remote.clone()));
        let resolved = catalog
            .resolve("light-fw-datepicker")
            .expect("resolve stable");
        assert_eq!(resolved.version, semver::Version::new(1, 2, 3));
        // `with_remote_pre` — pre при `include_pre = true`.
        let catalog = Catalog::with_remote_pre(&dir, false, Box::new(remote), true);
        let resolved = catalog.resolve("light-fw-datepicker").expect("resolve pre");
        assert_eq!(
            resolved.version,
            semver::Version::parse("1.3.0-alpha.1").expect("parse pre")
        );
        // `resolve_remote_latest` также уважает флаг каталога.
        let catalog = Catalog::with_remote(
            &dir,
            false,
            Box::new(MockRemoteWithPre {
                name: "light-fw-datepicker",
                stable: semver::Version::new(1, 2, 3),
                pre: semver::Version::parse("1.3.0-alpha.1").expect("parse pre"),
            }),
        );
        let resolved = catalog
            .resolve_remote_latest("light-fw-datepicker")
            .expect("latest")
            .expect("some");
        assert_eq!(resolved.version, semver::Version::new(1, 2, 3));
    }

    #[cfg(feature = "network")]
    #[test]
    fn parses_crates_io_search_response() {
        let json = r#"{
            "crates": [
                {
                    "name": "light-fw-datepicker",
                    "max_stable_version": "0.3.0",
                    "max_version": "0.4.0-beta.1",
                    "description": "Date picker for Light"
                },
                {
                    "name": "light-fw-no-version",
                    "max_version": "1.0.0",
                    "description": null
                }
            ]
        }"#;
        let results = parse_search_response(
            json,
            &crate::registry_config::RegistryConfig::default_registry(),
        )
        .expect("parse");
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].name, "light-fw-datepicker");
        assert_eq!(results[0].version, "0.3.0");
        assert_eq!(
            results[0].url,
            "https://crates.io/crates/light-fw-datepicker"
        );
        assert_eq!(
            results[0].description.as_deref(),
            Some("Date picker for Light")
        );
        assert_eq!(results[1].version, "1.0.0");
        assert!(results[1].description.is_none());
    }

    #[test]
    fn resolves_external_component_from_remote() {
        let dir = temp_dir("external");
        fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[workspace]\n",
        )
        .expect("manifest");
        let catalog = Catalog::with_remote(
            &dir,
            false,
            Box::new(MockRemote {
                name: "light-fw-datepicker",
                version: semver::Version::new(1, 2, 3),
            }),
        );
        let resolved = catalog
            .resolve("light-fw-datepicker")
            .expect("external component");
        assert_eq!(resolved.source, SourceKind::CratesIo);
        assert_eq!(resolved.version, semver::Version::new(1, 2, 3));
        assert_eq!(
            catalog.dependency_entry(&resolved).expect("entry"),
            DependencyEntry::Version("1.2.3".to_string())
        );
    }

    /// Регресс-тест (T17/S3): старый парсер брал `max_version` как fallback для
    /// `max_stable_version`, поэтому запись, у которой задан только
    /// pre-release, уходила в результат с pre-версией. Стабильный режим
    /// должен такой запись пропускать (pre не показывать молча).
    #[cfg(feature = "network")]
    #[test]
    fn parse_search_response_skips_pre_without_flag() {
        let body = r#"{
            "crates": [
                {
                    "name": "light-fw-foo",
                    "max_version": "0.25.0-alpha.1",
                    "description": "Foo",
                    "downloads": 10
                },
                {
                    "name": "light-fw-bar",
                    "max_stable_version": "0.24.0",
                    "max_version": "0.25.0-alpha.1",
                    "description": "Bar",
                    "downloads": 5
                }
            ]
        }"#;
        let config = crate::registry_config::RegistryConfig::default_registry();
        let results = parse_search_response(body, &config).expect("parse");
        assert_eq!(
            results.len(),
            1,
            "запись с только pre-release должна быть пропущена, получено {:?}",
            results
        );
        assert_eq!(results[0].name, "light-fw-bar");
        assert_eq!(results[0].version, "0.24.0");
    }

    #[cfg(all(feature = "archive", feature = "signature"))]
    fn seed_bytes() -> Vec<u8> {
        (0u8..32).collect()
    }
    #[cfg(all(feature = "archive", feature = "signature"))]
    fn pubkey_bytes() -> Vec<u8> {
        crate::pack::signature::pubkey_from_seed(&seed_bytes())
            .unwrap()
            .to_vec()
    }
    #[cfg(all(feature = "archive", feature = "signature"))]
    fn build_demo_pack(root: &Path) -> PathBuf {
        let dir = root.join("demo-src");
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        fs::write(dir.join("src/lib.rs"), "pub fn f() {}\n").unwrap();
        let v = semver::Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
        let compat = semver::VersionReq::parse(&format!("^{}.{}", v.major, v.minor)).unwrap();
        let built = crate::pack::build_pack(
            &dir,
            "demo",
            semver::Version::parse("0.1.0").unwrap(),
            compat,
            vec!["a".into()],
            vec![],
            "2026-01-01",
            &root.join("demo.lightpack"),
            &seed_bytes(),
        )
        .unwrap();
        built.path
    }

    #[cfg(all(feature = "archive", feature = "signature"))]
    #[test]
    fn store_source_resolves_installed() {
        let root = temp_dir("store-source");
        let pack = build_demo_pack(&root);
        let store_root = root.join("store");
        crate::store::Store::open(&store_root)
            .install_pack(&pack, &pubkey_bytes())
            .unwrap();
        let catalog = Catalog::with_local_sources(
            &root,
            true,
            Box::new(NoRemote),
            false,
            None,
            None,
            Some(store_root.clone()),
        );
        let resolved = catalog.resolve("demo").unwrap();
        assert_eq!(resolved.source, SourceKind::Store);
        assert!(resolved.path.as_ref().map(|p| p.is_dir()).unwrap_or(false));
        assert_eq!(
            catalog.dependency_entry(&resolved).unwrap(),
            DependencyEntry::Path(PathBuf::from("store").join("crates").join("demo-0.1.0"))
        );
    }

    #[cfg(all(feature = "archive", feature = "signature"))]
    #[test]
    fn pack_source_materializes_into_store() {
        let root = temp_dir("pack-materialize");
        let pack = build_demo_pack(&root);
        let packs = root.join("packs");
        fs::create_dir_all(&packs).unwrap();
        fs::copy(&pack, packs.join("demo.lightpack")).unwrap();
        fs::copy(
            format!("{}.sig", pack.display()),
            format!("{}.sig", packs.join("demo.lightpack").display()),
        )
        .unwrap();
        let store_root = root.join("store");
        let catalog = Catalog::with_local_sources(
            &root,
            true,
            Box::new(NoRemote),
            false,
            Some(packs),
            Some(pubkey_bytes()),
            Some(store_root.clone()),
        );
        let resolved = catalog.resolve("demo").unwrap();
        assert_eq!(resolved.source, SourceKind::Store);
        assert_eq!(
            crate::store::Store::open(&store_root).list().unwrap().len(),
            1
        );
    }

    #[cfg(all(feature = "archive", feature = "signature"))]
    #[test]
    fn pack_invalid_is_skipped() {
        let root = temp_dir("pack-invalid");
        let pack = build_demo_pack(&root);
        let packs = root.join("packs");
        fs::create_dir_all(&packs).unwrap();
        let bad = packs.join("demo.lightpack");
        fs::copy(&pack, &bad).unwrap();
        let mut bytes = fs::read(&bad).unwrap();
        bytes[10] ^= 0xff;
        fs::write(&bad, bytes).unwrap();
        fs::copy(
            format!("{}.sig", pack.display()),
            format!("{}.sig", bad.display()),
        )
        .unwrap();
        let catalog = Catalog::with_local_sources(
            &root,
            true,
            Box::new(NoRemote),
            false,
            Some(packs),
            Some(pubkey_bytes()),
            Some(root.join("store")),
        );
        let err = catalog
            .resolve("light-fw-unknown")
            .expect_err("invalid pack must not resolve");
        assert_eq!(err.code(), "offline", "got: {err:?}");
    }

    #[cfg(all(feature = "archive", feature = "signature"))]
    #[test]
    fn local_search_finds_store_entries() {
        let root = temp_dir("local-search");
        let pack = build_demo_pack(&root);
        let store_root = root.join("store");
        crate::store::Store::open(&store_root)
            .install_pack(&pack, &pubkey_bytes())
            .unwrap();
        let catalog = Catalog::with_local_sources(
            &root,
            true,
            Box::new(NoRemote),
            false,
            None,
            None,
            Some(store_root),
        );
        let found = catalog.local_search("demo", 10).unwrap();
        assert!(found.iter().any(|c| c.name == "demo"));
    }
}
