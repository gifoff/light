#[allow(clippy::module_inception)]
#[cfg(test)]
mod tests {
    use crate::lockfile::*;
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::PathBuf;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("light-fw-cli-lock-{name}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    /// Создаёт минимальный lock-файл без компонентов.
    fn empty_lock() -> Lockfile {
        Lockfile {
            version: 1,
            core: "0.1.0".to_string(),
            components: Vec::new(),
            plugins: BTreeMap::new(),
        }
    }

    #[test]
    fn toml_round_trip() {
        let lock = Lockfile {
            version: 1,
            core: "0.1.0".to_string(),
            plugins: BTreeMap::new(),
            components: vec![LockComponent {
                name: "light-fw-element-form".to_string(),
                version: "0.1.0".to_string(),
                source: "workspace".to_string(),
                path: Some("crates/light-element-form".to_string()),
                dependencies: vec![LockDependency {
                    name: "light-fw-core".to_string(),
                    version: "0.1.0".to_string(),
                    sha256: None,
                }],
                format: None,
                sha256: None,
                pack_sha256: None,
                signature: None,
            }],
        };
        let text = lock.to_toml().expect("to_toml");
        assert!(text.contains("not edit") || text.contains("не редактировать"));
        let parsed = Lockfile::from_toml(&text).expect("from_toml");
        assert_eq!(parsed, lock);
    }

    #[test]
    fn resolves_core_from_workspace_meta_crate() {
        let root = temp_dir("core-workspace");
        fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers = [\"app\", \"light\"]\nresolver = \"2\"\n\n\
             [workspace.package]\nversion = \"0.2.3\"\n\n\
             [workspace.dependencies]\nlight = { path = \"light\" }\n",
        )
        .expect("root manifest");
        let app = root.join("app");
        fs::create_dir_all(&app).expect("app");
        fs::write(
            app.join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [dependencies]\nlight = { workspace = true }\n",
        )
        .expect("app manifest");
        let light = root.join("light");
        fs::create_dir_all(light.join("src")).expect("light src");
        fs::write(light.join("src/lib.rs"), "").expect("light lib");
        fs::write(
            light.join("Cargo.toml"),
            "[package]\nname = \"light\"\nversion.workspace = true\nedition = \"2021\"\n",
        )
        .expect("light manifest");

        let lock = Lockfile::from_project(&app).expect("from_project");
        assert_eq!(lock.core, "0.2.3", "версия ядра из workspace");
        assert!(lock.components.is_empty());
    }

    #[test]
    fn from_project_reads_components() {
        let dir = temp_dir("from-project");
        fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname=\"p\"\nversion=\"0.1.0\"\n\n[dependencies]\nlight = \"0.1\"\nlight-fw-element-form = \"0.1\"\n",
        )
        .expect("write");
        let lock = Lockfile::from_project(&dir).expect("from_project");
        assert_eq!(lock.version, 2);
        assert_eq!(lock.components.len(), 1);
        assert_eq!(lock.components[0].name, "light-fw-element-form");
        assert_eq!(lock.core, "0.1.0");
    }

    #[test]
    fn from_project_includes_external_component() {
        let dir = temp_dir("external");
        fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname=\"p\"\nversion=\"0.1.0\"\n\n[dependencies]\nlight = \"0.1\"\n\
             light-fw-datepicker = { version = \"0.3.0\", optional = true }\n",
        )
        .expect("write");
        let lock = Lockfile::from_project(&dir).expect("from_project");
        assert_eq!(lock.components.len(), 1);
        assert_eq!(lock.components[0].name, "light-fw-datepicker");
        assert_eq!(lock.components[0].version, "0.3.0");
        assert_eq!(lock.components[0].source, "crates.io");
    }

    #[test]
    fn is_actual_detects_drift() {
        let dir = temp_dir("actual");
        fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname=\"p\"\nversion=\"0.1.0\"\n\n[dependencies]\nlight = \"0.1\"\nlight-fw-element-form = \"0.1\"\n",
        )
        .expect("write");
        // Нет файла → не актуален.
        assert!(!is_actual(&dir).expect("is_actual"));
        // Записываем корректный lock → актуален.
        Lockfile::from_project(&dir)
            .expect("build")
            .write(&dir)
            .expect("write lock");
        assert!(is_actual(&dir).expect("is_actual"));
        // Меняем Cargo.toml → снова не актуален.
        fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname=\"p\"\nversion=\"0.1.0\"\n\n[dependencies]\nlight = \"0.1\"\n",
        )
        .expect("write");
        assert!(!is_actual(&dir).expect("is_actual"));
    }

    #[test]
    fn diff_reports_added_removed_changed() {
        let base = Lockfile {
            version: 1,
            core: "0.1.0".to_string(),
            plugins: BTreeMap::new(),
            components: vec![
                component("light-fw-element-form", "0.1.0"),
                component("light-fw-behavior-validation", "0.1.0"),
            ],
        };
        let updated = Lockfile {
            version: 1,
            core: "0.1.0".to_string(),
            plugins: BTreeMap::new(),
            components: vec![
                component("light-fw-element-form", "0.2.0"),
                component("light-widget-datepicker", "0.3.0"),
            ],
        };
        let changes = diff(&base, &updated);
        assert_eq!(changes.changed, vec!["light-fw-element-form"]);
        assert_eq!(changes.added, vec!["light-widget-datepicker"]);
        assert_eq!(changes.removed, vec!["light-fw-behavior-validation"]);
        assert!(!changes.is_empty());
        assert!(changes.to_text().contains("~ light-fw-element-form"));
        assert!(diff(&base, &base).is_empty());
    }

    fn component(name: &str, version: &str) -> LockComponent {
        LockComponent {
            name: name.to_string(),
            version: version.to_string(),
            source: "workspace".to_string(),
            path: None,
            dependencies: Vec::new(),
            format: None,
            sha256: None,
            pack_sha256: None,
            signature: None,
        }
    }

    #[test]
    fn set_plugin_priority_inserts_and_overwrites() {
        let mut lock = empty_lock();
        lock.set_plugin_priority("datepicker", "light-fw-datepicker");
        assert_eq!(
            lock.plugin_priority("datepicker"),
            Some("light-fw-datepicker")
        );
        // Повторный вызов перезаписывает победителя.
        lock.set_plugin_priority("datepicker", "light-widget-datepicker");
        assert_eq!(
            lock.plugin_priority("datepicker"),
            Some("light-widget-datepicker")
        );
        // Незафиксированный тег — None.
        assert_eq!(lock.plugin_priority("color-picker"), None);
    }

    #[test]
    fn old_lockfile_without_plugins_parses_empty() {
        // Обратная совместимость: файл без секции [plugins] разбирается как
        // пустой набор приоритетов, сериализуется валидно.
        let text = "# light.lock\nversion = 1\ncore = \"0.1.0\"\n\n\
                    [[component]]\nname = \"light-fw-element-form\"\n\
                    version = \"0.1.0\"\nsource = \"crates.io\"\n";
        let lock = Lockfile::from_toml(text).expect("from_toml");
        assert!(lock.plugins.is_empty(), "старый файл → нет приоритетов");
        assert_eq!(lock.components.len(), 1);
        // После записи секция [plugins] появляется, но пуста (томli-edit
        // пропускает пустые таблицы), round-trip стабилен.
        let out = lock.to_toml().expect("to_toml");
        let reparsed = Lockfile::from_toml(&out).expect("reparse");
        assert_eq!(reparsed, lock);
    }

    #[test]
    fn plugins_serialize_to_named_keys() {
        let mut lock = empty_lock();
        lock.set_plugin_priority("datepicker", "light-widget-datepicker");
        let text = lock.to_toml().expect("to_toml");
        // Ключ-тег = значение-крейт внутри секции [plugins].
        assert!(text.contains("[plugins]"), "отсутствует [plugins]\n{text}");
        assert!(
            text.contains("datepicker = \"light-widget-datepicker\""),
            "нет пары тег→крейт\n{text}"
        );
        let parsed = Lockfile::from_toml(&text).expect("from_toml");
        assert_eq!(parsed, lock);
    }

    #[test]
    fn from_project_preserves_plugins_from_existing_lock() {
        // Приоритеты не выводятся из Cargo.toml — они переносятся из
        // существующего light.lock при регенерации.
        let dir = temp_dir("preserve-plugins");
        fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname=\"p\"\nversion=\"0.1.0\"\n\n[dependencies]\nlight = \"0.1\"\n",
        )
        .expect("write");
        // Записываем lock с одним приоритетом.
        let mut seed = Lockfile::from_project(&dir).expect("seed");
        seed.set_plugin_priority("datepicker", "light-widget-datepicker");
        seed.write(&dir).expect("write seed lock");
        // Регенерация из Cargo.toml должна сохранить приоритет.
        let regenerated = Lockfile::from_project(&dir).expect("regen");
        assert_eq!(
            regenerated.plugin_priority("datepicker"),
            Some("light-widget-datepicker"),
            "приоритет должен переноситься из light.lock"
        );
    }

    #[test]
    fn template_count_works() {
        let dir = temp_dir("count");
        fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname=\"p\"\nversion=\"0.1.0\"\n",
        )
        .expect("write");
        assert_eq!(template_count(&dir).expect("count"), 0);
    }

    #[test]
    fn v1_lock_reads_with_missing_additive_fields() {
        let text = "version = 1\ncore = \"0.1.0\"\n\n\
                    [[component]]\nname = \"light-fw-element-form\"\n\
                    version = \"0.1.0\"\nsource = \"crates.io\"\n\n\
                    [[component.dependencies]]\nname = \"light-fw-core\"\nversion = \"0.1.0\"\n";
        let parsed = Lockfile::from_toml(text).expect("v1 parse");
        assert_eq!(parsed.version, 1);
        assert_eq!(parsed.components[0].format, None);
        assert_eq!(parsed.components[0].sha256, None);
        assert_eq!(parsed.components[0].pack_sha256, None);
        assert_eq!(parsed.components[0].signature, None);
        assert_eq!(parsed.components[0].dependencies[0].sha256, None);
    }

    #[test]
    fn v2_roundtrip_preserves_additive_fields() {
        let mut lock = Lockfile {
            version: 2,
            core: "0.1.0".to_string(),
            plugins: BTreeMap::new(),
            components: vec![component("light-fw-element-form", "0.1.0")],
        };
        lock.components[0].format = Some(1);
        lock.components[0].sha256 = Some("a".repeat(64));
        lock.components[0].pack_sha256 = Some("b".repeat(64));
        lock.components[0].signature = Some("QUJD".to_string());
        let text = lock.to_toml().expect("to_toml");
        assert!(text.contains("format = 1"), "{text}");
        assert_eq!(Lockfile::from_toml(&text).expect("parse"), lock);
    }

    fn write_cargo(dir: &std::path::Path) {
        fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname=\"p\"\nversion=\"0.1.0\"\n\n[dependencies]\nlight = \"0.1\"\nlight-fw-element-form = \"0.1\"\n",
        )
        .expect("write Cargo.toml");
    }

    #[test]
    fn verify_missing_and_v1_and_invalid() {
        let dir = temp_dir("verify-basic");
        write_cargo(&dir);
        assert_eq!(verify_project_lock(&dir, None)[0].code, "lock_missing");
        fs::write(dir.join("light.lock"), "version = 1\ncore = \"0.1.0\"\n").expect("v1");
        assert!(
            verify_project_lock(&dir, None)
                .iter()
                .any(|i| i.code == "lock_outdated"),
            "v1 must be outdated"
        );
        fs::write(dir.join("light.lock"), "version = [[\n").expect("invalid");
        assert_eq!(verify_project_lock(&dir, None)[0].code, "lock_invalid");
    }

    #[test]
    fn verify_cargo_lock_version_mismatch() {
        let dir = temp_dir("verify-cargolock");
        write_cargo(&dir);
        Lockfile::from_project(&dir)
            .expect("build")
            .write(&dir)
            .expect("write");
        assert!(verify_project_lock(&dir, None).is_empty(), "fresh lock ok");
        fs::write(
            dir.join("Cargo.lock"),
            "[[package]]\nname = \"light-fw-element-form\"\nversion = \"9.9.9\"\n",
        )
        .expect("Cargo.lock");
        let issues = verify_project_lock(&dir, None);
        assert!(
            issues.iter().any(|i| i.code == "lock_mismatch"),
            "version mismatch: {issues:?}"
        );
        fs::write(
            dir.join("Cargo.lock"),
            "[[package]]\nname = \"other\"\nversion = \"1.0.0\"\n",
        )
        .expect("Cargo.lock missing pkg");
        assert!(
            verify_project_lock(&dir, None)
                .iter()
                .any(|i| i.code == "lock_mismatch"),
            "missing package"
        );
    }

    #[cfg(feature = "archive")]
    #[test]
    fn from_project_enriches_from_store_and_missing_store_ok() {
        let old = std::env::var("LIGHT_STORE").ok();
        let store_root = temp_dir("store-enrich");
        let index = store_root.join("index");
        fs::create_dir_all(&index).expect("index");
        let obj_dir = store_root.join("objects").join("sha256");
        fs::create_dir_all(&obj_dir).expect("objects");
        let pack_sha = "a".repeat(64);
        let entry_json = format!(
            "{{\"manifest\":{{\"pack_format\":1,\"component\":\"light-fw-element-form\",\"version\":\"0.1.0\",\"light_compat\":\"^0.1\",\"features\":[],\"tags\":[],\"crates\":[{{\"name\":\"light-fw-element-form\",\"version\":\"0.1.0\",\"sha256\":\"{}\"}}],\"size\":0,\"date\":\"2026-01-01\"}},\"pack_sha256\":\"{pack_sha}\"}}",
            "c".repeat(64)
        );
        fs::write(index.join("light-fw-element-form-0.1.0.json"), entry_json).expect("index json");
        fs::write(obj_dir.join(format!("{pack_sha}.sig")), "Zm9v\n").expect("sig");
        unsafe { std::env::set_var("LIGHT_STORE", &store_root) };
        let dir = temp_dir("enrich-project");
        write_cargo(&dir);
        let lock = Lockfile::from_project(&dir).expect("from_project with store");
        let comp = &lock.components[0];
        assert_eq!(comp.format, Some(1));
        assert_eq!(comp.pack_sha256.as_deref(), Some(pack_sha.as_str()));
        assert_eq!(comp.sha256.as_deref(), Some("c".repeat(64).as_str()));
        assert_eq!(comp.signature.as_deref(), Some("Zm9v"));
        unsafe { std::env::set_var("LIGHT_STORE", store_root.join("nonexistent")) };
        let lock2 = Lockfile::from_project(&dir).expect("missing store must not fail");
        assert_eq!(lock2.components[0].pack_sha256, None);
        match old {
            Some(v) => unsafe { std::env::set_var("LIGHT_STORE", v) },
            None => unsafe { std::env::remove_var("LIGHT_STORE") },
        }
    }

    /// Требование без последнего сегмента pre-release (`0.25.0-alpha.1` ->
    /// `0.25.0-alpha`), как в alpha journey.
    fn pre_req() -> String {
        crate::metadata::types::LIGHT_CORE_VERSION
            .rsplit_once('.')
            .map(|(prefix, _)| prefix.to_string())
            .unwrap_or_else(|| crate::metadata::types::LIGHT_CORE_VERSION.to_string())
    }

    fn major_minor() -> String {
        let parts: Vec<&str> = crate::metadata::types::LIGHT_CORE_VERSION
            .split('.')
            .collect();
        parts[..2.min(parts.len())].join(".")
    }

    #[test]
    fn from_project_prefers_cargo_lock_exact_versions() {
        let current = crate::metadata::types::LIGHT_CORE_VERSION;
        let dir = temp_dir("cargo-lock-exact");
        fs::write(
            dir.join("Cargo.toml"),
            format!(
                "[package]\nname=\"p\"\nversion=\"0.1.0\"\n\n[dependencies]\nlight-fw = \"{req}\"\nlight-fw-element-form = \"{req}\"\n",
                req = pre_req()
            ),
        )
        .expect("write");
        let mut cargo_lock = String::new();
        for name in [
            "light-fw",
            "light-fw-core",
            "light-fw-element-form",
            "light-fw-css",
            "light-fw-html",
            "light-fw-macros",
        ] {
            cargo_lock.push_str(&format!(
                "[[package]]\nname = \"{name}\"\nversion = \"{current}\"\n\n"
            ));
        }
        fs::write(dir.join("Cargo.lock"), &cargo_lock).expect("Cargo.lock");
        let lock = Lockfile::from_project(&dir).expect("from_project");
        assert_eq!(lock.core, current, "core из Cargo.lock");
        assert_eq!(lock.components.len(), 1);
        assert_eq!(lock.components[0].name, "light-fw-element-form");
        assert_eq!(
            lock.components[0].version, current,
            "компонент из Cargo.lock"
        );
        lock.write(&dir).expect("write lock");
        assert!(
            verify_project_lock(&dir, None).is_empty(),
            "internal crates must not be flagged: {:?}",
            verify_project_lock(&dir, None)
        );
        assert!(is_actual(&dir).expect("is_actual"));
        // Unknown extra component in Cargo.lock still flagged.
        fs::write(
            dir.join("Cargo.lock"),
            format!(
                "{cargo_lock}[[package]]\nname = \"light-fw-unknown-extra\"\nversion = \"1.0.0\"\n"
            ),
        )
        .expect("Cargo.lock with extra");
        let issues = verify_project_lock(&dir, None);
        assert!(
            issues
                .iter()
                .any(|i| i.component.as_deref() == Some("light-fw-unknown-extra")),
            "unknown extra component must be flagged: {issues:?}"
        );
    }

    #[test]
    fn from_project_without_cargo_lock_uses_current_version() {
        let current = crate::metadata::types::LIGHT_CORE_VERSION;
        let dir = temp_dir("no-cargo-lock-current");
        fs::write(
            dir.join("Cargo.toml"),
            format!(
                "[package]\nname=\"p\"\nversion=\"0.1.0\"\n\n[dependencies]\nlight-fw = \"{mm}\"\nlight-fw-element-form = \"{mm}\"\n",
                mm = major_minor()
            ),
        )
        .expect("write");
        let lock = Lockfile::from_project(&dir).expect("from_project");
        assert_eq!(lock.core, current, "init minor req -> exact current");
        assert_eq!(
            lock.components[0].version, current,
            "component -> exact current"
        );
        // Stable project on another minor keeps min_version behavior.
        let dir2 = temp_dir("no-cargo-lock-stable");
        fs::write(
            dir2.join("Cargo.toml"),
            "[package]\nname=\"p\"\nversion=\"0.1.0\"\n\n[dependencies]\nlight-fw = \"0.24\"\nlight-fw-element-form = \"0.24\"\n",
        )
        .expect("write stable");
        if major_minor() != "0.24" {
            let lock2 = Lockfile::from_project(&dir2).expect("from_project stable");
            assert_eq!(lock2.core, "0.24.0");
            assert_eq!(lock2.components[0].version, "0.24.0");
        }
    }

    #[cfg(feature = "archive")]
    #[test]
    fn verify_store_tamper_and_signature() {
        let store_root = temp_dir("store-verify");
        let crate_dir = store_root
            .join("crates")
            .join("light-fw-element-form-0.1.0");
        fs::create_dir_all(crate_dir.join("src")).expect("crate dir");
        let content = "pub fn f() {}\n";
        fs::write(crate_dir.join("src/lib.rs"), content).expect("crate file");
        let crate_sha = crate::pack::crate_tree_hash(&[(
            "src/lib.rs".to_string(),
            content.as_bytes().to_vec(),
        )]);
        let obj_bytes = b"pack-bytes";
        use sha2::{Digest, Sha256};
        let pack_sha = hex::encode(Sha256::digest(obj_bytes));
        let obj_dir = store_root.join("objects").join("sha256");
        fs::create_dir_all(&obj_dir).expect("objects");
        fs::write(obj_dir.join(format!("{pack_sha}.lightpack")), obj_bytes).expect("object");
        fs::write(obj_dir.join(format!("{pack_sha}.sig")), "Zm9v\n").expect("sig");
        let index = store_root.join("index");
        fs::create_dir_all(&index).expect("index");
        let entry_json = format!(
            "{{\"manifest\":{{\"pack_format\":1,\"component\":\"light-fw-element-form\",\"version\":\"0.1.0\",\"light_compat\":\"^0.1\",\"features\":[],\"tags\":[],\"crates\":[{{\"name\":\"light-fw-element-form\",\"version\":\"0.1.0\",\"sha256\":\"{crate_sha}\"}}],\"size\":0,\"date\":\"2026-01-01\"}},\"pack_sha256\":\"{pack_sha}\"}}"
        );
        fs::write(index.join("light-fw-element-form-0.1.0.json"), entry_json).expect("index");
        let dir = temp_dir("verify-store-project");
        write_cargo(&dir);
        let mut lock = Lockfile::from_project(&dir).expect("build");
        lock.components[0].format = Some(1);
        lock.components[0].sha256 = Some(crate_sha.clone());
        lock.components[0].pack_sha256 = Some(pack_sha.clone());
        lock.components[0].signature = Some("Zm9v".to_string());
        lock.write(&dir).expect("write lock");
        assert!(
            verify_project_lock(&dir, Some(&store_root)).is_empty(),
            "intact store must verify"
        );
        lock.components[0].signature = Some("bad".to_string());
        lock.write(&dir).expect("write bad sig lock");
        assert!(
            verify_project_lock(&dir, Some(&store_root))
                .iter()
                .any(|i| i.code == "lock_signature_mismatch"),
            "signature mismatch"
        );
        fs::write(crate_dir.join("src/lib.rs"), "tampered").expect("tamper crate");
        assert!(
            verify_project_lock(&dir, Some(&store_root))
                .iter()
                .any(|i| i.code == "lock_store_corrupt"),
            "crate tamper"
        );
    }
}
