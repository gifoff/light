#[allow(clippy::module_inception)]
#[cfg(test)]
mod tests {
    use crate::doctor::*;
    use std::fs;
    use std::path::{Path, PathBuf};

    struct MockProbe {
        rustc: Option<semver::Version>,
        cargo: Option<semver::Version>,
        rustup: Option<semver::Version>,
        network: bool,
        offline: bool,
    }

    impl EnvironmentProbe for MockProbe {
        fn rustc_version(&self) -> Option<semver::Version> {
            self.rustc.clone()
        }
        fn cargo_version(&self) -> Option<semver::Version> {
            self.cargo.clone()
        }
        fn rustup_version(&self) -> Option<semver::Version> {
            self.rustup.clone()
        }
        fn network_reachable(&self) -> bool {
            self.network
        }
        fn is_offline(&self) -> bool {
            self.offline
        }
    }

    fn ok_probe() -> MockProbe {
        MockProbe {
            rustc: Some(semver::Version::new(1, 80, 0)),
            cargo: Some(semver::Version::new(1, 80, 0)),
            rustup: Some(semver::Version::new(1, 27, 0)),
            network: true,
            offline: false,
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("light-fw-cli-doctor-{name}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn write_project(dir: &Path, cargo: &str, templates: &[(&str, &str)]) {
        fs::write(dir.join("Cargo.toml"), cargo).expect("write Cargo.toml");
        if !templates.is_empty() {
            let tdir = dir.join("templates");
            fs::create_dir_all(&tdir).expect("create templates");
            for (name, content) in templates {
                fs::write(tdir.join(name), content).expect("write template");
            }
        }
    }

    #[test]
    fn detects_core_version_in_workspace() {
        let root = temp_dir("workspace-core");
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

        let report = doctor(&app, &ok_probe()).expect("doctor");
        assert_eq!(report.project.core_version.as_deref(), Some("0.2.3"));
        assert!(
            !report.issues.iter().any(|i| i
                .message
                .contains("не удалось определить версию light-fw-core")),
            "ядро определено: {:?}",
            report.issues
        );
    }

    #[test]
    fn healthy_project_has_no_errors() {
        let dir = temp_dir("healthy");
        write_project(
            &dir,
            "[package]\nname = \"p\"\nversion = \"0.1.0\"\n[workspace]\n\n[dependencies]\nlight = \"0.1\"\n",
            &[("app.html", "<div></div>")],
        );
        let report = doctor(&dir, &ok_probe()).expect("doctor");
        assert!(!report.has_errors(), "issues: {:?}", report.issues);
        assert_eq!(report.project.templates_found, 1);
        assert!(!report.project.lockfile_present);
        assert!(report.components.is_empty());
    }

    #[test]
    fn old_rustc_is_an_error() {
        let dir = temp_dir("old-rustc");
        write_project(
            &dir,
            "[package]\nname = \"p\"\nversion = \"0.1.0\"\n[workspace]\n\n[dependencies]\nlight = \"0.1\"\n",
            &[("app.html", "<div></div>")],
        );
        let mut probe = ok_probe();
        probe.rustc = Some(semver::Version::new(1, 60, 0));
        let report = doctor(&dir, &probe).expect("doctor");
        assert!(report.has_errors());
    }

    #[test]
    fn missing_templates_is_warning_not_error() {
        let dir = temp_dir("no-templates");
        write_project(
            &dir,
            "[package]\nname = \"p\"\nversion = \"0.1.0\"\n[workspace]\n\n[dependencies]\nlight = \"0.1\"\n",
            &[],
        );
        let report = doctor(&dir, &ok_probe()).expect("doctor");
        assert!(!report.has_errors());
        assert_eq!(report.project.templates_found, 0);
        assert!(
            report
                .issues
                .iter()
                .any(|i| i.severity == Severity::Warning && i.message.contains("шаблон"))
        );
    }

    #[test]
    fn incompatible_component_is_error() {
        let dir = temp_dir("incompatible");
        write_project(
            &dir,
            "[package]\nname = \"p\"\nversion = \"0.1.0\"\n[workspace]\n\n[dependencies]\nlight = \"0.1\"\nlight-fw-element-form = \"0.1\"\n",
            &[("app.html", "<checkbox></checkbox>")],
        );
        // Registry требует core ^0.6; проект на light 0.1 — несовместимо.
        let report = doctor(&dir, &ok_probe()).expect("doctor");
        assert!(
            report
                .components
                .iter()
                .any(|c| c.name == "light-fw-element-form")
        );
        assert!(report.has_errors(), "issues: {:?}", report.issues);
    }

    /// FIX8 (N2): проект с `light-fw-ui` обязан показать ровно 1 компонент —
    /// ранее `analyze_project().installed` (фильтр по `ComponentRegistry::builtin()`)
    /// не знал о `light-fw-ui`, поэтому doctor показывал «Компоненты (0)».
    #[test]
    fn project_with_light_fw_ui_shows_one_component() {
        let dir = temp_dir("with-fw-ui");
        write_project(
            &dir,
            "[package]\nname = \"p\"\nversion = \"0.1.0\"\n[workspace]\n\n\
             [dependencies]\nlight = \"^0.25\"\nlight-fw-ui = \"0.25.0-alpha.1\"\n",
            &[("app.html", "<dialog></dialog>")],
        );
        let report = doctor(&dir, &ok_probe()).expect("doctor");
        assert_eq!(
            report.components.len(),
            1,
            "ожидался ровно 1 компонент: {:?}",
            report.components
        );
        let ui = &report.components[0];
        assert_eq!(ui.name, "light-fw-ui");
        // Совместимо: registry core ^0.25, ядро ^0.25 → compatible=true.
        assert!(
            ui.compatible,
            "light-fw-ui должен быть совместим с core ^0.25"
        );
        assert!(
            !report.has_errors(),
            "совместимый проект не обязан иметь ошибки: {:?}",
            report.issues
        );
    }

    /// FIX8 (N2): проект БЕЗ `light-fw-ui` показывает 0 компонентов.
    /// Регресс-контроль: добавление записи в registry.toml не должно
    /// приписывать компоненты, которых нет в Cargo.toml.
    #[test]
    fn project_without_light_fw_ui_shows_zero_components() {
        let dir = temp_dir("without-fw-ui");
        write_project(
            &dir,
            "[package]\nname = \"p\"\nversion = \"0.1.0\"\n[workspace]\n\n\
             [dependencies]\nlight = \"^0.21\"\n",
            &[("app.html", "<div></div>")],
        );
        let report = doctor(&dir, &ok_probe()).expect("doctor");
        assert!(
            report.components.is_empty(),
            "не должно быть компонентов: {:?}",
            report.components
        );
    }

    /// FIX8b: проект с `light-fw-ui` (core = `^0.25`) на ядре
    /// `0.25.0-alpha.1` обязан показывать компонент БЕЗ флага «несовместим».
    /// До фикса `checks.rs` матчил requirement против сырой pre-release версии,
    /// и формальный semver 2.0 исключал её из release-требования `^0.25`.
    #[test]
    fn doctor_accepts_prerelease_core_with_release_requirement() {
        let dir = temp_dir("prerelease-core");
        write_project(
            &dir,
            "[package]\nname = \"p\"\nversion = \"0.1.0\"\n[workspace]\n\n\
             [dependencies]\nlight = \"0.25.0-alpha.1\"\nlight-fw-ui = \"0.25.0-alpha.1\"\n",
            &[("app.html", "<dialog></dialog>")],
        );
        let report = doctor(&dir, &ok_probe()).expect("doctor");
        assert_eq!(
            report.project.core_version.as_deref(),
            Some("0.25.0-alpha.1"),
            "ядро должно распознаться как pre-release"
        );
        let ui = report
            .components
            .iter()
            .find(|c| c.name == "light-fw-ui")
            .unwrap_or_else(|| panic!("ожидался light-fw-ui: {:?}", report.components));
        assert!(
            ui.compatible,
            "light-fw-ui обязан быть совместим с core 0.25.0-alpha.1 (единое правило pre-release)"
        );
        assert!(!report.has_errors(), "все в порядке: {:?}", report.issues);
    }

    #[test]
    fn missing_cargo_toml_is_error() {
        let dir = temp_dir("no-manifest");
        let report = doctor(&dir, &ok_probe()).expect("doctor");
        assert!(report.has_errors());
    }

    #[test]
    fn modern_project_missing_lockfile_is_warning_with_action() {
        let dir = temp_dir("modern-no-lock");
        write_project(
            &dir,
            "[package]\nname = \"p\"\nversion = \"0.1.0\"\n[dependencies]\nlight-fw = \"0.24\"\n",
            &[("app.html", "<div></div>")],
        );
        let report = doctor(&dir, &ok_probe()).expect("doctor");
        assert!(!report.has_errors(), "{:?}", report.issues);
        assert!(
            report.issues.iter().any(|i| {
                i.severity == Severity::Warning
                    && i.message.contains("light.lock")
                    && i.action.as_deref() == Some("light lock")
            }),
            "{:?}",
            report.issues
        );
    }

    #[test]
    fn stale_lockfile_is_warning_with_action() {
        let dir = temp_dir("stale-lock");
        write_project(
            &dir,
            "[package]\nname = \"p\"\nversion = \"0.1.0\"\n[dependencies]\nlight-fw = \"0.24\"\nlight-fw-ui = \"0.24.0\"\n",
            &[("app.html", "<dialog></dialog>")],
        );
        fs::write(dir.join("light.lock"), "version = 1\ncore = \"0.0.0\"\n")
            .expect("write stale lock");
        let report = doctor(&dir, &ok_probe()).expect("doctor");
        assert!(
            report.issues.iter().any(|i| {
                i.message.contains("устарел") && i.action.as_deref() == Some("light lock")
            }),
            "{:?}",
            report.issues
        );
    }

    #[test]
    fn missing_light_features_is_error_with_action() {
        let dir = temp_dir("missing-features");
        write_project(
            &dir,
            "[package]\nname = \"p\"\nversion = \"0.1.0\"\n[dependencies]\nlight-fw = { version = \"0.24\", default-features = false }\nlight-fw-element-form = \"0.24.0\"\n",
            &[("app.html", "<checkbox></checkbox>")],
        );
        let report = doctor(&dir, &ok_probe()).expect("doctor");
        assert!(
            report.issues.iter().any(|i| {
                i.severity == Severity::Error
                    && i.message.contains("elements-form")
                    && i.action.as_deref().is_some_and(|a| a.contains("light add"))
            }),
            "{:?}",
            report.issues
        );
    }

    #[test]
    fn bad_light_config_is_registry_issue() {
        let dir = temp_dir("bad-config");
        write_project(
            &dir,
            "[package]\nname = \"p\"\nversion = \"0.1.0\"\n[dependencies]\nlight = \"0.1\"\n",
            &[("app.html", "<div></div>")],
        );
        fs::write(dir.join("light.config.json"), "{ broken").expect("write config");
        let report = doctor(&dir, &ok_probe()).expect("doctor");
        assert!(!report.registry.valid, "{:?}", report.registry);
        assert!(report.registry.builtin_ok);
        assert!(
            report
                .issues
                .iter()
                .any(|i| i.message.contains("light.config.json")),
            "{:?}",
            report.issues
        );
    }

    #[test]
    fn offline_skips_registry_network_check() {
        let dir = temp_dir("offline-registry");
        write_project(
            &dir,
            "[package]\nname = \"p\"\nversion = \"0.1.0\"\n[dependencies]\nlight = \"0.1\"\n",
            &[("app.html", "<div></div>")],
        );
        let mut probe = ok_probe();
        probe.network = false;
        probe.offline = true;
        let report = doctor(&dir, &probe).expect("doctor");
        assert!(report.registry.offline);
        assert!(
            !report
                .issues
                .iter()
                .any(|i| i.message.contains("реестр") && i.message.contains("недоступен")),
            "{:?}",
            report.issues
        );
    }

    #[test]
    fn vendor_requires_and_conflicts_are_reported() {
        let dir = temp_dir("vendor-deps");
        write_project(
            &dir,
            "[package]\nname = \"p\"\nversion = \"0.1.0\"\n[dependencies]\nlight-fw = \"0.24\"\nlight-fw-element-form = \"0.24.0\"\nlight-fw-ui = \"0.24.0\"\n",
            &[("app.html", "<checkbox></checkbox>")],
        );
        let vendor = dir.join("vendor").join("light-fw-element-form");
        fs::create_dir_all(&vendor).expect("vendor dir");
        fs::write(
            vendor.join("Cargo.toml"),
            "[package]\nname = \"light-fw-element-form\"\nversion = \"0.24.0\"\nedition = \"2021\"\n\n\
             [package.metadata.light]\nkind = \"element\"\ndisplay-name = \"Form\"\ncore = \"^0.24\"\n\n\
             [package.metadata.light.requires]\ncomponents = [\"light-fw-behavior-validation ^0.24\"]\n\n\
             [package.metadata.light.provides]\nelements = [\"checkbox\"]\n",
        )
        .expect("vendor manifest");
        let report = doctor(&dir, &ok_probe()).expect("doctor");
        assert!(
            report.issues.iter().any(|i| {
                i.message.contains("light-fw-behavior-validation")
                    && i.action.as_deref() == Some("light add light-fw-behavior-validation")
            }),
            "{:?}",
            report.issues
        );
    }

    #[test]
    fn outdated_agents_md_is_warning_with_action() {
        let dir = temp_dir("agents-outdated");
        write_project(
            &dir,
            "[package]\nname = \"p\"\nversion = \"0.1.0\"\n[workspace]\n\n[dependencies]\nlight = \"0.1\"\n",
            &[("app.html", "<div></div>")],
        );
        fs::write(dir.join("AGENTS.md"), "# AGENTS.md\n").expect("write stale AGENTS.md");
        let report = doctor(&dir, &ok_probe()).expect("doctor");
        assert!(
            report.issues.iter().any(|i| {
                i.severity == Severity::Warning
                    && i.message.contains("AGENTS.md устарел")
                    && i.action.as_deref() == Some("light init --update-agents")
            }),
            "{:?}",
            report.issues
        );
        assert!(!report.has_errors());
        // JSON includes the issue action.
        let value = report.to_json();
        assert!(
            value["issues"]
                .as_array()
                .map(|arr| arr
                    .iter()
                    .any(|i| i["action"] == "light init --update-agents"))
                .unwrap_or(false),
            "{value}"
        );
    }

    #[test]
    fn fresh_and_absent_agents_md_have_no_agents_warning() {
        let dir = temp_dir("agents-fresh");
        write_project(
            &dir,
            "[package]\nname = \"p\"\nversion = \"0.1.0\"\n[workspace]\n\n[dependencies]\nlight = \"0.1\"\n",
            &[("app.html", "<div></div>")],
        );
        let fresh = crate::init::render_agents_md("p", env!("CARGO_PKG_VERSION"), &[], false);
        fs::write(dir.join("AGENTS.md"), fresh).expect("write fresh AGENTS.md");
        let report = doctor(&dir, &ok_probe()).expect("doctor");
        assert!(
            !report
                .issues
                .iter()
                .any(|i| i.message.contains("AGENTS.md устарел")),
            "{:?}",
            report.issues
        );
        fs::remove_file(dir.join("AGENTS.md")).expect("remove AGENTS.md");
        let report = doctor(&dir, &ok_probe()).expect("doctor absent");
        assert!(
            !report
                .issues
                .iter()
                .any(|i| i.message.contains("AGENTS.md устарел")),
            "{:?}",
            report.issues
        );
    }

    #[test]
    fn json_serializes_and_round_trips() {
        let dir = temp_dir("json");
        write_project(
            &dir,
            "[package]\nname = \"p\"\nversion = \"0.1.0\"\n[workspace]\n\n[dependencies]\nlight = \"0.1\"\n",
            &[("app.html", "<div></div>")],
        );
        let report = doctor(&dir, &ok_probe()).expect("doctor");
        let value = report.to_json();
        assert_eq!(value["project"]["templates_found"], 1);
        assert_eq!(value["environment"]["cli"], env!("CARGO_PKG_VERSION"));
        assert!(value["issues"].is_array());
    }
}
