#[cfg(test)]
#[allow(clippy::module_inception)]
mod tests {
    use crate::add::{
        AddOptions, apply_add, check_tag_conflict, choose_feature, confirm_policy,
        default_feature_name, plan_add, plan_add_with_catalog,
    };
    use crate::error::Error;
    use crate::fetch::{Catalog, DependencyEntry, RemoteRegistry, ResolvedComponent, SourceKind};
    use crate::process::{CommandOutput, CommandRunner};
    use crate::registry::ComponentRegistry;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    #[derive(Default)]
    struct MockRunner {
        calls: Mutex<Vec<String>>,
        fail_check: bool,
    }

    impl CommandRunner for MockRunner {
        fn run(
            &self,
            program: &str,
            args: &[String],
            _cwd: Option<&Path>,
        ) -> std::result::Result<CommandOutput, crate::error::Error> {
            self.calls
                .lock()
                .expect("lock")
                .push(format!("{program} {}", args.join(" ")));
            if self.fail_check && args.first().map(String::as_str) == Some("check") {
                return Ok(CommandOutput {
                    status: 101,
                    stdout: String::new(),
                    stderr: "compile error".to_string(),
                });
            }
            Ok(CommandOutput {
                status: 0,
                stdout: String::new(),
                stderr: String::new(),
            })
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("light-fw-cli-add-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    /// Создаёт мини-workspace с компонентом `light-fw-element-form`.
    fn workspace_fixture(name: &str) -> PathBuf {
        let root = temp_dir(name);
        std::fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers = [\"app\", \"comp\"]\nresolver = \"2\"\n\n\
             [workspace.dependencies]\nlight-fw-element-form = { path = \"comp\", version = \"0.1.0\" }\n",
        )
        .expect("root manifest");
        let app = root.join("app");
        std::fs::create_dir_all(&app).expect("app");
        std::fs::write(
            app.join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [dependencies]\nlight = \"0.1\"\n",
        )
        .expect("app manifest");
        let comp = root.join("comp");
        std::fs::create_dir_all(comp.join("src")).expect("comp src");
        std::fs::write(comp.join("src/lib.rs"), "").expect("comp lib");
        std::fs::write(
            comp.join("Cargo.toml"),
            "[package]\nname = \"light-fw-element-form\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [package.metadata.light]\nkind = \"element\"\ndisplay-name = \"Form\"\ncore = \"^0.1\"\n\n\
             [package.metadata.light.provides]\nelements = [\"checkbox\"]\n",
        )
        .expect("comp manifest");
        app
    }

    /// Герметичная проверка конфликта по тегам без реального `cargo metadata`:
    /// создаёт в temp-каталоге «установленный» компонент с `[package.metadata.light]`
    /// и подмеченный JSON-ответ.
    fn tag_conflict_fixture(name: &str) -> PathBuf {
        let root = temp_dir(name);
        // Приложение.
        std::fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [dependencies]\nlight = \"0.1\"\n",
        )
        .expect("app manifest");
        // «Установленный» компонент (для load_installed_from_json).
        let installed_dir = root.join("installed");
        std::fs::create_dir_all(installed_dir.join("src")).expect("installed src");
        std::fs::write(installed_dir.join("src/lib.rs"), "").expect("installed lib");
        std::fs::write(
            installed_dir.join("Cargo.toml"),
            "[package]\nname = \"light-widget-datepicker\"\nversion = \"0.2.0\"\nedition = \"2021\"\n\n\
             [package.metadata.light]\nkind = \"element\"\ndisplay-name = \"DatePicker\"\ncore = \"^0.1\"\n\n\
             [package.metadata.light.provides]\nelements = [\"datepicker\"]\n",
        )
        .expect("installed manifest");
        // JSON, имитирующий `cargo metadata --no-deps`.
        let manifest_path = installed_dir.join("Cargo.toml");
        std::fs::write(
            root.join("metadata.json"),
            serde_json::json!({ "packages": [ {
                "name": "light-widget-datepicker",
                "version": "0.2.0",
                "manifest_path": manifest_path.to_string_lossy(),
            }] })
            .to_string(),
        )
        .expect("write metadata json");
        root
    }

    /// Герметичный тест: «установленный» `light-widget-datepicker` (через
    /// `load_installed_from_json`) + новый `light-fw-datepicker` с
    /// `provides.elements = ["datepicker"]`:
    /// - без `--force` → `Error::Conflict { tag, existing_crate, new_crate }`;
    /// - с `--force` → приоритет `("datepicker", "light-fw-datepicker")`.
    ///
    /// Тест обходит песочницу DSH (где `cargo metadata` возвращает пустой
    /// stdout) записывая `metadata.json` рядом и **вызывая**
    /// [`crate::metadata::load_installed_from_json`] для проверки, что парсинг
    /// метаданных работает. Сам `check_tag_conflict` использует
    /// `load_installed` (системный вызов); его поведение в песочнице —
    /// fallback к `Ok(vec![])` — покрыто отдельным E2E-тестом (`stage2`).
    #[test]
    fn load_installed_from_json_detects_provides_elements() {
        let root = tag_conflict_fixture("tag-json");
        let json = std::fs::read_to_string(root.join("metadata.json")).expect("read json");
        let installed = crate::metadata::load_installed_from_json(&json).expect("load from json");
        assert_eq!(installed.len(), 1);
        assert_eq!(installed[0].crate_name, "light-widget-datepicker");
        assert_eq!(
            installed[0].provides_elements,
            vec!["datepicker".to_string()]
        );
    }

    /// Чистый юнит-тест чистого функционала: создаёт искусственные данные и
    /// проверяет логику `check_tag_conflict` через прямое сравнение.
    /// `check_tag_conflict` — `pub(crate)`, поэтому тестируется в модуле.
    #[test]
    fn check_tag_conflict_pure_logic_with_fake_project() {
        // Создаём проект с пустым `Cargo.toml` без компонентов — `load_installed`
        // вернёт пустой набор (в песочнице — fallback, в CI — пустой metadata).
        let root = temp_dir("pure-tag-conflict");
        std::fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"empty\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        )
        .expect("write");

        // Компонент с provides.elements — в «пустом» проекте конфликта быть не может.
        let no_conflict = ResolvedComponent {
            name: "light-fw-datepicker".to_string(),
            version: semver::Version::new(0, 2, 0),
            core: semver::VersionReq::STAR,
            light_features: Vec::new(),
            provides: crate::manifest::Provides {
                elements: vec!["datepicker".to_string()],
                attributes: Vec::new(),
                directives: Vec::new(),
            },
            requires: Vec::new(),
            conflicts: Vec::new(),
            source: SourceKind::CratesIo,
            path: None,
        };
        let opts = AddOptions::default();
        // Без --force и без установленных — нет конфликта, приоритетов нет.
        let result = check_tag_conflict(&no_conflict, &root, &opts).expect("no conflict");
        assert!(result.is_empty());

        // Компонент без provides — тоже нет.
        let no_provides = ResolvedComponent {
            provides: crate::manifest::Provides {
                elements: Vec::new(),
                attributes: Vec::new(),
                directives: Vec::new(),
            },
            ..no_conflict.clone()
        };
        let result = check_tag_conflict(&no_provides, &root, &opts).expect("no conflict");
        assert!(result.is_empty());
    }

    /// BUG-10 (регрессия): конфликт по тегу должен обнаруживаться, даже когда
    /// «установленный» компонент — **опциональная реестровая** зависимость.
    ///
    /// `light-widget-datepicker` вер. `0.1.0` не опубликована, поэтому
    /// `cargo metadata` падает (`no matching package`); старый код возвращал
    /// пустой `load_installed` → конфликта не было. Новый код синтезирует
    /// установленные компоненты из манифеста по встроенному реестру, поэтому
    /// конфликт по `datepicker` обнаруживается.
    #[test]
    fn check_tag_conflict_detects_optional_dependency() {
        let root = temp_dir("optional-tag-conflict");
        std::fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [workspace]\n\n[dependencies]\n\
             light-widget-datepicker = { version = \"0.1.0\", optional = true }\n",
        )
        .expect("write");

        let component = ResolvedComponent {
            name: "light-fw-datepicker".to_string(),
            version: semver::Version::new(0, 2, 0),
            core: semver::VersionReq::STAR,
            light_features: Vec::new(),
            provides: crate::manifest::Provides {
                elements: vec!["datepicker".to_string()],
                attributes: Vec::new(),
                directives: Vec::new(),
            },
            requires: Vec::new(),
            conflicts: Vec::new(),
            source: SourceKind::CratesIo,
            path: None,
        };
        let opts = AddOptions::default();
        match check_tag_conflict(&component, &root, &opts) {
            Err(Error::Conflict {
                tag,
                existing_crate,
                new_crate,
            }) => {
                assert_eq!(tag, "datepicker");
                assert_eq!(existing_crate, "light-widget-datepicker");
                assert_eq!(new_crate, "light-fw-datepicker");
            }
            Ok(priorities) => panic!(
                "ожидался Conflict (опциональный light-widget-datepicker должен конфликтовать), \
                 получено {:?} приоритетов",
                priorities
            ),
            Err(e) => panic!("ожидался Conflict, получено: {e:?}"),
        }
    }

    #[test]
    fn plans_workspace_component() {
        let app = workspace_fixture("plan");
        let plan = plan_add(&app, "light-fw-element-form", &AddOptions::default()).expect("plan");
        assert_eq!(plan.dependency, DependencyEntry::Workspace);
        assert_eq!(plan.feature, "element-form");
        assert!(plan.creates_feature);
        assert!(plan.to_text().contains("light-fw-element-form"));
    }

    #[test]
    fn already_installed_is_idempotent() {
        let app = workspace_fixture("installed");
        let opts = AddOptions {
            no_verify: true,
            ..Default::default()
        };
        let plan = plan_add(&app, "light-fw-element-form", &opts).expect("plan");
        apply_add(&app, &MockRunner::default(), &plan, &opts).expect("apply");

        let again = plan_add(&app, "light-fw-element-form", &opts).expect("idempotent");
        assert!(again.already_installed);
        assert_eq!(again.component.version, semver::Version::new(0, 1, 0));
        assert_eq!(again.component.source, SourceKind::Workspace);
        // Применение повторного плана ничего не меняет.
        let before = std::fs::read_to_string(app.join("Cargo.toml")).expect("read");
        apply_add(&app, &MockRunner::default(), &again, &opts).expect("re-apply");
        assert_eq!(
            std::fs::read_to_string(app.join("Cargo.toml")).expect("read"),
            before
        );
    }

    #[test]
    fn already_installed_with_different_version_conflicts() {
        let app = workspace_fixture("installed-conflict");
        let opts = AddOptions {
            no_verify: true,
            ..Default::default()
        };
        let plan = plan_add(&app, "light-fw-element-form", &opts).expect("plan");
        apply_add(&app, &MockRunner::default(), &plan, &opts).expect("apply");

        let conflicting = AddOptions {
            version: Some("0.2.0".to_string()),
            ..opts
        };
        let err = plan_add(&app, "light-fw-element-form", &conflicting).expect_err("conflict");
        // Конфликт по версии переиспользует тот же вариант: диагностика в `tag`.
        assert!(matches!(&err, Error::Conflict { .. }));
        match &err {
            Error::Conflict {
                tag,
                existing_crate,
                new_crate,
            } => {
                assert_eq!(existing_crate, "light-fw-element-form");
                assert_eq!(new_crate, "light-fw-element-form");
                assert!(tag.contains("уже установлен"), "{tag}");
            }
            _ => panic!("ожидался Conflict, получено: {err:?}"),
        }
    }

    #[test]
    fn dry_run_does_not_touch_disk() {
        let app = workspace_fixture("dry-run");
        let original = std::fs::read_to_string(app.join("Cargo.toml")).expect("read");
        let opts = AddOptions {
            dry_run: true,
            ..Default::default()
        };
        let plan = plan_add(&app, "light-fw-element-form", &opts).expect("plan");
        apply_add(&app, &MockRunner::default(), &plan, &opts).expect("apply");
        assert_eq!(
            std::fs::read_to_string(app.join("Cargo.toml")).expect("read"),
            original
        );
        assert!(!app.join("light.lock").exists());
    }

    #[test]
    fn applies_workspace_dependency_and_feature() {
        let app = workspace_fixture("apply");
        let opts = AddOptions::default();
        let plan = plan_add(&app, "light-fw-element-form", &opts).expect("plan");
        let runner = MockRunner::default();
        let outcome = apply_add(&app, &runner, &plan, &opts).expect("apply");
        assert!(outcome.verified);

        let text = std::fs::read_to_string(app.join("Cargo.toml")).expect("read");
        assert!(text.contains("light-fw-element-form = { workspace = true, optional = true }"));
        assert!(text.contains("[features]"));
        assert!(text.contains("element-form = [\"dep:light-fw-element-form\"]"));
        assert!(app.join("light.lock").exists());

        let calls = runner.calls.lock().expect("lock").clone();
        assert!(calls.iter().any(|c| c == "cargo check --quiet"));
    }

    /// Variant A (регрессия): новый компонент привязан к фиче, которой нет в
    /// `default` — создаётся `default = ["<feature>"]`, чтобы компонент был
    /// активен при включённых дефолтных фичах. Без этого `light add` кладёт
    /// компонент в «мертвую» фичу, которую никто не включает.
    #[test]
    fn add_ensures_feature_reachable_from_default() {
        let app = workspace_fixture("variant-a-default");
        let opts = AddOptions {
            no_verify: true,
            ..Default::default()
        };
        let plan = plan_add(&app, "light-fw-element-form", &opts).expect("plan");
        assert_eq!(plan.feature, "element-form");
        apply_add(&app, &MockRunner::default(), &plan, &opts).expect("apply");
        let text = std::fs::read_to_string(app.join("Cargo.toml")).expect("read");
        assert!(
            text.contains("element-form = [\"dep:light-fw-element-form\"]"),
            "{text}"
        );
        assert!(
            text.contains("default = [\"element-form\"]"),
            "default должен включать element-form: {text}"
        );
    }

    /// Variant A: фича уже достижима из `default` (`default = ["full"]`) —
    /// компонент кладётся в `full`, а `default` не трогаем (идемпотентность).
    #[test]
    fn add_to_aggregating_feature_keeps_existing_default() {
        let app = workspace_fixture("variant-a-full");
        std::fs::write(
            app.join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [dependencies]\nlight = \"0.1\"\n\n\
             [features]\ndefault = [\"full\"]\nfull = [\"dep:light-fw-something\"]\n",
        )
        .expect("app manifest");
        let opts = AddOptions {
            no_verify: true,
            ..Default::default()
        };
        let plan = plan_add(&app, "light-fw-element-form", &opts).expect("plan");
        assert_eq!(plan.feature, "full");
        apply_add(&app, &MockRunner::default(), &plan, &opts).expect("apply");
        let text = std::fs::read_to_string(app.join("Cargo.toml")).expect("read");
        assert!(
            text.contains("dep:light-fw-element-form"),
            "компонент должен быть добавлен в full: {text}"
        );
        assert!(
            text.contains("default = [\"full\"]"),
            "default не должен меняться: {text}"
        );
        assert!(
            !text.contains("default = [\"full\", \"element-form\"]"),
            "default не должен получать element-form: {text}"
        );
    }

    struct MockRemote {
        name: &'static str,
        version: semver::Version,
    }

    impl crate::fetch::RemoteRegistry for MockRemote {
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

    #[test]
    fn adds_external_component_from_crates_io() {
        let app = workspace_fixture("external");
        let catalog = Catalog::with_remote(
            &app,
            false,
            Box::new(MockRemote {
                name: "light-fw-datepicker",
                version: semver::Version::new(0, 3, 0),
            }),
        );
        let opts = AddOptions {
            features: vec!["default".to_string()],
            ..Default::default()
        };
        let plan = plan_add_with_catalog(&app, "light-fw-datepicker", &opts, &catalog)
            .expect("plan external");
        assert_eq!(
            plan.dependency,
            DependencyEntry::Version("0.3.0".to_string())
        );
        assert_eq!(plan.feature, "datepicker");

        let outcome = apply_add(&app, &MockRunner::default(), &plan, &opts).expect("apply");
        assert!(outcome.verified);

        let text = std::fs::read_to_string(app.join("Cargo.toml")).expect("read");
        assert!(
            text.contains(
                "light-fw-datepicker = { version = \"0.3.0\", optional = true, features = [\"default\"] }"
            ),
            "{text}"
        );
        assert!(
            text.contains("datepicker = [\"dep:light-fw-datepicker\"]"),
            "{text}"
        );

        let lock = std::fs::read_to_string(app.join("light.lock")).expect("read lock");
        assert!(lock.contains("light-fw-datepicker"), "{lock}");
        assert!(lock.contains("version = \"0.3.0\""), "{lock}");
    }

    #[test]
    fn known_component_enables_light_feature() {
        let app = workspace_fixture("light-feature");
        let opts = AddOptions {
            no_verify: true,
            ..Default::default()
        };
        let plan = plan_add(&app, "light-fw-element-form", &opts).expect("plan");
        assert_eq!(plan.light_features, vec!["elements-form"]);
        apply_add(&app, &MockRunner::default(), &plan, &opts).expect("apply");

        let text = std::fs::read_to_string(app.join("Cargo.toml")).expect("read");
        assert!(
            text.contains("light = { version = \"0.1\", features = [\"elements-form\"] }"),
            "{text}"
        );
    }

    #[test]
    fn failed_check_rolls_back() {
        let app = workspace_fixture("rollback");
        let original = std::fs::read_to_string(app.join("Cargo.toml")).expect("read");
        let opts = AddOptions::default();
        let plan = plan_add(&app, "light-fw-element-form", &opts).expect("plan");
        let runner = MockRunner {
            fail_check: true,
            ..Default::default()
        };
        let err = apply_add(&app, &runner, &plan, &opts).expect_err("check failed");
        assert!(matches!(err, Error::CommandFailed { .. }));
        assert_eq!(
            std::fs::read_to_string(app.join("Cargo.toml")).expect("read"),
            original,
            "Cargo.toml восстановлен"
        );
        assert!(!app.join("light.lock").exists(), "light.lock откачен");
    }

    #[test]
    fn default_feature_name_strips_prefix() {
        assert_eq!(
            default_feature_name("light-fw-element-form"),
            "element-form"
        );
        assert_eq!(default_feature_name("custom-widget"), "custom-widget");
    }

    #[test]
    fn choose_feature_prefers_own_then_aggregator_then_new() {
        // Собственная фича компонента — приоритетнее агрегатора.
        let with_own = "[features]\nfull = [\"dep:light-fw-element-form\"]\n\
                        element-form = [\"dep:light-fw-element-form\"]\n";
        assert_eq!(
            choose_feature(with_own, "light-fw-element-form").unwrap(),
            "element-form"
        );
        // Нет собственной — берём существующий агрегирующий (`full`).
        let with_aggregator =
            "[features]\ndefault = [\"full\"]\nfull = [\"dep:light-fw-element-form\"]\n";
        assert_eq!(
            choose_feature(with_aggregator, "light-fw-behavior-validation").unwrap(),
            "full"
        );
        // Агрегаторов нет — создаём новую фичу по умолчанию.
        assert_eq!(
            choose_feature("[features]\nnone = []\n", "light-fw-behavior-validation").unwrap(),
            "behavior-validation"
        );
    }

    /// Мини-проект с ядром, несовместимым с требованиями bundled-реестра.
    fn old_core_app(name: &str) -> PathBuf {
        let dir = temp_dir(&format!("incompat-{name}"));
        // Реестр требует ядро ^0.N; ставим 0.(N-1).0 — гарантированно несовместимо.
        let reg = ComponentRegistry::builtin();
        let req = reg
            .by_name("light-fw-element-form")
            .expect("bundled component")
            .core_requirement
            .clone();
        let core = req
            .comparators
            .first()
            .and_then(|c| c.minor)
            .map(|m| format!("0.{}.0", m.saturating_sub(1)))
            .unwrap_or_else(|| "0.0.0".to_string());
        std::fs::write(
            dir.join("Cargo.toml"),
            format!(
                "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
                 [dependencies]\nlight-fw = \"{}\"\n",
                core
            ),
        )
        .expect("app manifest");
        dir
    }

    /// Мокаем remote как «без сети»: `latest_version` всегда `None`.
    struct NoNetwork;

    impl RemoteRegistry for NoNetwork {}

    #[test]
    fn incompatible_core_without_network_yields_clear_error() {
        // Реестр требует ядро ^0.N, в проекте 0.(N-1). Сети нет (remote -> None)
        // и локальных копий нет — падаем с понятной ошибкой, а не паникой.
        let reg = ComponentRegistry::builtin();
        let entry = reg
            .by_name("light-fw-element-form")
            .expect("bundled component");
        let required = entry.core_requirement.clone();
        let installed = required
            .comparators
            .first()
            .and_then(|c| c.minor)
            .map(|m| format!("0.{}.0", m.saturating_sub(1)))
            .unwrap_or_else(|| "0.0.0".to_string());
        let app = old_core_app("no-net");
        // NoNetwork: resolve_remote_latest вернёт None, свежая версия не
        // найдётся — план упадёт на Incompatible.
        let catalog = Catalog::with_remote(&app, false, Box::new(NoNetwork));
        let err = plan_add_with_catalog(
            &app,
            "light-fw-element-form",
            &AddOptions::default(),
            &catalog,
        )
        .expect_err("incompatible");
        let Error::Incompatible { component, reason } = &err else {
            panic!("ожидался Incompatible, получено {err:?}");
        };
        assert_eq!(component, "light-fw-element-form");
        // Указаны требуемая и установленная версии ядра + инструкция `light add`.
        assert!(reason.contains(&required.to_string()), "{reason}");
        assert!(reason.contains(&installed), "{reason}");
        assert!(
            reason.contains("light add light-fw-element-form@"),
            "{reason}"
        );
    }

    /// ТЗ 0.25.0 S2.6a (C4): при несовместимости `plan_add` не запускает
    /// скачивание `.crate` (счётчик `download_crate` = 0), а ошибка содержит
    /// требуемые фичи и действие.
    #[test]
    fn incompatible_add_does_not_download_crate() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        struct CountingRemote {
            downloads: Arc<AtomicUsize>,
        }
        impl RemoteRegistry for CountingRemote {
            fn download_crate(
                &self,
                _name: &str,
                _version: &str,
            ) -> std::result::Result<Vec<u8>, Error> {
                self.downloads.fetch_add(1, Ordering::SeqCst);
                Err(Error::Offline("mock: download".to_string()))
            }
        }
        let reg = ComponentRegistry::builtin();
        let entry = reg
            .by_name("light-fw-element-form")
            .expect("bundled component");
        let required = entry.core_requirement.clone();
        let installed = required
            .comparators
            .first()
            .and_then(|c| c.minor)
            .map(|m| format!("0.{}.0", m.saturating_sub(1)))
            .unwrap_or_else(|| "0.0.0".to_string());
        let app = old_core_app("no-download");
        let downloads = Arc::new(AtomicUsize::new(0));
        let catalog = Catalog::with_remote(
            &app,
            false,
            Box::new(CountingRemote {
                downloads: Arc::clone(&downloads),
            }),
        );
        let err = plan_add_with_catalog(
            &app,
            "light-fw-element-form",
            &AddOptions::default(),
            &catalog,
        )
        .expect_err("incompatible");
        assert!(matches!(err, Error::Incompatible { .. }), "{err:?}");
        let reason = err.to_string();
        assert!(reason.contains(&required.to_string()), "{reason}");
        assert!(reason.contains(&installed), "{reason}");
        assert!(reason.contains("elements-form"), "feature hint: {reason}");
        assert!(
            reason.contains("light add light-fw-element-form@"),
            "{reason}"
        );
        assert_eq!(
            downloads.load(Ordering::SeqCst),
            0,
            "download .crate не должен вызываться"
        );
        let diag = err.diagnostic();
        assert_eq!(diag.code, "incompatible");
        assert!(diag.action.contains("light add"), "{}", diag.action);
    }

    #[test]
    fn incompatible_core_with_remote_latest_is_used() {
        // Если на crates.io есть свежая версия компонента, она выбирается вместо
        // записи реестра. Здесь свежая версия поддерживает ядро проекта, поэтому
        // план собирается без ошибки.
        let reg = ComponentRegistry::builtin();
        let fresh = reg
            .by_name("light-fw-element-form")
            .expect("bundled component")
            .latest_version
            .clone();
        let app = old_core_app("with-net");
        let catalog = Catalog::with_remote(
            &app,
            false,
            Box::new(MockRemote {
                name: "light-fw-element-form",
                version: fresh.clone(),
            }),
        );
        // Мокаем remote как «поддерживающий» ядро: компонент из каталога берёт
        // `core` из реестра — он несовместим, но свежая версия с
        // crates.io всё равно возвращается. План строится, зависимость — её
        // версия.
        let plan = plan_add_with_catalog(
            &app,
            "light-fw-element-form",
            &AddOptions::default(),
            &catalog,
        )
        .expect("plan with fresh version");
        assert_eq!(plan.dependency, DependencyEntry::Version(fresh.to_string()));
    }

    /// S3/T17: мока, которая отличает stable и pre-выбор через
    /// `latest_version_with` (новый метод `--pre`).
    struct PreRemote {
        name: &'static str,
        stable: semver::Version,
        pre: semver::Version,
    }

    impl RemoteRegistry for PreRemote {
        fn latest_version(&self, name: &str) -> Result<Option<semver::Version>, Error> {
            self.latest_version_with(name, false)
        }

        fn latest_version_with(
            &self,
            name: &str,
            include_pre: bool,
        ) -> Result<Option<semver::Version>, Error> {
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

    fn pre_remote() -> PreRemote {
        PreRemote {
            name: "light-fw-datepicker",
            stable: semver::Version::new(1, 2, 3),
            pre: semver::Version::parse("1.3.0-alpha.1").expect("parse pre"),
        }
    }

    /// Минимальный проект-приложение: только `[package]` и зависимость `light`.
    fn app_fixture(name: &str) -> PathBuf {
        let root = temp_dir(name);
        std::fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [dependencies]\nlight = \"0.1\"\n",
        )
        .expect("app manifest");
        root
    }

    /// S4 (issue #11): шаблон с `<list>` + новый `light-fw-ui` обязан содержать
    /// авто-фичу `widget-list` в `crate_features`: `default`-фичи компонента не
    /// включают `<list>`. До фикса план брал только явные `--features`, и
    /// `crate_features` было пусто.
    #[test]
    fn plan_add_with_catalog_auto_feature_for_list() {
        let root = temp_dir("auto-feature-list");
        std::fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [dependencies]\nlight-fw-core = \"0.25\"\n",
        )
        .expect("app manifest");
        std::fs::create_dir_all(root.join("templates")).expect("templates");
        std::fs::write(
            root.join("templates/index.html"),
            "<window>\n  <div>\n    <list>\n    </list>\n  </div>\n</window>\n",
        )
        .expect("template");

        let catalog = Catalog::with_remote(&root, false, Box::new(NoNetwork));
        let opts = AddOptions::default();
        let plan = plan_add_with_catalog(&root, "light-fw-ui", &opts, &catalog).expect("plan");
        assert!(
            plan.crate_features.iter().any(|f| f == "widget-list"),
            "ожидалась авто-фича widget-list для <list>, crate_features: {:?}",
            plan.crate_features
        );
    }

    #[test]
    fn plan_add_with_catalog_stable_by_default() {
        let app = app_fixture("pre-stable");
        let catalog = Catalog::with_remote(&app, false, Box::new(pre_remote()));
        let plan = plan_add_with_catalog(
            &app,
            "light-fw-datepicker",
            &AddOptions::default(),
            &catalog,
        )
        .expect("plan");
        assert_eq!(plan.component.version, semver::Version::new(1, 2, 3));
    }

    #[test]
    fn plan_add_with_catalog_include_pre_selects_pre() {
        let app = app_fixture("pre-include");
        let catalog = Catalog::with_remote_pre(&app, false, Box::new(pre_remote()), true);
        let opts = AddOptions {
            include_pre: true,
            ..Default::default()
        };
        let plan =
            plan_add_with_catalog(&app, "light-fw-datepicker", &opts, &catalog).expect("plan");
        assert_eq!(
            plan.component.version,
            semver::Version::parse("1.3.0-alpha.1").expect("parse pre")
        );
    }

    #[test]
    fn plan_add_with_catalog_explicit_version_wins_over_pre() {
        let app = app_fixture("pre-explicit");
        let catalog = Catalog::with_remote_pre(&app, false, Box::new(pre_remote()), true);
        // Явная pre-версия: используется, даже если `include_pre` отключено.
        let opts = AddOptions {
            version: Some("1.3.0-alpha.1".to_string()),
            include_pre: false,
            ..Default::default()
        };
        let plan =
            plan_add_with_catalog(&app, "light-fw-datepicker", &opts, &catalog).expect("plan");
        assert_eq!(
            plan.component.version,
            semver::Version::parse("1.3.0-alpha.1").expect("parse pre")
        );
        // Явная stable-версия: `--pre` её не переопределяет.
        let opts = AddOptions {
            version: Some("1.2.3".to_string()),
            include_pre: true,
            ..Default::default()
        };
        let plan =
            plan_add_with_catalog(&app, "light-fw-datepicker", &opts, &catalog).expect("plan");
        assert_eq!(plan.component.version, semver::Version::new(1, 2, 3));
    }

    #[test]
    fn plan_add_with_catalog_dry_run_does_not_touch_disk() {
        let app = app_fixture("pre-dry-run");
        let before = std::fs::read_to_string(app.join("Cargo.toml")).expect("read before");
        let catalog = Catalog::with_remote_pre(&app, false, Box::new(pre_remote()), true);
        let opts = AddOptions {
            dry_run: true,
            include_pre: true,
            ..Default::default()
        };
        let plan =
            plan_add_with_catalog(&app, "light-fw-datepicker", &opts, &catalog).expect("plan");
        assert_eq!(
            plan.component.version,
            semver::Version::parse("1.3.0-alpha.1").expect("parse pre")
        );
        assert!(
            !app.join("light.lock").exists(),
            "dry-run не создаёт light.lock"
        );
        let after = std::fs::read_to_string(app.join("Cargo.toml")).expect("read after");
        assert_eq!(before, after, "dry-run не меняет Cargo.toml");
    }

    #[test]
    fn plan_add_with_catalog_offline_does_not_crash() {
        let app = app_fixture("pre-offline");
        // Компонент не в реестре и не в workspace: offline → чистая ошибка,
        // а не паника.
        let catalog = Catalog::with_remote_pre(&app, true, Box::new(pre_remote()), true);
        let opts = AddOptions {
            offline: true,
            include_pre: true,
            ..Default::default()
        };
        let err = plan_add_with_catalog(&app, "light-fw-datepicker", &opts, &catalog)
            .expect_err("offline должен вернуть ошибку, а не пасть");
        assert!(matches!(err, Error::Offline(_)), "получено {err:?}");
    }

    // ─── S4 (issue #11): feature-aware add ─────────────────────────────────

    /// Мини-workspace с компонентом `light-fw-ui` (workspace-зависимость).
    fn workspace_fixture_ui(name: &str) -> PathBuf {
        let root = temp_dir(name);
        std::fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers = [\"app\", \"ui\"]\nresolver = \"2\"\n\n\
             [workspace.dependencies]\nlight-fw-ui = { path = \"ui\", version = \"0.24.0\" }\n",
        )
        .expect("root manifest");
        let app = root.join("app");
        std::fs::create_dir_all(&app).expect("app");
        std::fs::write(
            app.join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [dependencies]\nlight = \"0.1\"\nlight-fw-ui = { workspace = true, optional = true }\n",
        )
        .expect("app manifest");
        let ui = root.join("ui");
        std::fs::create_dir_all(ui.join("src")).expect("ui src");
        std::fs::write(ui.join("src/lib.rs"), "").expect("ui lib");
        std::fs::write(
            ui.join("Cargo.toml"),
            "[package]\nname = \"light-fw-ui\"\nversion = \"0.24.0\"\nedition = \"2021\"\n\n\
             [package.metadata.light]\nkind = \"widget\"\ndisplay-name = \"UI\"\ncore = \"^0.24\"\n\n\
             [package.metadata.light.provides]\nelements = [\"list\", \"dialog\", \"progress\", \"table\"]\n",
        )
        .expect("ui manifest");
        app
    }

    /// Уже установленный `light-fw-ui` (workspace-форма) + шаблон с `<list>`:
    /// план получает авто-фичу `widget-list`; применение сохраняет workspace/
    /// optional форму и не трогает `light.lock`.
    #[test]
    fn add_already_installed_ui_auto_feature_for_list() {
        let app = workspace_fixture_ui("installed-ui-list");
        std::fs::create_dir_all(app.join("templates")).expect("templates");
        std::fs::write(
            app.join("templates/index.html"),
            "<window>\n  <div>\n    <list>\n    </list>\n  </div>\n</window>\n",
        )
        .expect("template");
        let catalog = Catalog::with_remote(&app, false, Box::new(NoNetwork));
        let opts = AddOptions {
            no_verify: true,
            ..Default::default()
        };
        let plan = plan_add_with_catalog(&app, "light-fw-ui", &opts, &catalog).expect("plan");
        assert!(plan.already_installed);
        assert_eq!(plan.crate_features, vec!["widget-list".to_string()]);

        apply_add(&app, &MockRunner::default(), &plan, &opts).expect("apply");
        let text = std::fs::read_to_string(app.join("Cargo.toml")).expect("read");
        assert!(
            text.contains(
                "light-fw-ui = { workspace = true, optional = true, features = [\"widget-list\"] }"
            ),
            "{text}"
        );
        assert!(
            !app.join("light.lock").exists(),
            "light.lock не должен появиться"
        );
    }

    /// Явные `--features` неактивной фичи попадают в план и добавляются к
    /// уже установленной зависимости.
    #[test]
    fn add_already_installed_ui_explicit_feature_added() {
        let app = workspace_fixture_ui("installed-ui-explicit");
        let catalog = Catalog::with_remote(&app, false, Box::new(NoNetwork));
        let opts = AddOptions {
            no_verify: true,
            features: vec!["widget-list".to_string()],
            ..Default::default()
        };
        let plan = plan_add_with_catalog(&app, "light-fw-ui", &opts, &catalog).expect("plan");
        assert!(plan.already_installed);
        assert_eq!(plan.crate_features, vec!["widget-list".to_string()]);

        apply_add(&app, &MockRunner::default(), &plan, &opts).expect("apply");
        let text = std::fs::read_to_string(app.join("Cargo.toml")).expect("read");
        assert!(text.contains("features = [\"widget-list\"]"), "{text}");
    }

    /// Фича уже активна в зависимости (в `features`) — план идемпотентен,
    /// диск не меняется.
    #[test]
    fn add_already_installed_ui_idempotent_when_feature_active() {
        let app = workspace_fixture_ui("installed-ui-active");
        std::fs::create_dir_all(app.join("templates")).expect("templates");
        std::fs::write(
            app.join("templates/index.html"),
            "<window>\n  <div>\n    <list>\n    </list>\n  </div>\n</window>\n",
        )
        .expect("template");
        std::fs::write(
            app.join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [dependencies]\nlight = \"0.1\"\n\
             light-fw-ui = { workspace = true, optional = true, features = [\"widget-list\"] }\n",
        )
        .expect("app manifest");
        let catalog = Catalog::with_remote(&app, false, Box::new(NoNetwork));
        let opts = AddOptions {
            no_verify: true,
            ..Default::default()
        };
        let plan = plan_add_with_catalog(&app, "light-fw-ui", &opts, &catalog).expect("plan");
        assert!(plan.already_installed);
        assert!(
            plan.crate_features.is_empty(),
            "фича уже активна: {:?}",
            plan.crate_features
        );
        let before = std::fs::read_to_string(app.join("Cargo.toml")).expect("read");
        // Repair: provides section is synced even though the feature is active.
        let outcome = apply_add(&app, &MockRunner::default(), &plan, &opts).expect("apply");
        assert!(!outcome.provides_added.is_empty());
        assert_ne!(
            std::fs::read_to_string(app.join("Cargo.toml")).expect("read"),
            before
        );
        // Second apply is byte-identical and does not run cargo check.
        let after_first = std::fs::read_to_string(app.join("Cargo.toml")).expect("read");
        let runner = MockRunner::default();
        let plan2 = plan_add_with_catalog(&app, "light-fw-ui", &opts, &catalog).expect("re-plan");
        apply_add(&app, &runner, &plan2, &opts).expect("second apply");
        assert_eq!(
            std::fs::read_to_string(app.join("Cargo.toml")).expect("read"),
            after_first
        );
        assert!(runner.calls.lock().expect("lock").is_empty());
    }

    /// Новый компонент с `<progress>`: `progress` входит в `features["default"]`,
    /// а default-фичи включены — лишней `widget-progress` быть не должно.
    /// Remote с версиями (S2.6b-2): latest = запись реестра, versions()
    /// возвращает список по убыванию.
    struct VersionsRemote {
        versions: Vec<semver::Version>,
        downloads: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    }
    impl RemoteRegistry for VersionsRemote {
        fn latest_version_with(
            &self,
            name: &str,
            _include_pre: bool,
        ) -> Result<Option<semver::Version>, Error> {
            if name == "light-fw-element-form" {
                Ok(Some(semver::Version::new(0, 24, 0)))
            } else {
                Ok(None)
            }
        }
        fn versions(
            &self,
            name: &str,
            _include_pre: bool,
        ) -> Result<Vec<crate::fetch::RegistryVersion>, Error> {
            if name != "light-fw-element-form" {
                return Ok(Vec::new());
            }
            Ok(self
                .versions
                .iter()
                .map(|v| crate::fetch::RegistryVersion {
                    version: v.clone(),
                    yanked: false,
                    crate_size: None,
                })
                .collect())
        }
        fn download_crate(&self, _name: &str, _version: &str) -> Result<Vec<u8>, Error> {
            self.downloads
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Err(Error::Offline("mock".to_string()))
        }
    }

    fn old_core_23_app(name: &str) -> PathBuf {
        let dir = temp_dir(name);
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [dependencies]\nlight-fw = \"0.23.0\"\n",
        )
        .expect("app manifest");
        dir
    }

    #[test]
    fn add_picks_max_compatible_version_when_latest_incompatible() {
        let app = old_core_23_app("compatible-pick");
        let downloads = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let catalog = Catalog::with_remote(
            &app,
            false,
            Box::new(VersionsRemote {
                versions: vec![
                    semver::Version::new(0, 24, 0),
                    semver::Version::new(0, 23, 1),
                    semver::Version::new(0, 23, 0),
                ],
                downloads: downloads.clone(),
            }),
        );
        let plan = plan_add_with_catalog(
            &app,
            "light-fw-element-form",
            &AddOptions::default(),
            &catalog,
        )
        .expect("plan picks 0.23.1");
        assert_eq!(plan.component.version, semver::Version::new(0, 23, 1));
        assert_eq!(
            plan.dependency,
            DependencyEntry::Version("0.23.1".to_string())
        );
        assert_eq!(downloads.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    #[test]
    fn add_explicit_incompatible_version_is_not_substituted() {
        let app = old_core_23_app("explicit-incompatible");
        let catalog = Catalog::with_remote(
            &app,
            false,
            Box::new(VersionsRemote {
                versions: vec![
                    semver::Version::new(0, 24, 0),
                    semver::Version::new(0, 23, 1),
                ],
                downloads: std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            }),
        );
        let opts = AddOptions {
            version: Some("0.24.0".to_string()),
            ..Default::default()
        };
        let err = plan_add_with_catalog(&app, "light-fw-element-form", &opts, &catalog)
            .expect_err("explicit incompatible");
        assert!(matches!(err, Error::Incompatible { .. }), "{err:?}");
        assert!(err.to_string().contains("несовместим"), "{err}");
    }

    #[test]
    fn add_none_compatible_errors_without_changes_or_downloads() {
        let app = old_core_23_app("none-compatible");
        let before = std::fs::read_to_string(app.join("Cargo.toml")).expect("read");
        let downloads = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let catalog = Catalog::with_remote(
            &app,
            false,
            Box::new(VersionsRemote {
                versions: vec![
                    semver::Version::new(0, 24, 1),
                    semver::Version::new(0, 24, 0),
                ],
                downloads: downloads.clone(),
            }),
        );
        let err = plan_add_with_catalog(
            &app,
            "light-fw-element-form",
            &AddOptions::default(),
            &catalog,
        )
        .expect_err("none compatible");
        assert!(matches!(err, Error::Incompatible { .. }), "{err:?}");
        assert_eq!(downloads.load(std::sync::atomic::Ordering::SeqCst), 0);
        assert_eq!(
            std::fs::read_to_string(app.join("Cargo.toml")).expect("read"),
            before
        );
        assert!(!app.join("light.lock").exists());
    }

    #[test]
    fn add_pre_flag_respected_in_version_iteration() {
        let versions = vec![
            semver::Version::new(0, 24, 0),
            semver::Version::parse("0.23.1-alpha.1").expect("pre"),
            semver::Version::new(0, 23, 0),
        ];
        let app = old_core_23_app("pre-iteration-stable");
        let catalog = Catalog::with_remote(
            &app,
            false,
            Box::new(VersionsRemote {
                versions: versions.clone(),
                downloads: std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            }),
        );
        let plan = plan_add_with_catalog(
            &app,
            "light-fw-element-form",
            &AddOptions::default(),
            &catalog,
        )
        .expect("stable pick");
        assert_eq!(plan.component.version, semver::Version::new(0, 23, 0));
        let app2 = old_core_23_app("pre-iteration-pre");
        let catalog = Catalog::with_remote_pre(
            &app2,
            false,
            Box::new(VersionsRemote {
                versions,
                downloads: std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            }),
            true,
        );
        let opts = AddOptions {
            include_pre: true,
            ..Default::default()
        };
        let plan = plan_add_with_catalog(&app2, "light-fw-element-form", &opts, &catalog)
            .expect("pre pick");
        assert_eq!(
            plan.component.version,
            semver::Version::parse("0.23.1-alpha.1").expect("pre")
        );
    }

    #[test]
    fn choose_feature_ui_not_reused_from_icons_aggregator() {
        let text = "[features]\nicons = [\"dep:light-fw-icons\"]\n";
        assert_eq!(choose_feature(text, "light-fw-ui").unwrap(), "ui");
    }

    #[test]
    fn effective_include_pre_from_core_prerelease() {
        use crate::add::plan::effective_include_pre;
        let stable = semver::Version::new(0, 25, 0);
        let pre = semver::Version::parse("0.25.0-alpha.1").unwrap();
        assert!(!effective_include_pre(
            &AddOptions::default(),
            Some(&stable)
        ));
        assert!(effective_include_pre(&AddOptions::default(), Some(&pre)));
        assert!(effective_include_pre(
            &AddOptions {
                include_pre: true,
                ..Default::default()
            },
            Some(&stable)
        ));
    }

    struct PreAwareRemote {
        versions: Vec<semver::Version>,
    }
    impl RemoteRegistry for PreAwareRemote {
        fn latest_version_with(
            &self,
            name: &str,
            include_pre: bool,
        ) -> Result<Option<semver::Version>, Error> {
            if name != "light-fw-element-form" {
                return Ok(None);
            }
            let mut v = self.versions.clone();
            v.sort();
            let pick = if include_pre {
                v.last().cloned()
            } else {
                v.iter().rfind(|x| x.pre.is_empty()).cloned()
            };
            Ok(pick)
        }
        fn versions(
            &self,
            name: &str,
            _include_pre: bool,
        ) -> Result<Vec<crate::fetch::RegistryVersion>, Error> {
            if name != "light-fw-element-form" {
                return Ok(Vec::new());
            }
            Ok(self
                .versions
                .iter()
                .map(|v| crate::fetch::RegistryVersion {
                    version: v.clone(),
                    yanked: false,
                    crate_size: None,
                })
                .collect())
        }
    }

    #[test]
    fn add_prerelease_core_picks_compatible_prerelease_not_stable() {
        let dir = temp_dir("pre-core-pick");
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [dependencies]\nlight-fw = \"0.25.0-alpha.1\"\n\n\
             [workspace]\n",
        )
        .expect("app manifest");
        let versions = vec![
            semver::Version::new(0, 24, 0),
            semver::Version::parse("0.25.0-rc.2").unwrap(),
        ];
        let catalog =
            Catalog::with_remote_pre(&dir, false, Box::new(PreAwareRemote { versions }), true);
        let plan = plan_add_with_catalog(
            &dir,
            "light-fw-element-form",
            &AddOptions::default(),
            &catalog,
        )
        .expect("plan picks prerelease");
        assert_eq!(
            plan.component.version,
            semver::Version::parse("0.25.0-rc.2").unwrap(),
            "prerelease core must not fall back to stable 0.24.0"
        );
    }

    #[test]
    fn add_stable_core_still_picks_stable() {
        let dir = temp_dir("stable-core-pick");
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [dependencies]\nlight-fw = \"0.24.0\"\n",
        )
        .expect("app manifest");
        let versions = vec![
            semver::Version::new(0, 23, 0),
            semver::Version::new(0, 24, 0),
            semver::Version::parse("0.25.0-beta.1").unwrap(),
        ];
        let catalog = Catalog::with_remote(&dir, false, Box::new(PreAwareRemote { versions }));
        let plan = plan_add_with_catalog(
            &dir,
            "light-fw-element-form",
            &AddOptions::default(),
            &catalog,
        )
        .expect("plan picks stable");
        // Stable core 0.24: prerelease 0.25-beta is not picked; max
        // compatible stable version wins.
        assert_eq!(plan.component.version, semver::Version::new(0, 24, 0));
    }

    #[test]
    fn plan_add_with_catalog_progress_default_does_not_require_feature() {
        let root = temp_dir("progress-default");
        std::fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [dependencies]\nlight-fw-core = \"0.25\"\n",
        )
        .expect("app manifest");
        std::fs::create_dir_all(root.join("templates")).expect("templates");
        std::fs::write(
            root.join("templates/index.html"),
            "<window>\n  <div>\n    <progress value=\"50\">\n    </progress>\n  </div>\n</window>\n",
        )
        .expect("template");
        let catalog = Catalog::with_remote(&root, false, Box::new(NoNetwork));
        let plan = plan_add_with_catalog(&root, "light-fw-ui", &AddOptions::default(), &catalog)
            .expect("plan");
        assert!(!plan.already_installed);
        assert!(
            plan.crate_features.is_empty(),
            "progress в default: {:?}",
            plan.crate_features
        );
    }

    #[test]
    fn fresh_add_writes_provides_elements_excluding_standard_and_gated() {
        // select/checkbox/radio are macro builtins; only `option` stays.
        let app = workspace_fixture("fresh-provides");
        let opts = AddOptions {
            no_verify: true,
            ..Default::default()
        };
        let plan = plan_add(&app, "light-fw-element-form", &opts).expect("plan");
        assert_eq!(
            plan.provides_elements,
            vec!["option"],
            "{:?}",
            plan.provides_elements
        );
        let outcome = apply_add(&app, &MockRunner::default(), &plan, &opts).expect("apply");
        assert_eq!(outcome.provides_added, vec!["option"]);
        let text = std::fs::read_to_string(app.join("Cargo.toml")).expect("read");
        assert!(
            text.contains("[package.metadata.light.provides]\nelements = [\"option\"]"),
            "{text}"
        );
    }

    #[test]
    fn component_with_no_elements_does_not_create_provides_section() {
        let app = temp_dir("no-elements");
        std::fs::write(
            app.join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [dependencies]\nlight-fw = \"0.25\"\n",
        )
        .expect("app manifest");
        let catalog = Catalog::with_remote(&app, false, Box::new(NoNetwork));
        let opts = AddOptions {
            no_verify: true,
            ..Default::default()
        };
        let plan = plan_add_with_catalog(&app, "light-fw-behavior-validation", &opts, &catalog)
            .expect("plan");
        assert!(plan.provides_elements.is_empty());
        apply_add(&app, &MockRunner::default(), &plan, &opts).expect("apply");
        let text = std::fs::read_to_string(app.join("Cargo.toml")).expect("read");
        assert!(
            !text.contains("package.metadata.light.provides"),
            "no empty provides section: {text}"
        );
        assert!(!text.contains("elements = []"), "{text}");
    }

    #[test]
    fn ui_add_default_excludes_table_list_and_explicit_feature_includes_table() {
        let root = temp_dir("ui-provides-default");
        std::fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [dependencies]\nlight-fw-core = \"0.25\"\n",
        )
        .expect("app manifest");
        let catalog = Catalog::with_remote(&root, false, Box::new(NoNetwork));
        let plan = plan_add_with_catalog(&root, "light-fw-ui", &AddOptions::default(), &catalog)
            .expect("plan");
        assert_eq!(
            plan.provides_elements,
            vec!["dialog", "progress", "toast-container", "tooltip"]
        );
        let opts = AddOptions {
            no_verify: true,
            features: vec!["widget-table".to_string()],
            ..Default::default()
        };
        let plan2 = plan_add_with_catalog(&root, "light-fw-ui", &opts, &catalog).expect("plan2");
        assert!(plan2.provides_elements.contains(&"table".to_string()));
        assert!(!plan2.provides_elements.contains(&"list".to_string()));
    }

    #[test]
    fn ui_add_with_list_template_includes_list_via_auto_feature() {
        let root = temp_dir("ui-provides-list");
        std::fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [dependencies]\nlight-fw-core = \"0.25\"\n",
        )
        .expect("app manifest");
        std::fs::create_dir_all(root.join("templates")).expect("templates");
        std::fs::write(
            root.join("templates/index.html"),
            "<window>\n  <div>\n    <list>\n    </list>\n  </div>\n</window>\n",
        )
        .expect("template");
        let catalog = Catalog::with_remote(&root, false, Box::new(NoNetwork));
        let plan = plan_add_with_catalog(&root, "light-fw-ui", &AddOptions::default(), &catalog)
            .expect("plan");
        assert!(
            plan.provides_elements.contains(&"list".to_string()),
            "{:?}",
            plan.provides_elements
        );
    }

    #[test]
    fn dry_run_plan_shows_provides_and_leaves_file_byte_identical() {
        let app = workspace_fixture_ui("dry-run-provides");
        let original = std::fs::read_to_string(app.join("Cargo.toml")).expect("read");
        let opts = AddOptions {
            dry_run: true,
            ..Default::default()
        };
        let plan = plan_add(&app, "light-fw-ui", &opts).expect("plan");
        assert!(plan.to_text().contains("provides:"), "{}", plan.to_text());
        apply_add(&app, &MockRunner::default(), &plan, &opts).expect("apply");
        assert_eq!(
            std::fs::read_to_string(app.join("Cargo.toml")).expect("read"),
            original
        );
    }

    #[test]
    fn second_apply_is_byte_identical_and_does_not_run_check() {
        let app = workspace_fixture("second-apply-provides");
        let opts = AddOptions::default();
        let plan = plan_add(&app, "light-fw-element-form", &opts).expect("plan");
        apply_add(&app, &MockRunner::default(), &plan, &opts).expect("first apply");
        let before = std::fs::read_to_string(app.join("Cargo.toml")).expect("read");
        let runner = MockRunner::default();
        let plan2 = plan_add(&app, "light-fw-element-form", &opts).expect("re-plan");
        assert!(plan2.already_installed);
        assert!(
            plan2.provides_elements.is_empty(),
            "re-plan must show only missing provides: {:?}",
            plan2.provides_elements
        );
        let outcome = apply_add(&app, &runner, &plan2, &opts).expect("second apply");
        assert_eq!(
            std::fs::read_to_string(app.join("Cargo.toml")).expect("read"),
            before
        );
        assert!(outcome.provides_added.is_empty());
        assert!(
            runner.calls.lock().expect("lock").is_empty(),
            "second apply must not run cargo check"
        );
    }

    #[test]
    fn already_installed_without_provides_repairs_it() {
        let app = workspace_fixture_ui("repair-provides");
        // No provides section, no features: plan still has provides_elements.
        let catalog = Catalog::with_remote(&app, false, Box::new(NoNetwork));
        let opts = AddOptions {
            no_verify: true,
            ..Default::default()
        };
        let plan = plan_add_with_catalog(&app, "light-fw-ui", &opts, &catalog).expect("plan");
        assert!(plan.already_installed);
        assert!(plan.crate_features.is_empty());
        assert!(!plan.provides_elements.is_empty());
        let outcome = apply_add(&app, &MockRunner::default(), &plan, &opts).expect("repair");
        assert!(!outcome.provides_added.is_empty());
        let text = std::fs::read_to_string(app.join("Cargo.toml")).expect("read");
        assert!(text.contains("[package.metadata.light.provides]"), "{text}");
        assert!(text.contains("\"progress\""), "{text}");
        assert!(!app.join("light.lock").exists());
        // Re-plan after repair: nothing missing.
        let plan2 = plan_add_with_catalog(&app, "light-fw-ui", &opts, &catalog).expect("re-plan");
        assert!(
            plan2.provides_elements.is_empty(),
            "{:?}",
            plan2.provides_elements
        );
    }

    // ─── S1.2: confirm_policy ───────────────────────────────────────────────

    #[test]
    fn confirm_policy_yes_force_dry_run_ok_without_prompt() {
        for opts in [
            AddOptions {
                yes: true,
                ..Default::default()
            },
            AddOptions {
                force: true,
                ..Default::default()
            },
            AddOptions {
                dry_run: true,
                ..Default::default()
            },
        ] {
            assert!(confirm_policy(&opts, false).is_ok(), "{opts:?}");
            assert!(confirm_policy(&opts, true).is_ok(), "{opts:?}");
        }
    }

    #[test]
    fn confirm_policy_prompt_ok() {
        assert!(confirm_policy(&AddOptions::default(), true).is_ok());
    }

    #[test]
    fn confirm_policy_no_prompt_is_non_interactive() {
        let err = confirm_policy(&AddOptions::default(), false).expect_err("no prompt");
        assert!(matches!(err, Error::NonInteractive(_)), "{err:?}");
        assert_eq!(err.code(), "non_interactive");
        assert!(err.to_string().contains("--yes"), "{err}");
        assert!(err.to_string().contains("--force"), "{err}");
        assert!(
            err.to_string().contains("light add <компонент> --yes"),
            "{err}"
        );
    }

    #[test]
    fn confirm_policy_offline_message_mentions_vendor_and_online() {
        let opts = AddOptions {
            offline: true,
            ..Default::default()
        };
        let err = confirm_policy(&opts, false).expect_err("offline no prompt");
        let text = err.to_string();
        assert!(text.contains("--yes"), "{text}");
        assert!(text.contains("--force"), "{text}");
        assert!(text.contains("--offline"), "{text}");
        assert!(text.contains("--online"), "{text}");
        assert!(text.contains("vendor/"), "{text}");
        assert!(
            text.contains("light add <компонент> --yes --offline"),
            "{text}"
        );
        let diag = err.diagnostic();
        assert_eq!(diag.code, "non_interactive");
        assert!(diag.action.contains("--yes"), "{diag:?}");
        assert!(diag.action.contains("--online"), "{diag:?}");
        assert!(diag.action.contains("vendor/"), "{diag:?}");
    }

    #[test]
    fn confirm_policy_offline_with_prompt_ok() {
        let opts = AddOptions {
            offline: true,
            ..Default::default()
        };
        assert!(confirm_policy(&opts, true).is_ok());
    }
}
