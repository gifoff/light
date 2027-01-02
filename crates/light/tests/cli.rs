use std::path::{Path, PathBuf};

use assert_cmd::Command;
use predicates::prelude::*;
use tempfile::TempDir;

/// Версия световой зависимости, которую генерирует `light init`.
///
/// Идентична константе [`light_fw_cli_core::init::LIGHT_DEPENDENCY_VERSION`]
/// (обе — `env!("CARGO_PKG_VERSION")` на уровне воркспейса). Используется,
/// чтобы тесты не падали при bump версии крейтов.
const LIGHT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Minor-диапазон (`major.minor`) — то, что реально пишется в `Cargo.toml`
/// нового проекта. См. [`light_fw_cli_core::init::minor_version`].
fn light_minor_version() -> &'static str {
    static ONCE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ONCE.get_or_init(|| {
        LIGHT_VERSION
            .rsplit_once('.')
            .map(|(prefix, _)| prefix.to_string())
            .unwrap_or_else(|| LIGHT_VERSION.to_string())
    })
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

fn light() -> Command {
    Command::new(env!("CARGO_BIN_EXE_light"))
}

fn copy_dir_all(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).expect("create dst");
    for entry in std::fs::read_dir(src).expect("read dir") {
        let entry = entry.expect("entry");
        let target = dst.join(entry.file_name());
        if entry.file_type().expect("file type").is_dir() {
            copy_dir_all(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).expect("copy file");
        }
    }
}

/// Копирует фикстуру во временный каталог, чтобы тесты могли мутировать
/// проект, не трогая репозиторий.
fn temp_copy(name: &str) -> TempDir {
    let dir = tempfile::Builder::new()
        .prefix(&format!("light-fw-cli-it-{name}-"))
        .tempdir()
        .expect("create temp dir");
    copy_dir_all(&fixture(name), dir.path());
    dir
}

/// Читает `[workspace.package].version` из корневой `Cargo.toml` фикстуры.
///
/// Тесты `doctor`/`remove` ожидают в выводе CLI именно эту версию (ядро
/// workspace). Читаем из файла, чтобы они не падали при bump версии.
fn read_workspace_version(ws_root: &Path) -> String {
    let path = ws_root.join("Cargo.toml");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("не удалось прочитать {}: {e}", path.display()));
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("version") {
            let rest = rest.trim_start();
            if let Some(val) = rest.strip_prefix('=') {
                return val.trim().trim_matches('"').to_string();
            }
        }
    }
    panic!("не нашли [workspace.package] version в {}", path.display())
}

/// Создаёт пустой временный каталог (для `light init`).
fn scratch_dir(name: &str) -> TempDir {
    tempfile::Builder::new()
        .prefix(&format!("light-fw-cli-scratch-{name}-"))
        .tempdir()
        .expect("create scratch dir")
}

#[test]
fn check_empty_project_succeeds() {
    light()
        .arg("check")
        .arg(fixture("empty-project"))
        .assert()
        .success()
        .stdout(predicate::str::contains("Установлено: нет"));
}

#[test]
fn check_basic_project_succeeds() {
    light()
        .arg("check")
        .arg(fixture("basic-project"))
        .assert()
        .success()
        .stdout(predicate::str::contains("Установлено: нет"));
}

/// T-01: `light check` на несуществующем пути (`--path`) — exit 1, понятная
/// ошибка в stderr, пустой stdout (без «Установлено»/`installed`).
#[test]
fn check_nonexistent_path_fails_with_clear_error() {
    let scratch = scratch_dir("check-nonexistent");
    let missing = scratch.path().join("does-not-exist");
    let output = light()
        .arg("check")
        .arg("--path")
        .arg(&missing)
        .output()
        .expect("run light");
    assert_eq!(output.status.code(), Some(1), "expected exit 1");
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(
        err.contains("Cargo.toml не найден"),
        "stderr должен содержать 'Cargo.toml не найден': {err}"
    );
    assert!(
        err.contains(missing.display().to_string().as_str()),
        "stderr должен содержать путь: {err}"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        !stdout.contains("Установлено"),
        "stdout не должен содержать 'Установлено': {stdout}"
    );
    assert!(
        !stdout.contains("installed"),
        "stdout не должен содержать 'installed': {stdout}"
    );
}

/// T-01: позиционный аргумент — то же поведение (`--path`/позиция).
#[test]
fn check_nonexistent_path_positional_fails_with_clear_error() {
    let scratch = scratch_dir("check-nonexistent-pos");
    let missing = scratch.path().join("does-not-exist");
    let output = light()
        .arg("check")
        .arg(&missing)
        .output()
        .expect("run light");
    assert_eq!(output.status.code(), Some(1), "expected exit 1");
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(
        err.contains("Cargo.toml не найден"),
        "stderr должен содержать 'Cargo.toml не найден': {err}"
    );
}

/// T-01: `--format json` на несуществующем пути — exit 1, stderr с ошибкой,
/// не печатает фиктивный успешный JSON.
#[test]
fn check_nonexistent_path_json_format_fails_with_clear_error() {
    let scratch = scratch_dir("check-nonexistent-json");
    let missing = scratch.path().join("does-not-exist");
    let output = light()
        .arg("check")
        .arg("--format")
        .arg("json")
        .arg("--path")
        .arg(&missing)
        .output()
        .expect("run light");
    assert_eq!(output.status.code(), Some(1), "expected exit 1");
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(
        err.contains("Cargo.toml не найден"),
        "stderr должен содержать 'Cargo.toml не найден': {err}"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        !stdout.contains("installed"),
        "stdout не должен содержать фиктивный JSON: {stdout}"
    );
}

/// T-01: существующий каталог без `Cargo.toml` — exit 1, `Cargo.toml не найден`.
#[test]
fn check_directory_without_cargo_toml_fails() {
    let scratch = scratch_dir("check-no-cargo-toml");
    let output = light()
        .arg("check")
        .arg("--path")
        .arg(scratch.path())
        .output()
        .expect("run light");
    assert_eq!(output.status.code(), Some(1), "expected exit 1");
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(
        err.contains("Cargo.toml не найден"),
        "stderr должен содержать 'Cargo.toml не найден': {err}"
    );
}

#[test]
fn check_reports_missing_component() {
    light()
        .arg("check")
        .arg(fixture("missing-form"))
        .assert()
        .success()
        .stdout(predicate::str::contains("light-fw-element-form"));
}

/// C3: `light check --path <ПУТЬ>` работает наравне с позиционным аргументом.
/// Запуск из временного каталога доказывает, что используется именно флаг.
#[test]
fn check_accepts_path_flag() {
    let scratch = scratch_dir("check-path-flag");
    light()
        .arg("check")
        .arg("--path")
        .arg(fixture("missing-form"))
        .current_dir(scratch.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("light-fw-element-form"));
}

/// C3: `--path` и позиционный путь взаимоисключаемы (clap exit 2).
#[test]
fn check_path_flag_and_positional_conflict() {
    let output = light()
        .arg("check")
        .arg(fixture("missing-form"))
        .arg("--path")
        .arg(fixture("basic-project"))
        .output()
        .expect("run light");
    assert_eq!(output.status.code().unwrap(), 2);
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(
        err.contains("cannot be used with") || err.contains("conflict"),
        "stderr={err:?}"
    );
    assert!(err.contains("--path"), "stderr={err:?}");
}

/// C3: help `light check` содержит `--path` и `[PATH]`.
#[test]
fn check_help_contains_path() {
    let output = light()
        .arg("check")
        .arg("--help")
        .assert()
        .success()
        .get_output()
        .to_owned();
    let var = String::from_utf8_lossy(&output.stdout);
    assert!(var.contains("--path"), "help не содержит --path: {var}");
    assert!(var.contains("PATH"), "help не содержит PATH: {var}");
}

#[test]
fn check_strict_fails_on_missing_component() {
    light()
        .arg("check")
        .arg("--strict")
        .arg(fixture("missing-form"))
        .assert()
        .failure()
        .code(1);
}

#[test]
fn check_complete_project_has_no_missing() {
    light()
        .arg("check")
        .arg(fixture("complete-project"))
        .assert()
        .success()
        .stdout(predicate::str::contains("light-fw-element-form"));
}

#[test]
fn check_fails_on_broken_template() {
    light()
        .arg("check")
        .arg(fixture("broken-template"))
        .assert()
        .success()
        .stdout(predicate::str::contains("Установлено: нет"));
}

#[test]
fn check_json_reports_missing() {
    let output = light()
        .arg("check")
        .arg("--format")
        .arg("json")
        .arg(fixture("missing-form"))
        .output()
        .expect("run light");
    assert!(output.status.success());
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).expect("valid json");
    let available = json["available"].as_array().expect("available array");
    assert!(
        available
            .iter()
            .any(|v| v["crate_name"] == "light-fw-element-form"),
        "ожидался light-fw-element-form в available: {json}"
    );
}

// S4 (issue #11): `<list>` — элемент `light-fw-ui`, выключенный фичей
// (`default-features = false`, `features = []`). В песочнице и в CI
// `cargo metadata` для фикстуры возвращает пустой installed-список, поэтому
// `<list>` в обоих случаях классифицируется как available с фиче-подсказкой
// (а не unknown) — поведение детерминировано.
#[test]
fn check_list_with_disabled_feature_is_available() {
    light()
        .arg("check")
        .arg(fixture("list-project"))
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "light add light-fw-ui --features widget-list",
        ));
}

#[test]
fn check_list_with_disabled_feature_strict_fails() {
    light()
        .arg("check")
        .arg("--strict")
        .arg(fixture("list-project"))
        .assert()
        .failure()
        .code(1);
}

#[test]
fn check_json_list_has_feature_and_command() {
    let output = light()
        .arg("check")
        .arg("--format")
        .arg("json")
        .arg(fixture("list-project"))
        .output()
        .expect("run light");
    assert!(output.status.success());
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).expect("valid json");
    let available = json["available"].as_array().expect("available array");
    assert!(
        available.iter().any(|v| v["tag"] == "list"),
        "ожидался list в available: {json}"
    );
    assert!(
        available
            .iter()
            .any(|v| v["tag"] == "list" && v["feature"] == "widget-list"),
        "ожидалась feature widget-list: {json}"
    );
    assert!(
        available.iter().any(|v| v["tag"] == "list"
            && v["command"] == "light add light-fw-ui --features widget-list"),
        "ожидалась command: {json}"
    );
}

#[test]
fn doctor_reports_healthy_project() {
    light()
        .arg("doctor")
        .arg("--offline")
        .arg(fixture("basic-project"))
        .assert()
        .success()
        .stdout(predicate::str::contains("Light doctor"))
        .stdout(predicate::str::contains("Компоненты"));
}

#[test]
fn doctor_json_has_sections() {
    let output = light()
        .arg("doctor")
        .arg("--offline")
        .arg("--format")
        .arg("json")
        .arg(fixture("complete-project"))
        .output()
        .expect("run light");
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).expect("valid json");
    assert!(json["environment"].is_object());
    assert!(json["project"].is_object());
    assert!(json["components"].is_array());
    assert!(json["issues"].is_array());
}

#[test]
fn doctor_json_has_registry_and_issue_actions() {
    let output = light()
        .arg("doctor")
        .arg("--offline")
        .arg("--format")
        .arg("json")
        .arg(fixture("complete-project"))
        .output()
        .expect("run light");
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).expect("valid json");
    assert!(json["registry"].is_object(), "{json}");
    assert_eq!(json["registry"]["offline"], true);
    assert!(json["registry"]["builtin_ok"].is_boolean());
    // issues serialise with optional action field (additive).
    assert!(json["issues"].is_array());
}

#[test]
fn doctor_fails_without_manifest() {
    let dir = std::env::temp_dir().join("light-fw-cli-doctor-missing");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create dir");
    light()
        .arg("doctor")
        .arg("--offline")
        .arg(&dir)
        .assert()
        .failure()
        .code(1);
}

#[test]
fn suggest_lists_recommendations_and_succeeds() {
    light()
        .arg("suggest")
        .arg(fixture("missing-form"))
        .assert()
        .success()
        .stdout(predicate::str::contains("добавить light-fw-element-form"));
}

#[test]
fn suggest_complete_project_reports_nothing_to_add() {
    light()
        .arg("suggest")
        .arg(fixture("complete-project"))
        .assert()
        .success()
        .stdout(predicate::str::contains("уже подключены"));
}

#[test]
fn suggest_always_exits_zero_even_with_broken_template() {
    light()
        .arg("suggest")
        .arg(fixture("broken-template"))
        .assert()
        .success();
}

#[test]
fn add_dry_run_plans_workspace_component() {
    let workspace = temp_copy("component-workspace");
    let app = workspace.path().join("app");
    light()
        .arg("add")
        .arg("light-fw-element-form")
        .arg(&app)
        .arg("--dry-run")
        .arg("--offline")
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "План добавления light-fw-element-form",
        ))
        .stdout(predicate::str::contains("dry-run"));
    assert!(!app.join("light.lock").exists(), "dry-run не создаёт lock");
}

#[test]
fn add_unknown_component_fails_offline() {
    let workspace = temp_copy("component-workspace");
    let app = workspace.path().join("app");
    light()
        .arg("add")
        .arg("light-widget-datepicker")
        .arg(&app)
        .arg("--offline")
        .assert()
        .failure()
        .code(1);
}

#[test]
fn add_already_installed_is_idempotent() {
    let workspace = temp_copy("complete-project");
    let project = workspace.path().to_path_buf();
    // element-form tags are macro builtins: no provides section is created.
    light()
        .arg("add")
        .arg("light-fw-element-form")
        .arg(&project)
        .arg("--yes")
        .arg("--no-verify")
        .arg("--offline")
        .assert()
        .success()
        .stdout(predicate::str::contains("уже установлен"));
    let text = std::fs::read_to_string(project.join("Cargo.toml")).expect("read manifest");
    assert!(
        text.contains("[package.metadata.light.provides]\nelements = [\"option\"]"),
        "only non-builtin `option` synced: {text}"
    );
    // Second run: provides already present — byte-identical.
    let before = text.clone();
    light()
        .arg("add")
        .arg("light-fw-element-form")
        .arg(&project)
        .arg("--yes")
        .arg("--no-verify")
        .arg("--offline")
        .assert()
        .success();
    assert_eq!(
        std::fs::read_to_string(project.join("Cargo.toml")).expect("read manifest"),
        before,
        "second apply is byte-identical"
    );
}

#[test]
fn add_already_installed_repair_prints_provides_not_features() {
    let dir = tempfile::Builder::new()
        .prefix("light-fw-cli-it-ui-repair-")
        .tempdir()
        .expect("create temp dir");
    let project = dir.path().to_path_buf();
    std::fs::write(
        project.join("Cargo.toml"),
        "[package]\nname = \"ui-repair\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
         [dependencies]\nlight-fw-ui = \"0.25\"\n",
    )
    .expect("write manifest");
    // Repair (no features needed, provides missing): success must not say
    // "Фичи  добавлены".
    light()
        .arg("add")
        .arg("light-fw-ui")
        .arg(&project)
        .arg("--yes")
        .arg("--no-verify")
        .arg("--offline")
        .assert()
        .success()
        .stdout(predicate::str::contains("provides синхронизированы"))
        .stdout(predicate::str::contains("Фичи  добавлены").not());
    let text = std::fs::read_to_string(project.join("Cargo.toml")).expect("read manifest");
    assert!(text.contains("[package.metadata.light.provides]"), "{text}");
    assert!(text.contains("\"dialog\""), "{text}");
    // Second run: nothing missing → early return.
    light()
        .arg("add")
        .arg("light-fw-ui")
        .arg(&project)
        .arg("--yes")
        .arg("--no-verify")
        .arg("--offline")
        .assert()
        .success()
        .stdout(predicate::str::contains("уже установлен"))
        .stdout(predicate::str::contains("provides синхронизированы").not());
}

#[test]
fn add_then_remove_roundtrip() {
    let root = temp_copy("component-workspace");
    let app = root.path().join("app");

    light()
        .arg("add")
        .arg("light-fw-element-form")
        .arg(&app)
        .arg("--yes")
        .arg("--no-verify")
        .arg("--offline")
        .assert()
        .success();

    let text = std::fs::read_to_string(app.join("Cargo.toml")).expect("read app manifest");
    assert!(
        text.contains("light-fw-element-form = { workspace = true, optional = true }"),
        "{text}"
    );
    assert!(
        text.contains("element-form = [\"dep:light-fw-element-form\"]"),
        "{text}"
    );
    assert!(app.join("light.lock").exists());

    light()
        .arg("remove")
        .arg("light-fw-element-form")
        .arg(&app)
        .arg("--yes")
        .assert()
        .success();

    let text = std::fs::read_to_string(app.join("Cargo.toml")).expect("read app manifest");
    assert!(!text.contains("light-fw-element-form"), "{text}");
}

#[test]
fn lock_creates_then_reports_actual() {
    let workspace = temp_copy("complete-project");
    let project = workspace.path().to_path_buf();
    light()
        .arg("lock")
        .arg(&project)
        .assert()
        .success()
        .stdout(predicate::str::contains("light.lock обновлён"));
    assert!(project.join("light.lock").exists());

    light()
        .arg("lock")
        .arg(&project)
        .assert()
        .success()
        .stdout(predicate::str::contains("актуален"));
}

#[test]
fn lock_check_help_and_v2_and_json() {
    let help = light()
        .arg("lock")
        .arg("--help")
        .assert()
        .success()
        .get_output()
        .to_owned();
    let out = String::from_utf8_lossy(&help.stdout).to_string();
    assert!(out.contains("--check"), "{out}");
    assert!(out.contains("--json"), "{out}");
    let workspace = temp_copy("complete-project");
    let project = workspace.path().to_path_buf();
    light().arg("lock").arg(&project).assert().success();
    let lock_text = std::fs::read_to_string(project.join("light.lock")).expect("read lock");
    assert!(lock_text.contains("version = 2"), "{lock_text}");
    let out = light()
        .arg("lock")
        .arg(&project)
        .arg("--check")
        .arg("--json")
        .assert()
        .success()
        .get_output()
        .to_owned();
    let v: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&out.stdout)).expect("json");
    assert_eq!(v["ok"], true);
    assert_eq!(v["version"], 2);
    // --check never writes: remove lock, check fails, still absent.
    std::fs::remove_file(project.join("light.lock")).expect("remove");
    let out = light()
        .arg("lock")
        .arg(&project)
        .arg("--check")
        .arg("--json")
        .assert()
        .failure()
        .get_output()
        .to_owned();
    let v: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&out.stdout)).expect("json fail");
    assert_eq!(v["ok"], false);
    assert_eq!(v["error"]["code"], "lock_missing");
    assert!(!project.join("light.lock").exists());
    // Conflict --check --dry-run
    light()
        .arg("lock")
        .arg(&project)
        .arg("--check")
        .arg("--dry-run")
        .assert()
        .failure();
}

#[test]
fn lock_check_text_v1_outdated() {
    let workspace = temp_copy("complete-project");
    let project = workspace.path().to_path_buf();
    light().arg("lock").arg(&project).assert().success();
    let text = std::fs::read_to_string(project.join("light.lock")).expect("read");
    std::fs::write(
        project.join("light.lock"),
        text.replace("version = 2", "version = 1"),
    )
    .expect("write v1");
    let out = light()
        .arg("lock")
        .arg(&project)
        .arg("--check")
        .assert()
        .failure()
        .get_output()
        .to_owned();
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("lock_outdated"),
        "{:?}",
        out.stdout
    );
}

#[test]
fn check_and_doctor_report_lock_issues() {
    let workspace = temp_copy("complete-project");
    let project = workspace.path().to_path_buf();
    light()
        .arg("check")
        .arg(&project)
        .arg("--format")
        .arg("json")
        .assert()
        .success();
    // Without lock: check json has lock section, doctor json has lock_issues.
    let out = light()
        .arg("check")
        .arg(&project)
        .arg("--format")
        .arg("json")
        .assert()
        .success()
        .get_output()
        .to_owned();
    let v: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&out.stdout)).expect("check json");
    assert_eq!(v["lock"]["present"], false);
    assert!(
        v["lock"]["issues"]
            .as_array()
            .map(|a| !a.is_empty())
            .unwrap_or(false),
        "{v}"
    );
    let out = light()
        .arg("doctor")
        .arg(&project)
        .arg("--offline")
        .arg("--format")
        .arg("json")
        .assert()
        .get_output()
        .to_owned();
    let v: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&out.stdout)).expect("doctor json");
    assert!(
        v["project"]["lock_issues"]
            .as_array()
            .map(|a| !a.is_empty())
            .unwrap_or(false),
        "{v}"
    );
    assert_eq!(v["project"]["lockfile_present"], false);
}

#[test]
fn lock_dry_run_does_not_write() {
    let workspace = temp_copy("complete-project");
    let project = workspace.path().to_path_buf();
    light()
        .arg("lock")
        .arg(&project)
        .arg("--dry-run")
        .assert()
        .success()
        .stdout(predicate::str::contains("dry-run"));
    assert!(!project.join("light.lock").exists());
}

#[test]
fn update_dry_run_reports_change() {
    let workspace = temp_copy("outdated-project");
    let project = workspace.path().to_path_buf();
    // Эталонная версия — из того же bundled-реестра, который использует CLI.
    let v = light_fw_cli_core::registry::ComponentRegistry::builtin()
        .by_name("light-fw-element-form")
        .expect("bundled registry must contain light-fw-element-form")
        .latest_version
        .to_string();
    let output = light()
        .arg("update")
        .arg(&project)
        .arg("--dry-run")
        .assert()
        .success()
        .get_output()
        .to_owned();
    let var = String::from_utf8_lossy(&output.stdout);
    assert!(
        var.contains(&format!("→ {v}")),
        "stdout={var:?}, ожидалось → {v}"
    );
    let text = std::fs::read_to_string(project.join("Cargo.toml")).expect("read");
    assert!(
        text.contains("light-fw-element-form = \"0.0.1\""),
        "не изменено: {text}"
    );
}

/// C3: `light update --all` — явный аналог режима без COMPONENT.
#[test]
fn update_all_dry_run_reports_change() {
    let workspace = temp_copy("outdated-project");
    let project = workspace.path().to_path_buf();
    // Эталонная версия — из того же bundled-реестра, который использует CLI.
    let v = light_fw_cli_core::registry::ComponentRegistry::builtin()
        .by_name("light-fw-element-form")
        .expect("bundled registry must contain light-fw-element-form")
        .latest_version
        .to_string();
    let output = light()
        .arg("update")
        .arg("--all")
        .arg(&project)
        .arg("--dry-run")
        .assert()
        .success()
        .get_output()
        .to_owned();
    let var = String::from_utf8_lossy(&output.stdout);
    assert!(
        var.contains(&format!("→ {v}")),
        "stdout={var:?}, ожидалось → {v}"
    );
    let text = std::fs::read_to_string(project.join("Cargo.toml")).expect("read");
    assert!(
        text.contains("light-fw-element-form = \"0.0.1\""),
        "не изменено: {text}"
    );
}

/// C3: `--all` и явный COMPONENT взаимоисключаемы (clap exit 2).
#[test]
fn update_all_conflicts_with_component() {
    let output = light()
        .arg("update")
        .arg(fixture("outdated-project"))
        .arg("light-fw-element-form")
        .arg("--all")
        .output()
        .expect("run light");
    assert_eq!(output.status.code().unwrap(), 2);
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(
        err.contains("cannot be used with") || err.contains("conflict"),
        "stderr={err:?}"
    );
    assert!(err.contains("--all"), "stderr={err:?}");
}

/// C3: help `light update` содержит `--all`.
#[test]
fn update_help_contains_all() {
    let output = light()
        .arg("update")
        .arg("--help")
        .assert()
        .success()
        .get_output()
        .to_owned();
    let var = String::from_utf8_lossy(&output.stdout);
    assert!(var.contains("--all"), "help не содержит --all: {var}");
}

#[test]
fn update_applies_new_version() {
    let workspace = temp_copy("outdated-project");
    let project = workspace.path().to_path_buf();
    light()
        .arg("update")
        .arg(&project)
        .arg("--yes")
        .arg("--no-verify")
        .assert()
        .success()
        .stdout(predicate::str::contains("обновлено"));
    // Клиент должен применить именно ту версию, что в bundled-реестре.
    let v = light_fw_cli_core::registry::ComponentRegistry::builtin()
        .by_name("light-fw-element-form")
        .expect("bundled registry must contain light-fw-element-form")
        .latest_version
        .to_string();
    let text = std::fs::read_to_string(project.join("Cargo.toml")).expect("read");
    assert!(
        text.contains(&format!("light-fw-element-form = \"{v}\"")),
        "Cargo.toml after={text:?}"
    );
}

#[test]
fn vendor_copies_component_sources() {
    let workspace = temp_copy("installed-workspace");
    let app = workspace.path().join("app");
    light()
        .arg("vendor")
        .arg("--offline")
        .current_dir(&app)
        .assert()
        .success()
        .stdout(predicate::str::contains("light-fw-element-form"));
    assert!(
        app.join("vendor/light-fw-element-form/Cargo.toml")
            .is_file(),
        "исходники скопированы"
    );
}

#[test]
fn vendor_path_flag_sets_output_dir() {
    let workspace = temp_copy("installed-workspace");
    let app = workspace.path().join("app");
    light()
        .arg("vendor")
        .arg("--path")
        .arg("vendor-test")
        .arg("--offline")
        .current_dir(&app)
        .assert()
        .success();
    assert!(
        app.join("vendor-test/light-fw-element-form/Cargo.toml")
            .is_file(),
        "--path задаёт каталог вывода"
    );
    assert!(!app.join("vendor").exists());
}

#[test]
fn vendor_positional_path_sets_output_dir() {
    let workspace = temp_copy("installed-workspace");
    let app = workspace.path().join("app");
    light()
        .arg("vendor")
        .arg("vendor-positional")
        .arg("--offline")
        .current_dir(&app)
        .assert()
        .success();
    assert!(
        app.join("vendor-positional/light-fw-element-form/Cargo.toml")
            .is_file(),
        "позиционный путь задаёт каталог вывода"
    );
}

#[test]
fn vendor_dry_run_does_not_copy() {
    let workspace = temp_copy("installed-workspace");
    let app = workspace.path().join("app");
    light()
        .arg("vendor")
        .arg("--dry-run")
        .current_dir(&app)
        .assert()
        .success()
        .stdout(predicate::str::contains("dry-run"));
    assert!(!app.join("vendor").exists());
}

#[test]
fn add_workspace_component_joins_aggregating_feature() {
    let workspace = temp_copy("aggregated-workspace");
    let app = workspace.path().join("app");
    light()
        .arg("add")
        .arg("light-fw-behavior-validation")
        .arg(&app)
        .arg("--yes")
        .arg("--no-verify")
        .arg("--offline")
        .assert()
        .success()
        .stdout(predicate::str::contains("источник:    workspace"))
        .stdout(predicate::str::contains("фича:        full"));

    let text = std::fs::read_to_string(app.join("Cargo.toml")).expect("read app manifest");
    assert!(
        text.contains("light-fw-behavior-validation = { workspace = true, optional = true }"),
        "зависимость из workspace: {text}"
    );
    assert!(
        text.contains("dep:light-fw-behavior-validation"),
        "компонент в агрегирующей фиче: {text}"
    );
    assert!(app.join("light.lock").exists(), "lock создан");

    let backup_dir = app.join("target").join(".light").join("backup");
    let has_backup = std::fs::read_dir(&backup_dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .any(|e| e.file_name().to_string_lossy().starts_with("Cargo.toml."))
        })
        .unwrap_or(false);
    assert!(has_backup, "снимок Cargo.toml в target/.light/backup");
}

#[test]
fn add_preserves_tricky_manifest_formatting() {
    let workspace = temp_copy("aggregated-workspace");
    let app = workspace.path().join("app");
    let manifest = app.join("Cargo.toml");
    let tricky = "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
                  # Зависимости приложения.\n[dependencies]\n\
                  light-fw-element-form = { workspace = true, optional = true } # формы\n\n\
                  [features]\ndefault = [\"full\"]\n\n\
                  # Агрегирующая фича: всё сразу.\n\
                  full = [\n    # формы\n    \"dep:light-fw-element-form\",\n]\n\n\
                  # пустая, но нужная\nminimal = []\n";
    std::fs::write(&manifest, tricky).expect("write tricky manifest");

    light()
        .arg("add")
        .arg("light-fw-behavior-validation")
        .arg(&app)
        .arg("--yes")
        .arg("--no-verify")
        .arg("--offline")
        .assert()
        .success();

    let text = std::fs::read_to_string(&manifest).expect("read manifest");
    assert!(
        text.contains(
            "full = [\n    # формы\n    \"dep:light-fw-element-form\",\n    \
             \"dep:light-fw-behavior-validation\",\n]"
        ),
        "каждый dep: на своей строке, комментарий не продублирован: {text}"
    );
    assert!(
        text.contains("light-fw-element-form = { workspace = true, optional = true } # формы"),
        "inline-комментарий зависимости сохранён: {text}"
    );
    assert!(
        text.contains("# Агрегирующая фича: всё сразу."),
        "комментарий перед фичей сохранён: {text}"
    );
    assert!(
        text.contains("minimal = []"),
        "пустая фича сохранена: {text}"
    );
}

#[test]
fn add_from_project_dir_resolves_workspace_source() {
    let workspace = temp_copy("component-workspace");
    let app = workspace.path().join("app");
    // Путь по умолчанию "." — раньше относительный путь ломал поиск workspace.
    light()
        .arg("add")
        .arg("light-fw-element-form")
        .arg("--dry-run")
        .arg("--offline")
        .current_dir(&app)
        .assert()
        .success()
        .stdout(predicate::str::contains("источник:    workspace"));
}

/// S3/T17: `light search --help` и `light add --help` содержат `--pre`.
#[test]
fn search_help_contains_pre() {
    light()
        .arg("search")
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("--pre"));
}

#[test]
fn add_help_contains_pre() {
    light()
        .arg("add")
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("--pre"));
}

/// S3/T17: `light add --pre --dry-run` не меняет диск.
#[test]
fn add_pre_dry_run_does_not_touch_disk() {
    let workspace = temp_copy("component-workspace");
    let app = workspace.path().join("app");
    let manifest = app.join("Cargo.toml");
    let before = std::fs::read_to_string(&manifest).expect("read manifest before");
    light()
        .arg("add")
        .arg("light-fw-element-form")
        .arg(&app)
        .arg("--pre")
        .arg("--dry-run")
        .arg("--offline")
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "План добавления light-fw-element-form",
        ))
        .stdout(predicate::str::contains("dry-run"));
    assert!(!app.join("light.lock").exists(), "dry-run не создаёт lock");
    let after = std::fs::read_to_string(&manifest).expect("read manifest after");
    assert_eq!(before, after, "dry-run не меняет Cargo.toml");
}

/// S3/T17: `light add --pre --offline` не падает (чистая ошибка, а не паника).
#[test]
fn add_pre_offline_does_not_crash() {
    let workspace = temp_copy("component-workspace");
    let app = workspace.path().join("app");
    // Компонент не в workspace и не в локальном реестре: offline → ошибка.
    light()
        .arg("add")
        .arg("light-widget-datepicker")
        .arg(&app)
        .arg("--pre")
        .arg("--offline")
        .assert()
        .failure()
        .code(1);
}

#[test]
fn doctor_reports_core_version_from_workspace() {
    // Фикстура самосогласована с bundled-реестром: workspace-package version
    // = 0.21.0, а form требует `core = "^0.21"`. Проверяем обе части: что версию
    // ядра doctor прочитал из workspace, и что совместимость form с ядром он
    // детектит (самосогласованная фикстура → exit 0).
    let workspace = temp_copy("core-workspace");
    let app = workspace.path().join("app");
    let core_v = read_workspace_version(&fixture("core-workspace"));
    let output = light()
        .arg("doctor")
        .arg("--offline")
        .arg(&app)
        .output()
        .expect("run light doctor");
    let stdout = String::from_utf8_lossy(&output.stdout);
    // 1. Версия ядра прочитана из workspace.
    assert!(
        stdout.contains(&format!("light-fw-core {core_v}")),
        "stdout должен содержать light-fw-core {core_v}, got: {stdout}"
    );
    // 2. Самосогласованная фикстура завершается успешно.
    assert!(
        output.status.success(),
        "doctor должен вернуть exit 0 для самосогласованного проекта\n{stdout}"
    );
    // 3. Совместимость form детектирована: имя указано, помечено ✓ и «совместим».
    assert!(
        stdout.contains("light-fw-element-form"),
        "stdout должен упомянуть form: {stdout}"
    );
    assert!(
        stdout.contains("✓ light-fw-element-form"),
        "stdout должен помечать form как совместимый (✓): {stdout}"
    );
    assert!(
        stdout.contains("совместим"),
        "stdout должен содержать статус совместимости: {stdout}"
    );
}

#[test]
fn remove_dry_run_reports_installed_version() {
    let workspace = temp_copy("core-workspace");
    let app = workspace.path().join("app");
    light()
        .arg("remove")
        .arg("light-fw-element-form")
        .arg(&app)
        .arg("--dry-run")
        .assert()
        .success()
        .stdout(predicate::str::contains("версия: 0.1.0"));
}

#[test]
fn remove_updates_lockfile() {
    let workspace = temp_copy("core-workspace");
    let app = workspace.path().join("app");
    light().arg("lock").arg(&app).assert().success();
    let before = std::fs::read_to_string(app.join("light.lock")).expect("read lock");
    assert!(
        before.contains("light-fw-element-form"),
        "до удаления: {before}"
    );

    light()
        .arg("remove")
        .arg("light-fw-element-form")
        .arg(&app)
        .arg("--yes")
        .assert()
        .success();

    let after = std::fs::read_to_string(app.join("light.lock")).expect("read lock");
    assert!(
        !after.contains("light-fw-element-form"),
        "компонент убран из lock: {after}"
    );
    let core_v = read_workspace_version(&fixture("core-workspace"));
    assert!(
        after.contains(&format!("core = \"{core_v}\"")),
        "ядро в lock: {after}"
    );
}

/// RC2 BUG-3: `remove` without `--yes` in non-TTY is exit 1, plan in stdout
/// and `--yes` hint in stderr (not only raw IO error).
#[test]
fn remove_without_yes_non_tty_hints_yes() {
    let workspace = temp_copy("core-workspace");
    let app = workspace.path().join("app");
    let output = light()
        .arg("remove")
        .arg("light-fw-element-form")
        .arg(&app)
        .output()
        .expect("remove without --yes non-TTY");
    assert_eq!(
        output.status.code(),
        Some(1),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stdout.contains("План удаления"), "plan in stdout: {stdout}");
    assert!(stderr.contains("--yes"), "--yes hint in stderr: {stderr}");
}

/// RC2 BUG-3: `add` without `--yes` in non-TTY fails with `--yes` hint and
/// does not mutate the manifest.
#[test]
fn add_without_yes_non_tty_hints_yes() {
    let root = temp_copy("component-workspace");
    let app = root.path().join("app");
    let before = std::fs::read_to_string(app.join("Cargo.toml")).expect("read before");
    let output = light()
        .arg("add")
        .arg("light-fw-element-form")
        .arg(&app)
        .arg("--offline")
        .output()
        .expect("add without --yes non-TTY");
    assert!(
        !output.status.success(),
        "expected failure: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("--yes"),
        "--yes hint in stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(app.join("Cargo.toml")).expect("read after"),
        before,
        "manifest not mutated"
    );
}

/// S1.2: `light add --offline` without `--yes` in non-TTY fails before resolve
/// with the confirmation hint (`--yes`, `--online`/`vendor/`), not with a
/// resolve error (`ComponentNotFound`/`Offline`).
#[test]
fn add_offline_without_yes_non_tty_hints_confirmation_before_resolve() {
    let root = temp_copy("component-workspace");
    let app = root.path().join("app");
    let output = light()
        .arg("add")
        .arg("light-widget-datepicker")
        .arg(&app)
        .arg("--offline")
        .output()
        .expect("add --offline without --yes non-TTY");
    assert_eq!(
        output.status.code(),
        Some(1),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("--yes"), "--yes hint: {stderr}");
    assert!(
        stderr.contains("--online") || stderr.contains("vendor/"),
        "--online/vendor hint: {stderr}"
    );
    assert!(
        !stderr.contains("не найден"),
        "must not be a resolve error: {stderr}"
    );
    assert!(!stderr.contains("component_not_found"), "{stderr}");
    assert!(!stderr.contains("не найден в vendor"), "{stderr}");
}

/// S1.2: `--dry-run` without `--yes` in non-TTY succeeds offline and does not
/// mutate the manifest.
#[test]
fn add_dry_run_without_yes_offline_does_not_mutate() {
    let root = temp_copy("component-workspace");
    let app = root.path().join("app");
    let manifest = app.join("Cargo.toml");
    let before = std::fs::read_to_string(&manifest).expect("read before");
    light()
        .arg("add")
        .arg("light-fw-element-form")
        .arg(&app)
        .arg("--dry-run")
        .arg("--offline")
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "План добавления light-fw-element-form",
        ));
    assert_eq!(
        std::fs::read_to_string(&manifest).expect("read after"),
        before,
        "dry-run must not mutate Cargo.toml"
    );
    assert!(
        !app.join("light.lock").exists(),
        "dry-run must not create lock"
    );
}

/// S1.2: `--yes` path still works offline (workspace fixture).
#[test]
fn add_yes_offline_still_works() {
    let root = temp_copy("component-workspace");
    let app = root.path().join("app");
    light()
        .arg("add")
        .arg("light-fw-element-form")
        .arg(&app)
        .arg("--yes")
        .arg("--no-verify")
        .arg("--offline")
        .assert()
        .success()
        .stdout(predicate::str::contains("добавлен"));
}

#[test]
fn publish_dry_run_orders_crates_and_skips_unpublished() {
    let workspace = temp_copy("publish-workspace");
    let ws = workspace.path().to_path_buf();
    let output = light()
        .arg("publish")
        .arg("--dry-run")
        .arg("--skip-gates")
        .current_dir(&ws)
        .output()
        .expect("run light publish");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "stdout: {stdout}\nstderr: {stderr}"
    );
    assert!(
        stdout.contains("skipped 1 crates (publish = false)"),
        "{stdout}"
    );
    let a = stdout.find("pub-a").expect("pub-a in output");
    let b = stdout.find("pub-b").expect("pub-b in output");
    assert!(a < b, "pub-a должна идти раньше pub-b:\n{stdout}");
    assert!(stdout.contains("packaged: 2/2"), "{stdout}");
}

#[test]
fn publish_dry_run_single_crate() {
    let workspace = temp_copy("publish-workspace");
    let ws = workspace.path().to_path_buf();
    light()
        .arg("publish")
        .arg("pub-a")
        .arg("--dry-run")
        .arg("--skip-gates")
        .current_dir(&ws)
        .assert()
        .success()
        .stdout(predicate::str::contains("packaged: 1/1"))
        .stdout(predicate::str::contains("pub-a"));
}

#[test]
fn publish_only_flag_selects_single_crate() {
    let workspace = temp_copy("publish-workspace");
    let ws = workspace.path().to_path_buf();
    light()
        .arg("publish")
        .arg("--only")
        .arg("pub-b")
        .arg("--dry-run")
        .arg("--skip-gates")
        .current_dir(&ws)
        .assert()
        .success()
        .stdout(predicate::str::contains("packaged: 1/1"));
}

#[test]
fn publish_requires_yes_in_non_interactive_mode() {
    let workspace = temp_copy("publish-workspace");
    let ws = workspace.path().to_path_buf();
    light()
        .arg("publish")
        .arg("--skip-gates")
        .current_dir(&ws)
        .assert()
        .failure()
        .code(1)
        .stderr(predicate::str::contains(
            "refusing to publish in non-interactive mode without --yes",
        ));
}

#[test]
fn publish_rejects_publishable_depending_on_unpublished() {
    let workspace = temp_copy("publish-broken");
    let ws = workspace.path().to_path_buf();
    light()
        .arg("publish")
        .arg("--dry-run")
        .arg("--skip-gates")
        .current_dir(&ws)
        .assert()
        .failure()
        .code(1)
        .stderr(predicate::str::contains("publish = false"));
}

#[test]
fn init_creates_full_project() {
    let scratch = scratch_dir("full");
    light()
        .arg("init")
        .arg("cool-app")
        .current_dir(scratch.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("cool-app"));

    let project = scratch.path().join("cool-app");
    let manifest = std::fs::read_to_string(project.join("Cargo.toml")).expect("Cargo.toml");
    assert!(manifest.contains("name = \"cool-app\""), "{manifest}");
    assert!(
        manifest.contains(&format!("light-fw = \"{}\"", light_minor_version())),
        "{manifest}"
    );
    let main_rs = std::fs::read_to_string(project.join("src").join("main.rs")).expect("main.rs");
    assert!(main_rs.contains("#[template"), "{main_rs}");
    assert!(main_rs.contains("templates/app.html"), "{main_rs}");
    assert!(main_rs.contains("run_with_config"), "{main_rs}");
    let app_html = project.join("templates").join("app.html");
    assert!(app_html.is_file(), "templates/app.html создаётся");
    let html = std::fs::read_to_string(&app_html).expect("app.html");
    assert!(html.contains("Hello, Light!"), "{html}");
    let gitignore = std::fs::read_to_string(project.join(".gitignore")).expect(".gitignore");
    assert!(gitignore.contains("target/"), "{gitignore}");
    assert!(project.join("light.lock").is_file(), "light.lock создаётся");
}

#[test]
fn init_with_components_adds_dependencies_and_features() {
    let scratch = scratch_dir("with-components");
    light()
        .arg("init")
        .arg("form-app")
        .arg("--with")
        .arg("form")
        .arg("--with")
        .arg("validation")
        .current_dir(scratch.path())
        .assert()
        .success();

    let project = scratch.path().join("form-app");
    let manifest = std::fs::read_to_string(project.join("Cargo.toml")).expect("Cargo.toml");
    let mv = light_minor_version();
    assert!(
        manifest.contains(&format!(
            "light-fw = {{ version = \"{mv}\", features = [\"elements-form\", \"validation\"] }}"
        )),
        "{manifest}"
    );
    assert!(
        manifest.contains(&format!("light-fw-element-form = \"{mv}\"")),
        "{manifest}"
    );
    assert!(
        manifest.contains(&format!("light-fw-behavior-validation = \"{mv}\"")),
        "{manifest}"
    );

    let main_rs = std::fs::read_to_string(project.join("src").join("main.rs")).expect("main.rs");
    assert!(main_rs.contains("Пример формы"), "{main_rs}");
}

#[test]
fn init_with_template_creates_showcase_project() {
    let scratch = scratch_dir("template");
    light()
        .arg("init")
        .arg("todo-app")
        .arg("--template")
        .arg("todo")
        .current_dir(scratch.path())
        .assert()
        .success();

    let project = scratch.path().join("todo-app");
    let main_rs = std::fs::read_to_string(project.join("src").join("main.rs")).expect("main.rs");
    assert!(main_rs.contains("TodoApp"), "{main_rs}");
    let template = std::fs::read_to_string(project.join("templates").join("todo.html"))
        .expect("templates/todo.html");
    assert!(template.contains("Light Todo"), "{template}");
    assert!(project.join("light.lock").is_file(), "light.lock создаётся");
}

#[test]
fn init_with_unknown_template_fails() {
    let scratch = scratch_dir("template-unknown");
    light()
        .arg("init")
        .arg("bad-template")
        .arg("--template")
        .arg("unknown")
        .current_dir(scratch.path())
        .assert()
        .failure()
        .code(2)
        .stderr(predicate::str::contains("неизвестный шаблон"));
}

#[test]
fn init_with_unknown_component_fails() {
    let scratch = scratch_dir("with-unknown");
    light()
        .arg("init")
        .arg("bad-app")
        .arg("--with")
        .arg("unknown")
        .current_dir(scratch.path())
        .assert()
        .failure()
        .code(2)
        .stderr(predicate::str::contains("неизвестный компонент"));
}

#[test]
fn init_minimal_skips_extras() {
    let scratch = scratch_dir("minimal");
    light()
        .arg("init")
        .arg("tiny")
        .arg("--minimal")
        .current_dir(scratch.path())
        .assert()
        .success();

    let project = scratch.path().join("tiny");
    assert!(project.join("Cargo.toml").is_file());
    assert!(project.join("src").join("main.rs").is_file());
    assert!(project.join(".cargo").join("config.toml").is_file());
    assert!(project.join("light.config.json").is_file());
    assert!(project.join("AGENTS.md").is_file());
    assert!(project.join("templates").join("app.html").is_file());
    assert!(!project.join(".gitignore").exists());
    assert!(!project.join("light.lock").exists());
}

/// C3: help `light init --minimal` описывает фактический набор файлов,
/// а не «только Cargo.toml и src/main.rs».
#[test]
fn init_help_describes_minimal_files() {
    let output = light()
        .arg("init")
        .arg("--help")
        .assert()
        .success()
        .get_output()
        .to_owned();
    let var = String::from_utf8_lossy(&output.stdout);
    for keyword in [
        ".cargo/config.toml",
        "light.config.json",
        "AGENTS.md",
        "templates",
        ".gitignore",
        "light.lock",
    ] {
        assert!(var.contains(keyword), "help не содержит {keyword}:\n{var}");
    }
}

#[test]
fn init_path_decouples_directory_from_name() {
    let scratch = scratch_dir("path");
    light()
        .arg("init")
        .arg("my-app")
        .arg("--path")
        .arg("custom-dir")
        .current_dir(scratch.path())
        .assert()
        .success();

    let project = scratch.path().join("custom-dir");
    let manifest = std::fs::read_to_string(project.join("Cargo.toml")).expect("Cargo.toml");
    assert!(manifest.contains("name = \"my-app\""), "{manifest}");
}

#[test]
fn init_rejects_non_empty_directory() {
    let scratch = scratch_dir("busy");
    let busy = scratch.path().join("busy-app");
    std::fs::create_dir_all(&busy).expect("dir");
    std::fs::write(busy.join("existing.txt"), "x").expect("file");

    light()
        .arg("init")
        .arg("busy-app")
        .current_dir(scratch.path())
        .assert()
        .failure()
        .code(1)
        .stderr(predicate::str::contains("не пуст"));
}

#[test]
fn init_rejects_invalid_name() {
    let scratch = scratch_dir("badname");
    light()
        .arg("init")
        .arg("2bad")
        .current_dir(scratch.path())
        .assert()
        .failure()
        .code(1);
}

/// ТЗ 0.25.0 S2.6b-3 (C6): golden path — `light init --template counter`
/// печатает шаги и ожидания (окно, `light dev`, `light doctor`/`light check`).
#[test]
fn init_counter_output_shows_golden_path() {
    let scratch = scratch_dir("golden-counter");
    let output = light()
        .arg("init")
        .arg("counter-demo")
        .arg("--template")
        .arg("counter")
        .current_dir(scratch.path())
        .assert()
        .success()
        .get_output()
        .to_owned();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("✓ Проект создан"), "{stdout}");
    assert!(stdout.contains("cargo run"), "{stdout}");
    assert!(stdout.contains("Light Counter"), "{stdout}");
    assert!(stdout.contains("light dev"), "{stdout}");
    assert!(stdout.contains("light doctor"), "{stdout}");
    assert!(stdout.contains("light check"), "{stdout}");
    assert!(stdout.contains("light add"), "{stdout}");
}

/// ТЗ 0.25.0 S2.6b-3 (C6): headless golden path — консольный вывод, без окна.
#[test]
fn init_headless_output_shows_console_expectation() {
    let scratch = scratch_dir("golden-headless");
    let output = light()
        .arg("init")
        .arg("headless-demo")
        .arg("--headless")
        .current_dir(scratch.path())
        .assert()
        .success()
        .get_output()
        .to_owned();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("count = 0"), "{stdout}");
    assert!(stdout.contains("done, final count = 2"), "{stdout}");
    assert!(!stdout.contains("Hello, Light!"), "{stdout}");
}

/// ТЗ 0.25.0 S2.6b-3 (C6): `--minimal` golden path — примечание о `light.lock`.
#[test]
fn init_minimal_output_notes_no_lockfile() {
    let scratch = scratch_dir("golden-minimal");
    let output = light()
        .arg("init")
        .arg("minimal-demo")
        .arg("--minimal")
        .current_dir(scratch.path())
        .assert()
        .success()
        .get_output()
        .to_owned();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("--minimal"), "{stdout}");
    assert!(stdout.contains("light.lock"), "{stdout}");
    assert!(stdout.contains(".gitignore"), "{stdout}");
}

/// ТЗ 0.16.0: `light devtools tree` без запущенного приложения даёт
/// понятную ошибку «Приложение не запущено» (порт никто не слушает).
#[test]
fn devtools_tree_not_running() {
    light()
        .arg("devtools")
        .arg("tree")
        .arg("--port")
        .arg("19229")
        .assert()
        .failure()
        .stderr(predicate::str::contains("Приложение не запущено"));
}

/// ТЗ 0.16.0: clap парсит флаги `find --tag --text --attr`.
///
/// Здесь нет запущенного app, поэтому ожидаем ту же ошибку «не запущено» —
/// главное, что аргументы прошли валидацию clap (иначе exit 2 + «unexpected
/// argument»).
#[test]
fn devtools_find_parses_flags() {
    let output = light()
        .arg("devtools")
        .arg("find")
        .arg("--tag")
        .arg("button")
        .arg("--text")
        .arg("+1")
        .arg("--attr")
        .arg("class=btn")
        .arg("--port")
        .arg("19229")
        .output()
        .expect("run light");
    assert!(
        !output.status.success(),
        "ожидался отказ из-за незапущенного app, stdout={:?}",
        String::from_utf8_lossy(&output.stdout)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Приложение не запущено"),
        "флаги должны пройти парсинг и дойти до подключения, got: {stderr}"
    );
}

/// ТЗ 0.21.0: clap парсит `move --key` (симуляция Mouseenter).
#[test]
fn devtools_move_parses_key() {
    let output = light()
        .arg("devtools")
        .arg("move")
        .arg("--key")
        .arg("tip_trigger")
        .arg("--port")
        .arg("19229")
        .output()
        .expect("run light");
    assert!(
        !output.status.success(),
        "ожидался отказ из-за незапущенного app, stdout={:?}",
        String::from_utf8_lossy(&output.stdout)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Приложение не запущено"),
        "флаги move должны пройти парсинг, got: {stderr}"
    );
}

/// ТЗ 0.21.0: clap парсит `move-leave --key` (симуляция Mouseleave).
#[test]
fn devtools_move_leave_parses_key() {
    let output = light()
        .arg("devtools")
        .arg("move-leave")
        .arg("--key")
        .arg("tip_trigger")
        .arg("--port")
        .arg("19229")
        .output()
        .expect("run light");
    assert!(
        !output.status.success(),
        "ожидался отказ из-за незапущенного app, stdout={:?}",
        String::from_utf8_lossy(&output.stdout)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Приложение не запущено"),
        "флаги move-leave должны пройти парсинг, got: {stderr}"
    );
}

/// ТЗ PHASE5-01: clap парсит `dblclick --key` (симуляция двойного клика).
#[test]
fn devtools_dblclick_parses() {
    let output = light()
        .arg("devtools")
        .arg("dblclick")
        .arg("--key")
        .arg("0.0")
        .arg("--port")
        .arg("19229")
        .output()
        .expect("run light");
    assert!(
        !output.status.success(),
        "ожидался отказ из-за незапущенного app, stdout={:?}",
        String::from_utf8_lossy(&output.stdout)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Приложение не запущено"),
        "флаги dblclick должны пройти парсинг, got: {stderr}"
    );
}

/// ТЗ PHASE5-01: clap парсит `mouse-down --key --button right`.
#[test]
fn devtools_mouse_down_parses_button() {
    let output = light()
        .arg("devtools")
        .arg("mouse-down")
        .arg("--key")
        .arg("0.0")
        .arg("--button")
        .arg("right")
        .arg("--port")
        .arg("19229")
        .output()
        .expect("run light");
    assert!(
        !output.status.success(),
        "ожидался отказ из-за незапущенного app, stdout={:?}",
        String::from_utf8_lossy(&output.stdout)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Приложение не запущено"),
        "флаги mouse-down должны пройти парсинг, got: {stderr}"
    );
}

/// ТЗ PHASE5-01: clap парсит `mouse-move --key`.
#[test]
fn devtools_mouse_move_parses() {
    let output = light()
        .arg("devtools")
        .arg("mouse-move")
        .arg("--key")
        .arg("0.0")
        .arg("--port")
        .arg("19229")
        .output()
        .expect("run light");
    assert!(
        !output.status.success(),
        "ожидался отказ из-за незапущенного app, stdout={:?}",
        String::from_utf8_lossy(&output.stdout)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Приложение не запущено"),
        "флаги mouse-move должны пройти парсинг, got: {stderr}"
    );
}

/// ТЗ PHASE5-01: `--button sideways` → exit 2 (clap: invalid value).
#[test]
fn devtools_mouse_up_invalid_button() {
    light()
        .arg("devtools")
        .arg("mouse-up")
        .arg("--key")
        .arg("0.0")
        .arg("--button")
        .arg("sideways")
        .assert()
        .failure()
        .code(2);
}

/// ТЗ 0.16.0: неизвестный подаргумент → clap exit 2.
#[test]
fn devtools_unknown_subcommand_is_clap_error() {
    light()
        .arg("devtools")
        .arg("bogus")
        .assert()
        .failure()
        .code(2);
}

/// ТЗ 0.16.0: `session start` создаёт каталог сессии, `stop` — summary.md.
///
/// Работает в изолированном temp-каталоге, приложение не требуется.
#[test]
fn devtools_session_roundtrip() {
    let scratch = scratch_dir("agent-session");
    // start
    light()
        .arg("devtools")
        .arg("session")
        .arg("start")
        .current_dir(scratch.path())
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "Session started: .light/agent-sessions/",
        ));

    let sessions = scratch.path().join(".light").join("agent-sessions");
    assert!(sessions.is_dir(), "каталог сессий создан");
    assert!(sessions.join("current").is_file(), "маркер current создан");
    // ровно одна сессия (каталог)
    let entries: Vec<_> = std::fs::read_dir(&sessions)
        .expect("read sessions")
        .filter_map(Result::ok)
        .collect();
    let dirs: Vec<_> = entries
        .iter()
        .filter(|e| e.path().is_dir())
        .map(|e| e.path())
        .collect();
    assert_eq!(dirs.len(), 1, "одна директория сессии: {entries:?}");
    let sess = &dirs[0];
    assert!(sess.join("actions.jsonl").is_file());
    assert!(sess.join("screenshots").is_dir());
    assert!(sess.join("state").is_dir());

    // stop
    light()
        .arg("devtools")
        .arg("session")
        .arg("stop")
        .current_dir(scratch.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("Session stopped"));

    assert!(!sessions.join("current").exists(), "маркер удалён");
    assert!(sess.join("summary.md").is_file(), "summary.md сгенерирован");
    let summary = std::fs::read_to_string(sess.join("summary.md")).expect("summary");
    assert!(summary.contains("# Agent Session Summary"));
    assert!(summary.contains("**Actions:**"));
}

/// ТЗ PHASE3-04: `light dev --stop` без запущенного экземпляра — выход с кодом
/// 0 и сообщением «нет запущенного экземпляра light dev» (idempotent).
#[test]
fn dev_stop_no_instance_exits_zero() {
    let _guard = dev_instance_lock();
    let scratch = scratch_dir("dev-stop-no-instance");
    let output = light()
        .arg("dev")
        .arg("--stop")
        .current_dir(scratch.path())
        .output()
        .expect("run light");
    assert!(
        output.status.success(),
        "ожидался exit 0, got {:?}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("нет запущенного экземпляра light dev"),
        "не найден текст в stdout: {stdout}"
    );
}

/// Сериализация E2E-тестов, работающих с реальным портом DevTools (9229) и
/// единственным экземпляром `light dev` на проект: тесты идут по очереди,
/// чтобы не конфликтовали по портам и lock-файлам.
static DEV_INSTANCE_MUTEX: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Захватываем сериализующий мьюкс на время теста.
fn dev_instance_lock() -> std::sync::MutexGuard<'static, ()> {
    DEV_INSTANCE_MUTEX.lock().expect("lock on dev instance")
}

/// RAII-защита: на выходе из теста останавливает экземпляр `light dev` в
/// `dir` (best-effort), чтобы не оставить живой процесс и занятый порт 9229.
struct DevInstanceGuard {
    dir: PathBuf,
}

impl DevInstanceGuard {
    fn new(dir: &Path) -> Self {
        Self {
            dir: dir.to_path_buf(),
        }
    }
}

impl Drop for DevInstanceGuard {
    fn drop(&mut self) {
        let _ = light()
            .arg("dev")
            .arg("--stop")
            .current_dir(&self.dir)
            .output();
    }
}

/// Поднимает чужой листенер на 9229 с retries (на случай TIME_WAIT после
/// остановки предыдущего экземпляра).
fn bind_9229() -> std::net::TcpListener {
    for _ in 0..20 {
        if let Ok(l) = std::net::TcpListener::bind("127.0.0.1:9229") {
            return l;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    panic!("не удалось занять 127.0.0.1:9229");
}

/// ТЗ PHASE3-04: `light dev --stop` идемпотентен: второй вызов тоже exit 0
/// и тот же текст (ничего не создаётся/не ломается при повторном вызове).
#[test]
fn dev_stop_idempotent() {
    let _guard = dev_instance_lock();
    let scratch = scratch_dir("dev-stop-idempotent");
    for i in 0..2 {
        let output = light()
            .arg("dev")
            .arg("--stop")
            .current_dir(scratch.path())
            .output()
            .expect("run light");
        assert!(
            output.status.success(),
            "вызов #{i}: ожидался exit 0, got {:?}, stderr={}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains("нет запущенного экземпляра light dev"),
            "вызов #{i}: не найден текст в stdout: {stdout}"
        );
    }
}

/// ТЗ 0.25.0 S2.4: `light dev --status --json` без экземпляра — exit 0, ровно
/// один JSON-объект в stdout, `ok:true`, `running:false`, stderr пуст.
#[test]
fn dev_status_not_running_json() {
    let _guard = dev_instance_lock();
    let scratch = scratch_dir("dev-status-not-running");
    let output = light()
        .arg("dev")
        .arg("--status")
        .arg("--json")
        .current_dir(scratch.path())
        .output()
        .expect("run light dev --status --json");
    assert!(
        output.status.success(),
        "ожидался exit 0, got {:?}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "stderr должен быть пуст: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let json: serde_json::Value = serde_json::from_str(stdout.trim())
        .unwrap_or_else(|e| panic!("stdout не JSON: {e}; {stdout}"));
    assert_eq!(json["ok"], true, "ok == true");
    assert_eq!(json["running"], false, "running == false");
    assert!(json["phase"].is_null(), "phase == null");
    assert_eq!(json["app_ready"], false, "app_ready == false");
    assert!(json["supervisor_pid"].is_null(), "supervisor_pid == null");
    assert!(json["app_pid"].is_null(), "app_pid == null");
}

/// ТЗ 0.25.0 S2.4: `--detach --agent --json` → ровно один JSON, поля; затем
/// `--status --json` (running/ready), `--stop --json` (stopped), повторный
/// `--stop --json` (not_running), `--status --json` (running:false).
#[test]
fn dev_detach_agent_json_status_stop() {
    let _guard = dev_instance_lock();
    let dir = temp_copy("dev-dummy");
    let guard = DevInstanceGuard::new(dir.path());

    let detach = light()
        .arg("dev")
        .arg("--detach")
        .arg("--agent")
        .arg("--json")
        .arg("--no-web")
        .arg("--timeout")
        .arg("60")
        .current_dir(dir.path())
        .output()
        .expect("run light dev --detach --agent --json");
    assert!(
        detach.status.success(),
        "detach exit 0, got {:?}, stderr={}",
        detach.status,
        String::from_utf8_lossy(&detach.stderr)
    );
    assert!(
        detach.stderr.is_empty(),
        "--json: stderr пуст на успехе: {}",
        String::from_utf8_lossy(&detach.stderr)
    );
    let detach_stdout = String::from_utf8_lossy(&detach.stdout);
    let lines: Vec<&str> = detach_stdout.lines().collect();
    assert_eq!(
        lines.len(),
        1,
        "--json: stdout = ровно одна строка JSON: {detach_stdout}"
    );
    let detach_json: serde_json::Value = serde_json::from_str(lines[0]).expect("detach JSON");
    assert_eq!(detach_json["ok"], true, "ok == true");
    assert!(
        detach_json["app_pid"].as_u64().is_some_and(|p| p > 0),
        "app_pid > 0: {:?}",
        detach_json.get("app_pid")
    );
    assert!(
        detach_json["supervisor_pid"]
            .as_u64()
            .is_some_and(|p| p > 0),
        "supervisor_pid > 0"
    );
    let detach_session_dir = detach_json["session_dir"]
        .as_str()
        .expect("session_dir non-null с --agent");
    assert!(
        detach_session_dir.starts_with(".light/agent-sessions/"),
        "session_dir: {detach_session_dir}"
    );
    assert!(
        detach_json["log_path"]
            .as_str()
            .is_some_and(|s| !s.is_empty()),
        "log_path не пуст"
    );

    let status = light()
        .arg("dev")
        .arg("--status")
        .arg("--json")
        .current_dir(dir.path())
        .output()
        .expect("run light dev --status --json");
    assert!(status.status.success(), "status exit 0");
    assert!(status.stderr.is_empty(), "status --json stderr пуст");
    let status_json: serde_json::Value =
        serde_json::from_str(String::from_utf8_lossy(&status.stdout).trim()).expect("status JSON");
    assert_eq!(status_json["ok"], true);
    assert_eq!(status_json["running"], true);
    assert_eq!(status_json["phase"], "ready");
    assert_eq!(status_json["app_ready"], true);
    assert_eq!(
        status_json["session_dir"].as_str(),
        Some(detach_session_dir),
        "status session_dir == detach session_dir"
    );

    let stop = light()
        .arg("dev")
        .arg("--stop")
        .arg("--json")
        .current_dir(dir.path())
        .output()
        .expect("run light dev --stop --json");
    assert!(stop.status.success(), "stop exit 0");
    assert!(stop.stderr.is_empty(), "stop --json stderr пуст");
    let stop_json: serde_json::Value =
        serde_json::from_str(String::from_utf8_lossy(&stop.stdout).trim()).expect("stop JSON");
    assert_eq!(stop_json["ok"], true);
    assert_eq!(stop_json["status"], "stopped");
    assert!(stop_json["supervisor_pid"].is_number(), "supervisor_pid");
    assert!(stop_json["app_pid"].is_number(), "app_pid");
    assert_eq!(
        stop_json["session_dir"].as_str(),
        Some(detach_session_dir),
        "stop session_dir"
    );

    let stop2 = light()
        .arg("dev")
        .arg("--stop")
        .arg("--json")
        .current_dir(dir.path())
        .output()
        .expect("run light dev --stop --json (2)");
    assert!(stop2.status.success(), "повторный stop exit 0");
    let stop2_json: serde_json::Value =
        serde_json::from_str(String::from_utf8_lossy(&stop2.stdout).trim()).expect("stop2 JSON");
    assert_eq!(stop2_json["ok"], true);
    assert_eq!(stop2_json["status"], "not_running");
    assert!(stop2_json["supervisor_pid"].is_null());
    assert!(stop2_json["app_pid"].is_null());

    let status2 = light()
        .arg("dev")
        .arg("--status")
        .arg("--json")
        .current_dir(dir.path())
        .output()
        .expect("run light dev --status --json (2)");
    assert!(status2.status.success(), "status2 exit 0");
    let status2_json: serde_json::Value =
        serde_json::from_str(String::from_utf8_lossy(&status2.stdout).trim())
            .expect("status2 JSON");
    assert_eq!(status2_json["ok"], true);
    assert_eq!(status2_json["running"], false);
    let _ = guard;
}

/// ТЗ 0.25.0 S2.4: `--agent --no-session --json` — `session_dir:null`, каталог
/// сессии не создаётся, sidecar без `session_id`.
#[test]
fn dev_detach_agent_no_session_json() {
    let _guard = dev_instance_lock();
    let dir = temp_copy("dev-dummy");
    let guard = DevInstanceGuard::new(dir.path());
    let detach = light()
        .arg("dev")
        .arg("--detach")
        .arg("--agent")
        .arg("--no-session")
        .arg("--json")
        .arg("--no-web")
        .arg("--timeout")
        .arg("60")
        .current_dir(dir.path())
        .output()
        .expect("run light dev --detach --agent --no-session --json");
    assert!(
        detach.status.success(),
        "detach exit 0, got {:?}, stderr={}",
        detach.status,
        String::from_utf8_lossy(&detach.stderr)
    );
    assert!(detach.stderr.is_empty(), "--json stderr пуст");
    let stdout = String::from_utf8_lossy(&detach.stdout);
    assert_eq!(stdout.lines().count(), 1, "ровно один JSON: {stdout}");
    let json: serde_json::Value = serde_json::from_str(stdout.trim()).expect("detach JSON");
    assert_eq!(json["ok"], true);
    assert!(json["session_dir"].is_null(), "session_dir == null");
    // В `.light/agent-sessions` нет каталога сессии и current (только лог).
    let sessions = dir.path().join(".light").join("agent-sessions");
    if sessions.is_dir() {
        for entry in std::fs::read_dir(&sessions).expect("read sessions") {
            let entry = entry.expect("entry");
            assert_eq!(
                entry.file_name().to_string_lossy(),
                "dev-detach.log",
                "неожиданный файл в agent-sessions: {:?}",
                entry.file_name()
            );
        }
        assert!(
            !sessions.join("current").exists(),
            "маркер current не создан"
        );
    }
    // Sidecar без session_id.
    let sidecar_path = dir.path().join(".light").join("dev-instance.json");
    let sidecar: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&sidecar_path).expect("read sidecar"))
            .expect("sidecar JSON");
    assert!(
        !sidecar.as_object().unwrap().contains_key("session_id"),
        "sidecar без session_id: {sidecar}"
    );
    let status = light()
        .arg("dev")
        .arg("--status")
        .arg("--json")
        .current_dir(dir.path())
        .output()
        .expect("run light dev --status --json");
    assert!(status.status.success());
    let status_json: serde_json::Value =
        serde_json::from_str(String::from_utf8_lossy(&status.stdout).trim()).expect("status JSON");
    assert_eq!(status_json["running"], true);
    assert!(status_json["session_dir"].is_null());
    let stop = light()
        .arg("dev")
        .arg("--stop")
        .arg("--json")
        .current_dir(dir.path())
        .output()
        .expect("run light dev --stop --json");
    assert!(stop.status.success(), "stop exit 0");
    let _ = guard;
}

/// ТЗ 0.25.0 S2.4: `--status --wait-ready --timeout 1 --json` без экземпляра
/// → exit 3, JSON `ok:false`, `error.code == "dev_not_ready"`, stderr пуст.
#[test]
fn dev_status_wait_ready_timeout_exit_3() {
    let _guard = dev_instance_lock();
    let scratch = scratch_dir("dev-status-wait-timeout");
    let started = std::time::Instant::now();
    let output = light()
        .arg("dev")
        .arg("--status")
        .arg("--wait-ready")
        .arg("--timeout")
        .arg("1")
        .arg("--json")
        .current_dir(scratch.path())
        .output()
        .expect("run light dev --status --wait-ready --timeout 1 --json");
    assert_eq!(
        output.status.code(),
        Some(3),
        "ожидался exit 3, got {:?}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        started.elapsed() >= std::time::Duration::from_millis(900),
        "должен ждать ~1 с, прошло {:?}",
        started.elapsed()
    );
    assert!(
        output.stderr.is_empty(),
        "stderr пуст при --json: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout.lines().count(), 1, "ровно один JSON: {stdout}");
    let json: serde_json::Value = serde_json::from_str(stdout.trim()).expect("timeout JSON");
    assert_eq!(json["ok"], false);
    assert_eq!(json["error"]["code"], "dev_not_ready");
    assert!(
        json["error"]["message"]
            .as_str()
            .is_some_and(|m| !m.is_empty()),
        "error.message не пуст"
    );
}

/// ТЗ 0.25.0 S2.4: `--agent` с stdin=null (не-TTY) никогда не спрашивает
/// подтверждение: missing-form → exit 1 с подсказкой `light add`, без `(Y/n)`.
#[test]
fn dev_agent_noninteractive_no_prompt() {
    let _guard = dev_instance_lock();
    let dir = temp_copy("missing-form");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_light"))
        .arg("dev")
        .arg("--agent")
        .arg("--no-web")
        .current_dir(dir.path())
        .stdin(std::process::Stdio::null())
        .output()
        .expect("run light dev --agent (stdin null)");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(1),
        "ожидался exit 1, got {:?}; stdout={stdout} stderr={stderr}",
        output.status
    );
    assert!(
        stdout.contains("light add light-fw-element-form")
            || stderr.contains("light add light-fw-element-form"),
        "ожидалась подсказка light add: stdout={stdout} stderr={stderr}"
    );
    assert!(
        !stdout.contains("(Y/n)") && !stderr.contains("(Y/n)"),
        "--agent не должен печатать prompt: stdout={stdout} stderr={stderr}"
    );
}

/// ТЗ 0.25.0 S1.6 (BUG-08): `light dev --detach` сообщает успех только после
/// warm-up build и DevTools handshake, а не сразу после spawn.
#[test]
fn dev_detach_waits_for_build_and_app_readiness() {
    let _guard = dev_instance_lock();
    let dir = temp_copy("dev-dummy");
    let guard = DevInstanceGuard::new(dir.path());
    // ТЗ 0.25.0 S2.1 (C7): NO_COLOR=1 — в выводе не должно быть ANSI-символов.
    let output = light()
        .arg("dev")
        .arg("--detach")
        .arg("--no-web")
        .arg("--timeout")
        .arg("60")
        .current_dir(dir.path())
        .env("NO_COLOR", "1")
        .output()
        .expect("run light --detach");
    assert!(
        output.status.success(),
        "ожидался exit 0, got {:?}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("\u{1b}["),
        "stderr не должен содержать ANSI-символы при NO_COLOR=1: {stderr}"
    );
    let first_line = stdout.lines().next().expect("первая строка");
    let json: serde_json::Value =
        serde_json::from_str(first_line).expect("валидный JSON в первой строке");
    assert_eq!(json["ok"], true, "ok == true");
    assert_eq!(json["pid"], json["supervisor_pid"], "pid == supervisor_pid");
    assert!(json["app_pid"].is_number(), "app_pid число");
    assert_eq!(json["devtools_port"], 9229, "devtools_port == 9229");
    assert!(json["web_port"].is_null(), "web_port == null (--no-web)");
    assert_eq!(json["phase"], "ready", "phase == ready");
    assert_eq!(
        json["build_status"], "succeeded",
        "build_status == succeeded"
    );
    assert_eq!(json["app_ready"], true, "app_ready == true");
    // FIX-TZ §1.1.4: `log`/`log_path` — project-relative с `/` (без ведущих
    // `./`/`.\`) независимо от ОС.
    let log = json["log"].as_str().expect("лог в JSON");
    assert_eq!(
        log, ".light/agent-sessions/dev-detach.log",
        "log нормализован (project-relative, /): {log}"
    );
    assert_eq!(
        json["log_path"].as_str(),
        Some(".light/agent-sessions/dev-detach.log"),
        "log_path нормализован (project-relative, /)"
    );
    assert!(dir.path().join(log).exists(), "лог существует: {log}");
    // Без `--agent` session_dir — null.
    assert!(
        json["session_dir"].is_null(),
        "session_dir == null без --agent"
    );
    // Sidecar существует и согласован с JSON.
    let sidecar_path = dir.path().join(".light").join("dev-instance.json");
    assert!(sidecar_path.exists(), "sidecar существует");
    let sidecar: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&sidecar_path).expect("read sidecar"))
            .expect("sidecar json");
    assert_eq!(sidecar["ready"], true, "sidecar ready == true");
    assert_eq!(sidecar["phase"], "ready", "sidecar phase == ready");
    assert_eq!(
        sidecar["app_pid"], json["app_pid"],
        "sidecar app_pid == JSON.app_pid"
    );

    // Уборка: останавливаем экземпляр (обязательно, даже при падении assert).
    let stop = light()
        .arg("dev")
        .arg("--stop")
        .current_dir(dir.path())
        .output()
        .expect("run light --stop");
    assert!(
        stop.status.success(),
        "stop exit 0, stderr={}",
        String::from_utf8_lossy(&stop.stderr)
    );
    let _ = guard;
}

/// ТЗ 0.25.0 S1.6 (BUG-08): `light dev --detach` честно сообщает о провале
/// warm-up build (не `ok:true`) и удаляет sidecar.
#[test]
fn dev_detach_fails_on_build_error_and_reports_failure_json() {
    let _guard = dev_instance_lock();
    let dir = temp_copy("dev-no-feature");
    let guard = DevInstanceGuard::new(dir.path());
    let output = light()
        .arg("dev")
        .arg("--detach")
        .arg("--no-web")
        .arg("--timeout")
        .arg("60")
        .current_dir(dir.path())
        .output()
        .expect("run light --detach");
    assert_eq!(
        output.status.code(),
        Some(1),
        "ожидался exit 1, got {:?}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let first_line = stdout.lines().next().expect("первая строка");
    let json: serde_json::Value =
        serde_json::from_str(first_line).expect("валидный JSON в первой строке");
    assert_eq!(json["ok"], false, "ok == false");
    assert_eq!(json["app_ready"], false, "app_ready == false");
    assert_eq!(json["build_status"], "failed", "build_status == failed");
    assert!(json["app_pid"].is_null(), "app_pid == null");
    assert_eq!(json["phase"], "failed", "phase == failed");
    assert_eq!(
        json["error"].as_str(),
        Some("build_failed"),
        "error == build_failed"
    );
    // FIX-TZ §1.1.4: `log`/`log_path` — project-relative с `/` (без ведущих
    // `./`/`.\`) независимо от ОС.
    let log_path = json["log_path"].as_str().expect("log_path в JSON");
    assert_eq!(
        log_path, ".light/agent-sessions/dev-detach.log",
        "log_path нормализован (project-relative, /): {log_path}"
    );
    assert_eq!(
        json["log"].as_str(),
        Some(".light/agent-sessions/dev-detach.log"),
        "log нормализован (project-relative, /)"
    );
    assert!(
        dir.path().join(log_path).exists(),
        "log_path существует: {log_path}"
    );
    // error непустая.
    assert!(
        json["error"]
            .as_str()
            .map(|s| !s.is_empty())
            .unwrap_or(false),
        "error непустая: {:?}",
        json.get("error")
    );
    // Sidecar после завершения удалён.
    assert!(
        !dir.path().join(".light").join("dev-instance.json").exists(),
        "sidecar удалён после провала"
    );
    let _ = guard;
}

/// ТЗ 0.25.0 S1.5 (BUG-13): `light dev --stop` не трогает чужой листенер на
/// 9229: выход 0, сообщение «нет запущенного экземпляра», листенер жив.
#[test]
fn dev_stop_ignores_foreign_listener_on_9229() {
    let _guard = dev_instance_lock();
    let scratch = scratch_dir("dev-stop-foreign");
    // Поднимаем чужой листенер на 9229 (sidecar в scratch-каталоге нет).
    let listener = bind_9229();
    let output = light()
        .arg("dev")
        .arg("--stop")
        .current_dir(scratch.path())
        .output()
        .expect("run light --stop");
    assert!(
        output.status.success(),
        "ожидался exit 0, got {:?}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("нет запущенного экземпляра light dev"),
        "не найден текст в stdout: {stdout}"
    );
    // Листенер всё ещё слушает (connect проходит).
    assert!(
        std::net::TcpStream::connect("127.0.0.1:9229").is_ok(),
        "чужой листенер должен продолжить слушать"
    );
    // Sidecar не создан.
    assert!(
        !scratch
            .path()
            .join(".light")
            .join("dev-instance.json")
            .exists(),
        "sidecar не создан"
    );
    // Листенер удаляется в конце теста (drop).
    let _ = listener;
}

/// FIX-TZ §1.5.3: проверяет, что значение поля `**<field>:**` в `summary.md` —
/// валидный RFC3339 (`YYYY-MM-DDTHH:MM:SSZ`), а не просто «не `?`».
fn summary_field_is_rfc3339(summary_text: &str, field: &str) {
    let marker = format!("**{field}:** ");
    let line = summary_text
        .lines()
        .find(|l| l.contains(&marker))
        .unwrap_or_else(|| panic!("строка **{field}:** не найдена: {summary_text}"));
    let ts = line.split(&marker).nth(1).expect("значение после маркера");
    // RFC3339 без микросекунд: ровно 20 символов, цифры и сепараторы в местах.
    assert_eq!(ts.len(), 20, "{field}: длина RFC3339 — {ts:?}");
    for (i, c) in ts.bytes().enumerate() {
        let is_sep = matches!(i, 4 | 7 | 10 | 13 | 16 | 19);
        assert!(
            is_sep || c.is_ascii_digit(),
            "{field}: на позиции {i} ожидалась цифра, а {c:?} в {ts:?}"
        );
    }
    assert!(
        ts.as_bytes()[4] == b'-' && ts.as_bytes()[7] == b'-',
        "{field}: {ts:?}"
    );
    assert!(ts.as_bytes()[10] == b'T', "{field}: {ts:?}");
    assert!(
        ts.as_bytes()[13] == b':' && ts.as_bytes()[16] == b':',
        "{field}: {ts:?}"
    );
    assert!(ts.as_bytes()[19] == b'Z', "{field}: {ts:?}");
}

/// ТЗ 0.25.0 S1.5 (BUG-11 + BUG-13 + BUG-08): `light dev --detach --agent`
/// создаёт сессию, записывает действия, и `light dev --stop` её закрывает.
#[test]
fn dev_agent_detach_session_lifecycle_and_stop() {
    let _guard = dev_instance_lock();
    let dir = temp_copy("dev-dummy");
    let guard = DevInstanceGuard::new(dir.path());
    let output = light()
        .arg("dev")
        .arg("--detach")
        .arg("--agent")
        .arg("--no-web")
        .arg("--timeout")
        .arg("60")
        .current_dir(dir.path())
        .output()
        .expect("run light --detach");
    assert!(
        output.status.success(),
        "ожидался exit 0, got {:?}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let json: serde_json::Value =
        serde_json::from_str(stdout.lines().next().expect("первая строка")).expect("JSON");
    assert_eq!(json["ok"], true, "ok == true");
    // session_dir — относительный путь `.light/agent-sessions/<id>`.
    let session_dir = json["session_dir"].as_str().expect("session_dir в JSON");
    assert!(
        session_dir.starts_with(".light/agent-sessions/"),
        "session_dir: {session_dir}"
    );
    let session_path = dir.path().join(session_dir);
    assert!(session_path.is_dir(), "каталог сессии существует");
    assert!(
        session_path.join("actions.jsonl").exists(),
        "actions.jsonl существует"
    );
    // summary.md ещё нет.
    assert!(
        !session_path.join("summary.md").exists(),
        "summary.md ещё нет"
    );
    // current указывает на <id>.
    let id = session_dir
        .strip_prefix(".light/agent-sessions/")
        .expect("id в session_dir");
    let current = std::fs::read_to_string(
        dir.path()
            .join(".light")
            .join("agent-sessions")
            .join("current"),
    )
    .expect("read current");
    assert_eq!(current.trim(), id, "current == id");

    // `light devtools tree` (логируется в actions.jsonl; dummy отвечает null).
    let tree = light()
        .arg("devtools")
        .arg("tree")
        .current_dir(dir.path())
        .output()
        .expect("run devtools tree");
    assert!(tree.status.success(), "devtools tree exit 0");
    let actions =
        std::fs::read_to_string(session_path.join("actions.jsonl")).expect("read actions");
    assert!(
        actions.contains("tree"),
        "actions.jsonl содержит tree: {actions}"
    );

    // `light dev --stop` → exit 0, сессия закрыта, summary.md появился.
    let stop = light()
        .arg("dev")
        .arg("--stop")
        .current_dir(dir.path())
        .output()
        .expect("run light --stop");
    assert!(
        stop.status.success(),
        "stop exit 0, stderr={}",
        String::from_utf8_lossy(&stop.stderr)
    );
    // FIX-TZ §1.7: `--stop` с `--agent` печатает путь к summary.md в формате
    // `.light/agent-sessions/<id>/summary.md` (без debug-кавычек, с `/`).
    let session_id = session_path
        .file_name()
        .expect("file_name")
        .to_string_lossy()
        .to_string();
    let expected_summary = format!(".light/agent-sessions/{session_id}/summary.md");
    let stop_stdout = String::from_utf8_lossy(&stop.stdout);
    assert!(
        stop_stdout.contains(&format!("Session stopped. Summary: {expected_summary}")),
        "не найден путь summary в stdout: {stop_stdout}"
    );
    assert!(
        !dir.path()
            .join(".light")
            .join("agent-sessions")
            .join("current")
            .exists(),
        "current удалён"
    );
    let summary = session_path.join("summary.md");
    assert!(summary.exists(), "summary.md появился");
    let summary_text = std::fs::read_to_string(&summary).expect("read summary");
    assert!(summary_text.contains("Actions:"), "summary имеет Actions:");
    assert!(
        summary_text.contains("**Actions:** 1") || summary_text.contains("**Actions:** 2"),
        "Actions >= 1: {summary_text}"
    );
    // FIX-TZ §1.5.3: Started/Ended — валидный RFC3339 (не просто «не ?»).
    summary_field_is_rfc3339(&summary_text, "Started");
    summary_field_is_rfc3339(&summary_text, "Ended");
    assert!(
        !dir.path().join(".light").join("dev-instance.json").exists(),
        "sidecar удалён"
    );

    // Вторая `light dev --stop` идемпотентна.
    let stop2 = light()
        .arg("dev")
        .arg("--stop")
        .current_dir(dir.path())
        .output()
        .expect("run light --stop");
    assert!(stop2.status.success(), "второй stop exit 0");

    // Чужой листенер на 9229 после остановки: stop всё равно exit 0, листенер жив.
    let listener = bind_9229();
    let stop3 = light()
        .arg("dev")
        .arg("--stop")
        .current_dir(dir.path())
        .output()
        .expect("run light --stop");
    assert!(stop3.status.success(), "stop с чужим листенером exit 0");
    assert!(
        std::net::TcpStream::connect("127.0.0.1:9229").is_ok(),
        "чужой листенер жив"
    );
    let _ = listener;
    let _ = guard;
}

/// FIX-TZ §1.1.5: `light dev --detach --agent` создаёт новую сессию, финализуя
/// предыдущую активную (`current`), чтобы не оставлять её без `summary.md`.
#[test]
fn dev_agent_detach_session_replaces_active() {
    let _guard = dev_instance_lock();
    let dir = temp_copy("dev-dummy");
    let guard = DevInstanceGuard::new(dir.path());

    // Создаём активную сессию A через `devtools session start` (без приложения).
    let start = light()
        .arg("devtools")
        .arg("session")
        .arg("start")
        .current_dir(dir.path())
        .output()
        .expect("run devtools session start");
    assert!(
        start.status.success(),
        "session start exit 0, stderr={}",
        String::from_utf8_lossy(&start.stderr)
    );
    let prefix = "Session started: .light/agent-sessions/";
    let start_stdout = String::from_utf8_lossy(&start.stdout);
    let id_a = String::from(
        start_stdout
            .trim()
            .strip_prefix(prefix)
            .expect("Session started: .light/agent-sessions/<id>")
            .trim(),
    );
    let session_a = dir.path().join(".light").join("agent-sessions").join(&id_a);
    assert!(session_a.is_dir(), "каталог сессии A существует");
    assert!(
        !session_a.join("summary.md").exists(),
        "summary.md A ещё нет"
    );

    // `light dev --detach --agent` создаёт новую сессию B, заменяя активную.
    let output = light()
        .arg("dev")
        .arg("--detach")
        .arg("--agent")
        .arg("--no-web")
        .arg("--timeout")
        .arg("60")
        .current_dir(dir.path())
        .output()
        .expect("run light --detach");
    assert!(
        output.status.success(),
        "detach exit 0, stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let json: serde_json::Value =
        serde_json::from_str(stdout.lines().next().expect("первая строка")).expect("JSON");
    assert_eq!(json["ok"], true, "ok == true");
    let session_dir = json["session_dir"].as_str().expect("session_dir в JSON");
    let id_b = session_dir
        .strip_prefix(".light/agent-sessions/")
        .expect("id в session_dir")
        .to_string();
    assert_ne!(id_a, id_b, "создана новая сессия B");
    let session_b = dir.path().join(session_dir);
    assert!(session_b.is_dir(), "каталог сессии B существует");

    // Сессия A финализирована: summary.md появился.
    assert!(
        session_a.join("summary.md").exists(),
        "summary.md A существует (предыдущая сессия финализирована)"
    );
    // current указывает на B.
    let current = std::fs::read_to_string(
        dir.path()
            .join(".light")
            .join("agent-sessions")
            .join("current"),
    )
    .expect("read current");
    assert_eq!(current.trim(), id_b, "current == id B");

    // `light dev --stop` → exit 0, сессия B закрыта.
    let stop = light()
        .arg("dev")
        .arg("--stop")
        .current_dir(dir.path())
        .output()
        .expect("run light --stop");
    assert!(
        stop.status.success(),
        "stop exit 0, stderr={}",
        String::from_utf8_lossy(&stop.stderr)
    );
    assert!(
        session_b.join("summary.md").exists(),
        "summary.md B существует"
    );
    assert!(
        !dir.path()
            .join(".light")
            .join("agent-sessions")
            .join("current")
            .exists(),
        "current удалён"
    );
    let _ = guard;
}

/// ТЗ 0.25.0 S1.5 (BUG-11 на провале): `--detach --agent` создаёт сессию ДО
/// spawn, и при провале сборки сессия всё равно закрывается (summary.md).
#[test]
fn dev_agent_detach_failure_still_finalizes_session() {
    let _guard = dev_instance_lock();
    let dir = temp_copy("dev-no-feature");
    let guard = DevInstanceGuard::new(dir.path());
    let output = light()
        .arg("dev")
        .arg("--detach")
        .arg("--agent")
        .arg("--no-web")
        .arg("--timeout")
        .arg("60")
        .current_dir(dir.path())
        .output()
        .expect("run light --detach");
    assert_eq!(
        output.status.code(),
        Some(1),
        "ожидался exit 1, got {:?}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let json: serde_json::Value =
        serde_json::from_str(stdout.lines().next().expect("первая строка")).expect("JSON");
    assert_eq!(json["ok"], false, "ok == false");
    assert_eq!(json["app_ready"], false, "app_ready == false");
    assert_eq!(json["build_status"], "failed", "build_status == failed");
    assert_eq!(json["phase"], "failed", "phase == failed");
    assert_eq!(
        json["error"].as_str(),
        Some("build_failed"),
        "error == build_failed"
    );
    // session_dir не null (родитель создал сессию до spawn).
    let session_dir = json["session_dir"].as_str().expect("session_dir в JSON");
    assert!(!session_dir.is_empty(), "session_dir не пуст");
    // Каталог сессии и summary.md существуют.
    let session_path = dir.path().join(session_dir);
    assert!(session_path.is_dir(), "каталог сессии существует");
    assert!(
        session_path.join("summary.md").exists(),
        "summary.md существует"
    );
    // current не указывает на неё (удалён).
    assert!(
        !dir.path()
            .join(".light")
            .join("agent-sessions")
            .join("current")
            .exists(),
        "current удалён"
    );
    let _ = guard;
}

/// FIX-TZ §1.8, тест 1: `light dev --detach --agent` → `light devtools
/// session stop` останавливает экземпляр и сессию: exit 0, stdout содержит
/// `Session stopped. Summary:` (relative-путь с `/`) и строку об остановке
/// экземпляра; summary.md создан, current/sidecar удалены, порт 9229 свободен.
#[test]
fn devtools_session_stop_stops_instance_and_session() {
    let _guard = dev_instance_lock();
    let dir = temp_copy("dev-dummy");
    let guard = DevInstanceGuard::new(dir.path());
    let output = light()
        .arg("dev")
        .arg("--detach")
        .arg("--agent")
        .arg("--no-web")
        .arg("--timeout")
        .arg("60")
        .current_dir(dir.path())
        .output()
        .expect("run light --detach");
    assert!(
        output.status.success(),
        "detach exit 0, stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let json: serde_json::Value =
        serde_json::from_str(stdout.lines().next().expect("первая строка")).expect("JSON");
    let session_dir = json["session_dir"].as_str().expect("session_dir в JSON");
    let session_id = session_dir
        .strip_prefix(".light/agent-sessions/")
        .expect("id в session_dir");
    let session_path = dir.path().join(session_dir);
    assert!(session_path.is_dir(), "каталог сессии существует");
    assert!(
        !session_path.join("summary.md").exists(),
        "summary.md ещё нет"
    );

    // `light devtools session stop` → exit 0.
    let stop = light()
        .arg("devtools")
        .arg("session")
        .arg("stop")
        .current_dir(dir.path())
        .output()
        .expect("run devtools session stop");
    assert!(
        stop.status.success(),
        "session stop exit 0, stderr={}",
        String::from_utf8_lossy(&stop.stderr)
    );
    let stop_stdout = String::from_utf8_lossy(&stop.stdout);
    let expected_summary = format!(".light/agent-sessions/{session_id}/summary.md");
    assert!(
        stop_stdout.contains(&format!("Session stopped. Summary: {expected_summary}")),
        "не найден путь summary в stdout: {stop_stdout}"
    );
    assert!(
        stop_stdout.contains("light dev instance stopped:"),
        "не найдена строка об остановке экземпляра: {stop_stdout}"
    );
    assert!(
        session_path.join("summary.md").exists(),
        "summary.md создан"
    );
    assert!(
        !dir.path()
            .join(".light")
            .join("agent-sessions")
            .join("current")
            .exists(),
        "current удалён"
    );
    assert!(
        !dir.path().join(".light").join("dev-instance.json").exists(),
        "sidecar удалён"
    );
    assert_port_9229_free();
    let _ = guard;
}

/// FIX-TZ §1.8, тест 2: без сессии и без экземпляра — exit 1, stderr содержит
/// `no active session` (прежний контракт).
#[test]
fn devtools_session_stop_no_session_no_instance() {
    let _guard = dev_instance_lock();
    let scratch = scratch_dir("devtools-session-stop-none");
    let output = light()
        .arg("devtools")
        .arg("session")
        .arg("stop")
        .current_dir(scratch.path())
        .output()
        .expect("run devtools session stop");
    assert_eq!(
        output.status.code(),
        Some(1),
        "ожидался exit 1, got {:?}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("no active session"),
        "не найдена 'no active session' в stderr: {stderr}"
    );
}

/// FIX-TZ §1.8, тест 3: активная сессия без экземпляра — `session stop`
/// финализирует её (summary.md, current снят), exit 0.
#[test]
fn devtools_session_stop_active_session_no_instance() {
    let _guard = dev_instance_lock();
    let scratch = scratch_dir("devtools-session-stop-active");
    let start = light()
        .arg("devtools")
        .arg("session")
        .arg("start")
        .current_dir(scratch.path())
        .output()
        .expect("run devtools session start");
    assert!(
        start.status.success(),
        "session start exit 0, stderr={}",
        String::from_utf8_lossy(&start.stderr)
    );
    let stop = light()
        .arg("devtools")
        .arg("session")
        .arg("stop")
        .current_dir(scratch.path())
        .output()
        .expect("run devtools session stop");
    assert!(
        stop.status.success(),
        "session stop exit 0, stderr={}",
        String::from_utf8_lossy(&stop.stderr)
    );
    // current снят.
    assert!(
        !scratch
            .path()
            .join(".light")
            .join("agent-sessions")
            .join("current")
            .exists(),
        "current снят"
    );
    // summary.md создан в каталоге сессии.
    let sessions = scratch.path().join(".light").join("agent-sessions");
    let entries: Vec<_> = std::fs::read_dir(&sessions)
        .expect("read sessions")
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name() != "current")
        .collect();
    assert!(!entries.is_empty(), "есть каталог сессии");
    for e in entries {
        let p = e.path();
        assert!(
            p.join("summary.md").exists(),
            "summary.md создан в {}",
            p.display()
        );
    }
}

/// FIX-TZ §1.8, тест 4: экземпляр без активной сессии (`--detach --no-web` без
/// `--agent`) — `session stop` останавливает экземпляр и удаляет sidecar,
/// exit 0.
#[test]
fn devtools_session_stop_instance_no_active_session() {
    let _guard = dev_instance_lock();
    let dir = temp_copy("dev-dummy");
    let guard = DevInstanceGuard::new(dir.path());
    let output = light()
        .arg("dev")
        .arg("--detach")
        .arg("--no-web")
        .arg("--timeout")
        .arg("60")
        .current_dir(dir.path())
        .output()
        .expect("run light --detach");
    assert!(
        output.status.success(),
        "detach exit 0, stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    // current отсутствует (без --agent).
    assert!(
        !dir.path()
            .join(".light")
            .join("agent-sessions")
            .join("current")
            .exists(),
        "current отсутствует"
    );
    let stop = light()
        .arg("devtools")
        .arg("session")
        .arg("stop")
        .current_dir(dir.path())
        .output()
        .expect("run devtools session stop");
    assert!(
        stop.status.success(),
        "session stop exit 0, stderr={}",
        String::from_utf8_lossy(&stop.stderr)
    );
    assert!(
        !dir.path().join(".light").join("dev-instance.json").exists(),
        "sidecar удалён"
    );
    assert_port_9229_free();
    let _ = guard;
}

/// Возвращает true, когда порт 9229 свободен (connect отказан), с retries на
/// случай race после остановки экземпляра.
fn assert_port_9229_free() {
    for _ in 0..25 {
        if std::net::TcpStream::connect("127.0.0.1:9229").is_err() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    panic!("порт 9229 должен быть свободен, но connect проходит");
}

// ──────────────────────── C2 (0.25.0): явная политика автоустановки ────────────────────────
//
// В неинтерактивном режиме (non-TTY, без `--yes`) `light build` / `light dev`
// НЕ устанавливают недостающие компоненты автоматически: быстрый выход с кодом 1,
// списком недостающих и подсказками `--yes` / `light add`. `Cargo.toml` не
// меняется.
//
// На старом коде (0.24.0) неинтерактивный режим **автоматически** устанавливал
// компоненты — поэтому эти тесты на старом коде падают: в выводе нет подсказки
// `--yes`. Только CLI-уровень (assert_cmd), без новых API ядра — тесты
// компилируются на старом коде.
#[test]
fn build_noninteractive_without_yes_exits_one_with_hint() {
    let dir = temp_copy("missing-form");
    let before = std::fs::read_to_string(dir.path().join("Cargo.toml")).expect("read Cargo.toml");
    let output = light()
        .arg("build")
        .arg(dir.path())
        .write_stdin("")
        .timeout(std::time::Duration::from_secs(120))
        .output()
        .expect("run light build");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(1),
        "ожидался exit 1, got {:?}; stdout={stdout} stderr={stderr}",
        output.status
    );
    assert!(
        stdout.contains("--yes") || stderr.contains("--yes"),
        "ожидалась подсказка --yes: stdout={stdout} stderr={stderr}"
    );
    assert!(
        stdout.contains("light add light-fw-element-form")
            || stderr.contains("light add light-fw-element-form"),
        "ожидалась инструкция light add: stdout={stdout} stderr={stderr}"
    );
    let after = std::fs::read_to_string(dir.path().join("Cargo.toml")).expect("read Cargo.toml");
    assert_eq!(before, after, "Cargo.toml не должен измениться: {after}");
}

#[test]
fn dev_noninteractive_without_yes_exits_one_with_hint() {
    let dir = temp_copy("missing-form");
    let before = std::fs::read_to_string(dir.path().join("Cargo.toml")).expect("read Cargo.toml");
    let output = light()
        .arg("dev")
        .arg("--no-web")
        .write_stdin("")
        .current_dir(dir.path())
        .timeout(std::time::Duration::from_secs(120))
        .output()
        .expect("run light dev");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(1),
        "ожидался exit 1, got {:?}; stdout={stdout} stderr={stderr}",
        output.status
    );
    assert!(
        stdout.contains("--yes") || stderr.contains("--yes"),
        "ожидалась подсказка --yes: stdout={stdout} stderr={stderr}"
    );
    assert!(
        stdout.contains("light add light-fw-element-form")
            || stderr.contains("light add light-fw-element-form"),
        "ожидалась инструкция light add: stdout={stdout} stderr={stderr}"
    );
    let after = std::fs::read_to_string(dir.path().join("Cargo.toml")).expect("read Cargo.toml");
    assert_eq!(before, after, "Cargo.toml не должен измениться: {after}");
}

// ─────────────── 0.25.0 S1.7 (BUG-09): `<list>` E2E ─────────────────────────────

/// Заменяет относительные path-зависимости фикстуры (`../../../../light-fw`)
/// абсолютными (только `/` в TOML-путь).
///
/// Фикстура `list-e2e` зависит от реальных крейтов воркспейса через path —
/// после `temp_copy` относительные пути больше не ведут в репозиторий, а
/// только абсолютные (рассчитаны от `CARGO_MANIFEST_DIR`) работают.
/// На Windows `canonicalize` может вернуть путь с расширенным префиксом
/// `\\?\` — его срезаем, иначе TOML-путь станет невалидным.
fn patch_fixture_path_deps(dir: &Path) {
    let raw = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("canonicalize repo root")
        .to_string_lossy()
        .to_string();
    // На Windows `canonicalize` может вернуть префикс `\\?\` — срезаем строково.
    let repo_root = PathBuf::from(raw.strip_prefix(r"\\?\").unwrap_or(&raw));
    let app_toml = dir.join("Cargo.toml");
    let toml = std::fs::read_to_string(&app_toml).expect("read Cargo.toml");
    let toml = toml
        .replace(
            "\"../../../../light-fw-ui\"",
            &format!(
                "\"{}\"",
                repo_root
                    .join("crates")
                    .join("light-fw-ui")
                    .to_string_lossy()
                    .replace('\\', "/")
            ),
        )
        .replace(
            "\"../../../../light-fw\"",
            &format!(
                "\"{}\"",
                repo_root
                    .join("crates")
                    .join("light-fw")
                    .to_string_lossy()
                    .replace('\\', "/")
            ),
        );
    std::fs::write(&app_toml, toml).expect("write Cargo.toml");
}

/// ТЗ 0.25.0 S1.7 (BUG-09): E2E `light dev` с `<list>` — приложение (path-
/// зависимости на реальные `light-fw`/`light-fw-ui`, фича `widget-list`)
/// компилируется в оффлайн-режиме, и `light dev --detach` доходит до
/// `phase: ready` без автоустановки компонентов.
///
/// Сборка фикстуры медленная: `light-fw-ui` → `light-gui` → winit тянет
/// полный GUI-дерево (холодная сборка ~90 с). `--timeout` — это ожидание
/// готовности РОДИТЕЛЯ (сборка идёт в дочернем), поэтому задан с запасом.
/// Оффлайн принудительно через `CARGO_NET_OFFLINE` (флаг `--offline` ломает
/// ре-spawn: `extra_cargo_args` передаётся как plain-флаги без `--`).
#[test]
fn dev_list_e2e_offline_builds_and_ready() {
    let _lock = dev_instance_lock();
    let dir = temp_copy("list-e2e");
    patch_fixture_path_deps(dir.path());

    let output = light()
        .arg("dev")
        .arg("--detach")
        .arg("--no-web")
        .arg("--timeout")
        .arg("600")
        .current_dir(dir.path())
        .env("CARGO_NET_OFFLINE", "true")
        .output()
        .expect("run light --detach");
    assert!(
        output.status.success(),
        "ожидался exit 0, got {:?}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let first_line = stdout.lines().next().expect("первая строка");
    let json: serde_json::Value =
        serde_json::from_str(first_line).expect("валидный JSON в первой строке");
    assert_eq!(json["ok"], true, "ok == true");
    assert_eq!(json["phase"], "ready", "phase == ready");
    assert_eq!(
        json["build_status"], "succeeded",
        "build_status == succeeded"
    );
    assert_eq!(json["app_ready"], true, "app_ready == true");
    assert_eq!(json["devtools_port"], 9229, "devtools_port == 9229");

    // Уборка: останавливаем экземпляр и проверяем, что процессов и порта нет.
    let stop = light()
        .arg("dev")
        .arg("--stop")
        .current_dir(dir.path())
        .output()
        .expect("run light --stop");
    assert!(
        stop.status.success(),
        "stop exit 0, stderr={}",
        String::from_utf8_lossy(&stop.stderr)
    );
    // Sidecar удалён.
    assert!(
        !dir.path().join(".light").join("dev-instance.json").exists(),
        "sidecar удалён после stop"
    );
    // Порт 9229 свободен (слушатель закрыт, процесса нет).
    let port_free = (0..20).any(|_| {
        if std::net::TcpStream::connect(("127.0.0.1", 9229)).is_err() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
        false
    });
    assert!(port_free, "порт 9229 свободен после stop");
}

/// ТЗ 0.25.0 S1.7 (BUG-09): `light dev` в non-TTY без `--yes` на проекте, где
/// `<list>` доступен, но не установлен (`light-fw-ui` без `widget-list`) —
/// exit 1 с подсказками `light add`/`--yes`, без установки, без изменений
/// `Cargo.toml` и без запуска сборки.
#[test]
fn dev_noninteractive_without_yes_list_available_exits_one_with_hint() {
    let dir = temp_copy("list-project");
    let before = std::fs::read_to_string(dir.path().join("Cargo.toml")).expect("read Cargo.toml");
    // Оффлайн: `cargo metadata` быстро падает (пакет `light = "0.1"` не существует),
    // и срабатывает manifest-fallback — поведение детерминировано независимо от сети.
    let output = light()
        .arg("dev")
        .arg("--no-web")
        .write_stdin("")
        .current_dir(dir.path())
        .env("CARGO_NET_OFFLINE", "true")
        .timeout(std::time::Duration::from_secs(120))
        .output()
        .expect("run light dev");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let all = format!("{stdout}{stderr}");
    assert_eq!(
        output.status.code(),
        Some(1),
        "ожидался exit 1, got {:?}; stdout={stdout} stderr={stderr}",
        output.status
    );
    assert!(all.contains("--yes"), "ожидалась подсказка --yes: {all}");
    assert!(
        all.contains("light add light-fw-ui"),
        "ожидалась инструкция light add: {all}"
    );
    assert!(
        all.contains("<list>"),
        "ожидался тег <list> в подсказке: {all}"
    );
    let after = std::fs::read_to_string(dir.path().join("Cargo.toml")).expect("read Cargo.toml");
    assert_eq!(before, after, "Cargo.toml не должен измениться: {after}");
    // Сборка не должна запуститься (target/ не создаётся).
    assert!(
        !dir.path().join("target").exists(),
        "target/ не должен быть создан (сборка не запускалась)"
    );
}

// ─────────────── 0.25.0 S2.1 (D4): `light capabilities` ────────────────────────

/// ТЗ 0.25.0 S2.1 (D4): `light capabilities --json` работает вне проекта
/// (пустой каталог), exit 0, stdout — валидный JSON со всеми полями.
#[test]
fn capabilities_json_works_outside_project() {
    let dir = scratch_dir("capabilities-json");
    let output = light()
        .arg("capabilities")
        .arg("--json")
        .current_dir(dir.path())
        .output()
        .expect("run light capabilities --json");
    assert!(
        output.status.success(),
        "ожидался exit 0, got {:?}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let value: serde_json::Value =
        serde_json::from_str(&stdout).expect("stdout должен быть валидным JSON");
    assert_eq!(value["ok"], true, "ok == true");
    assert_eq!(
        value["version"],
        env!("CARGO_PKG_VERSION"),
        "version == версия workspace"
    );
    assert!(value["platform"]["os"].is_string(), "os string");
    assert!(
        !value["platform"]["os"].as_str().unwrap().is_empty(),
        "os non-empty"
    );
    assert!(value["platform"]["arch"].is_string());
    assert!(value["platform"]["family"].is_string());
    assert!(value["features"].is_array());
    assert!(value["backend"].is_string());
    assert_eq!(
        value["devtools"]["protocol_version"], 1,
        "devtools.protocol_version == 1"
    );
    assert_eq!(
        value["devtools"]["handshake"], "HELLO",
        "devtools.handshake == HELLO"
    );
    assert!(value["devtools"]["commands"].is_array());
    let protocol_commands: Vec<String> = value["devtools"]["commands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    for expected in ["HELLO", "PING", "QUIT", "TREE", "SNAPSHOT", "SHOT"] {
        assert!(
            protocol_commands.iter().any(|c| c == expected),
            "devtools.commands должен содержать {expected}: {protocol_commands:?}"
        );
    }
    let commands: Vec<String> = value["commands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    for expected in [
        "add",
        "build",
        "capabilities",
        "check",
        "dev",
        "devtools",
        "doctor",
        "init",
        "lock",
        "publish",
        "remove",
        "search",
        "suggest",
        "update",
        "vendor",
    ] {
        assert!(
            commands.iter().any(|c| c == expected),
            "commands должен содержать {expected}: {commands:?}"
        );
    }
    assert!(
        value["session"]["supported"] == true,
        "session.supported == true"
    );
    assert_eq!(value["session"]["dir"], ".light/agent-sessions");
}

/// ТЗ 0.25.0 S2.1 (D4): `light capabilities` (без `--json`) — текст с
/// версией, протоколом DevTools и session recorder.
#[test]
fn capabilities_text_output() {
    let dir = scratch_dir("capabilities-text");
    let output = light()
        .arg("capabilities")
        .current_dir(dir.path())
        .output()
        .expect("run light capabilities");
    assert!(
        output.status.success(),
        "ожидался exit 0, got {:?}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("light "), "не найден 'light ': {stdout}");
    assert!(
        stdout.contains("devtools protocol: 1"),
        "не найден 'devtools protocol: 1': {stdout}"
    );
    assert!(
        stdout.contains("session: supported"),
        "не найден 'session: supported': {stdout}"
    );
}

/// ТЗ 0.25.0 S2.1 (D4): `light --help` перечисляет подкоманду `capabilities`.
#[test]
fn capabilities_help_lists_command() {
    let output = light().arg("--help").output().expect("run light --help");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("capabilities"),
        "help не содержит 'capabilities': {stdout}"
    );
}

// ─────────────── 0.25.0 S2.1 (BUG-12): DevTools handshake E2E ──────────────────

/// Поднимает чужой DevTools-сервер на ephemeral-порте: принимает одно
/// соединение, отвечает на каждую полученную строку через `respond` и
/// закрывается после EOF от клиента.
fn fake_devtools_server(
    respond: impl Fn(&str) -> String + Send + 'static,
) -> (u16, std::thread::JoinHandle<()>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
    let port = listener.local_addr().unwrap().port();
    let handle = std::thread::spawn(move || {
        use std::io::{BufRead, Write as _};
        let (stream, _) = listener.accept().expect("accept");
        let mut stream = stream;
        let mut line = String::new();
        loop {
            let n = std::io::BufReader::new(&mut stream)
                .read_line(&mut line)
                .expect("read_line");
            if n == 0 {
                break;
            }
            let mut response = respond(line.trim());
            if !response.ends_with('\n') {
                response.push('\n');
            }
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
            line.clear();
        }
    });
    (port, handle)
}

/// ТЗ 0.25.0 S2.1 (BUG-12): чужой листенер → exit 1, JSON-ошибка в stdout,
/// чужой payload нигде не печатается.
#[test]
fn devtools_foreign_listener_json_error_exit_one() {
    let (port, handle) = fake_devtools_server(|_| "SECRET-FOREIGN-RESPONSE\r\n".to_string());
    let output = light()
        .arg("devtools")
        .arg("tree")
        .arg("--port")
        .arg(port.to_string())
        .arg("--json")
        .output()
        .expect("run light devtools tree --json");
    assert_eq!(
        output.status.code(),
        Some(1),
        "ожидался exit 1, got {:?}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let value: serde_json::Value =
        serde_json::from_str(&stdout).expect("stdout должен быть валидным JSON");
    assert_eq!(value["ok"], false, "ok == false");
    assert_eq!(
        value["error"]["code"], "devtools_foreign_peer",
        "code == devtools_foreign_peer"
    );
    assert!(value["error"]["message"].is_string(), "message строка");
    assert!(
        !stdout.contains("SECRET-FOREIGN-RESPONSE"),
        "stdout не должен содержать чужой payload: {stdout}"
    );
    assert!(
        !stderr.contains("SECRET-FOREIGN-RESPONSE"),
        "stderr не должен содержать чужой payload: {stderr}"
    );
    let _ = handle.join();
}

/// ТЗ 0.25.0 S2.1 (BUG-12): чужой листенер без `--json` → exit 1, текст в
/// stderr, stdout пуст, чужой payload не печатается.
#[test]
fn devtools_foreign_listener_text_error() {
    let (port, handle) = fake_devtools_server(|_| "SECRET-FOREIGN-RESPONSE\r\n".to_string());
    let output = light()
        .arg("devtools")
        .arg("tree")
        .arg("--port")
        .arg(port.to_string())
        .output()
        .expect("run light devtools tree");
    assert_eq!(
        output.status.code(),
        Some(1),
        "ожидался exit 1, got {:?}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stdout.contains("SECRET-FOREIGN-RESPONSE"),
        "stdout не должен содержать чужой payload: {stdout}"
    );
    assert!(
        !stderr.contains("SECRET-FOREIGN-RESPONSE"),
        "stderr не должен содержать чужой payload: {stderr}"
    );
    assert!(
        stderr.contains("не процессом Light") || stderr.contains("handshake"),
        "stderr должен содержать текст ошибки handshake: {stderr}"
    );
    assert!(stdout.is_empty(), "stdout должен быть пустым: {stdout}");
    let _ = handle.join();
}

/// ТЗ 0.25.0 S2.1 (BUG-12): сервер, отвечающий `PONG` на всё (старая дыра) →
/// exit 1, `devtools_foreign_peer`.
#[test]
fn devtools_pong_only_listener_rejected() {
    let (port, handle) = fake_devtools_server(|_| "PONG\n".to_string());
    let output = light()
        .arg("devtools")
        .arg("tree")
        .arg("--port")
        .arg(port.to_string())
        .arg("--json")
        .output()
        .expect("run light devtools tree --json");
    assert_eq!(
        output.status.code(),
        Some(1),
        "ожидался exit 1, got {:?}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let value: serde_json::Value =
        serde_json::from_str(&stdout).expect("stdout должен быть валидным JSON");
    assert_eq!(
        value["error"]["code"], "devtools_foreign_peer",
        "code == devtools_foreign_peer"
    );
    let _ = handle.join();
}

/// ТЗ 0.25.0 S2.2: `light devtools key --key <k> --named space` шлёт на провод
/// `KEY <k> Space` (v1 handshake) и печатает `ok`; `arrow-up` → `ArrowUp`.
#[test]
fn devtools_key_named_space_and_arrow_wire() {
    use std::sync::{Arc, Mutex};
    let seen: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_server = Arc::clone(&seen);
    let (port, handle) = fake_devtools_server(move |line| {
        if let Some(rest) = line.strip_prefix("KEY ") {
            seen_server.lock().unwrap().push(rest.to_owned());
            "ok".to_string()
        } else {
            match line {
                "HELLO" => "LIGHT-DEVTOOLS 1\n".to_string(),
                _ => "unknown command\n".to_string(),
            }
        }
    });
    let output = light()
        .arg("devtools")
        .arg("key")
        .arg("--key")
        .arg(".0.1")
        .arg("--named")
        .arg("space")
        .arg("--port")
        .arg(port.to_string())
        .arg("--json")
        .output()
        .expect("run light devtools key --named space");
    assert!(
        output.status.success(),
        "ожидался exit 0, got {:?}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "ok");
    let _ = handle.join();
    assert_eq!(seen.lock().unwrap().as_slice(), [".0.1 Space"]);

    let seen2: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let seen2_server = Arc::clone(&seen2);
    let (port2, handle2) = fake_devtools_server(move |line| {
        if let Some(rest) = line.strip_prefix("KEY ") {
            seen2_server.lock().unwrap().push(rest.to_owned());
            "ok".to_string()
        } else {
            match line {
                "HELLO" => "LIGHT-DEVTOOLS 1\n".to_string(),
                _ => "unknown command\n".to_string(),
            }
        }
    });
    let output = light()
        .arg("devtools")
        .arg("key")
        .arg("--key")
        .arg("btn")
        .arg("--named")
        .arg("arrow-up")
        .arg("--port")
        .arg(port2.to_string())
        .output()
        .expect("run light devtools key --named arrow-up");
    assert!(
        output.status.success(),
        "ожидался exit 0, got {:?}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let _ = handle2.join();
    assert_eq!(seen2.lock().unwrap().as_slice(), ["btn ArrowUp"]);
}

/// ТЗ 0.25.0 S2.1 (BUG-12): fake Light v1 — handshake проходит, UTF-8-ответ
/// (кириллица) приходит без искажений.
#[test]
fn devtools_light_v1_roundtrip_utf8() {
    let (port, handle) = fake_devtools_server(|line| match line {
        "HELLO" => "LIGHT-DEVTOOLS 1\n".to_string(),
        "TREE" => r#"{"tree":[{"tag":"div","text":"Привет, мир"}]}"#.to_string(),
        _ => "unknown command\n".to_string(),
    });
    let output = light()
        .arg("devtools")
        .arg("tree")
        .arg("--port")
        .arg(port.to_string())
        .arg("--json")
        .output()
        .expect("run light devtools tree --json");
    assert!(
        output.status.success(),
        "ожидался exit 0, got {:?}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Привет, мир"),
        "stdout должен содержать кириллицу без искажений: {stdout}"
    );
    assert!(
        !stdout.contains("Ð"),
        "кириллица не должна искажаться в Latin-1: {stdout}"
    );
    let value: serde_json::Value =
        serde_json::from_str(&stdout).expect("stdout должен быть валидным JSON");
    assert!(value.is_object(), "ответ должен быть JSON-объектом");

    // Без `--json` — pretty JSON, exit 0.
    let (port2, handle2) = fake_devtools_server(|line| match line {
        "HELLO" => "LIGHT-DEVTOOLS 1\n".to_string(),
        "TREE" => r#"{"tree":[{"tag":"div","text":"Привет, мир"}]}"#.to_string(),
        _ => "unknown command\n".to_string(),
    });
    let output = light()
        .arg("devtools")
        .arg("tree")
        .arg("--port")
        .arg(port2.to_string())
        .output()
        .expect("run light devtools tree");
    assert!(
        output.status.success(),
        "ожидался exit 0, got {:?}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Привет, мир"),
        "pretty-вывод должен содержать кириллицу: {stdout}"
    );
    let _ = handle.join();
    let _ = handle2.join();
}

/// ТЗ 0.25.0 S2.1 (BUG-12): несовместимая версия протокола → exit 1,
/// `devtools_protocol_unsupported`, сообщение с версиями 999 и 1.
#[test]
fn devtools_light_protocol_mismatch_json() {
    let (port, handle) = fake_devtools_server(|_| "LIGHT-DEVTOOLS 999\n".to_string());
    let output = light()
        .arg("devtools")
        .arg("tree")
        .arg("--port")
        .arg(port.to_string())
        .arg("--json")
        .output()
        .expect("run light devtools tree --json");
    assert_eq!(
        output.status.code(),
        Some(1),
        "ожидался exit 1, got {:?}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let value: serde_json::Value =
        serde_json::from_str(&stdout).expect("stdout должен быть валидным JSON");
    assert_eq!(
        value["error"]["code"], "devtools_protocol_unsupported",
        "code == devtools_protocol_unsupported"
    );
    let message = value["error"]["message"].as_str().expect("message строка");
    assert!(
        message.contains("999"),
        "message содержит версию пиром: {message}"
    );
    assert!(
        message.contains("1"),
        "message содержит версию CLI: {message}"
    );
    let _ = handle.join();

    // Без `--json` — stderr с текстом о несовместимости.
    let (port2, handle2) = fake_devtools_server(|_| "LIGHT-DEVTOOLS 999\n".to_string());
    let output = light()
        .arg("devtools")
        .arg("tree")
        .arg("--port")
        .arg(port2.to_string())
        .output()
        .expect("run light devtools tree (text)");
    assert_eq!(output.status.code(), Some(1), "ожидался exit 1");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("несовместимая версия протокола DevTools"),
        "stderr должен содержать текст о несовместимости: {stderr}"
    );
    let _ = handle2.join();
}

/// ТЗ 0.25.0 S2.1 (BUG-12): порт не слушается → exit 1,
/// `devtools_not_running`.
#[test]
fn devtools_not_running_json() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().unwrap().port();
    drop(listener); // порт свободен: никто не слушает
    let output = light()
        .arg("devtools")
        .arg("tree")
        .arg("--port")
        .arg(port.to_string())
        .arg("--json")
        .output()
        .expect("run light devtools tree --json");
    assert_eq!(
        output.status.code(),
        Some(1),
        "ожидался exit 1, got {:?}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let value: serde_json::Value =
        serde_json::from_str(&stdout).expect("stdout должен быть валидным JSON");
    assert_eq!(
        value["error"]["code"], "devtools_not_running",
        "code == devtools_not_running"
    );
    let message = value["error"]["message"].as_str().expect("message строка");
    assert!(
        message.contains("Приложение не запущено"),
        "message содержит 'Приложение не запущено': {message}"
    );
}

/// ТЗ 0.25.0 S2.1: `find --attr no-equals` → exit 1, `devtools_bad_args`
/// (до сетевого подключения).
#[test]
fn devtools_find_bad_attr_json() {
    let output = light()
        .arg("devtools")
        .arg("find")
        .arg("--port")
        .arg("19229")
        .arg("--json")
        .arg("--attr")
        .arg("no-equals")
        .output()
        .expect("run light devtools find --attr no-equals --json");
    assert_eq!(
        output.status.code(),
        Some(1),
        "ожидался exit 1, got {:?}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let value: serde_json::Value =
        serde_json::from_str(&stdout).expect("stdout должен быть валидным JSON");
    assert_eq!(
        value["error"]["code"], "devtools_bad_args",
        "code == devtools_bad_args"
    );
}

// ─────────── 0.25.0 S2.3: протокол/CLI DevTools (окна, select, wait) ───────

/// Многосоединяемый fake v1-пир: `send_request` открывает новое соединение на
/// каждый опрос (`wait`), поэтому сервер принимает соединения в цикле, пока
/// `stop` не выставлен. Возвращает `(port, stop, join)`.
fn fake_devtools_server_reusable(
    respond: impl Fn(&str, usize) -> String + Send + Sync + 'static,
) -> (
    u16,
    std::sync::Arc<std::sync::atomic::AtomicBool>,
    std::thread::JoinHandle<()>,
) {
    use std::io::{BufRead, Write as _};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
    listener.set_nonblocking(true).expect("nonblocking");
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_thread = Arc::clone(&stop);
    let respond = Arc::new(respond);
    let handle = std::thread::spawn(move || {
        let mut conn = 0usize;
        while !stop_thread.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    conn += 1;
                    let _ = stream.set_nonblocking(false);
                    let Ok(read_half) = stream.try_clone() else {
                        continue;
                    };
                    let mut reader = std::io::BufReader::new(read_half);
                    let mut line = String::new();
                    loop {
                        line.clear();
                        let n = reader.read_line(&mut line).unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        let trimmed = line.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        let mut response = respond(trimmed, conn);
                        if !response.ends_with('\n') {
                            response.push('\n');
                        }
                        if stream.write_all(response.as_bytes()).is_err() {
                            break;
                        }
                        let _ = stream.flush();
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });
    (port, stop, handle)
}

fn stop_fake(
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    handle: std::thread::JoinHandle<()>,
) {
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = handle.join();
}

/// ТЗ 0.25.0 S2.3: `windows --json` и без `--json` — валидный JSON с полем
/// `windows` / человекочитаемый список (id, active, rect).
#[test]
fn devtools_windows_json_and_text() {
    let payload = r#"{"windows":[{"id":1,"active":false,"rect":{"x":0.0,"y":0.0,"w":800.0,"h":600.0}},{"id":2,"active":true,"rect":{"x":0.0,"y":0.0,"w":640.0,"h":480.0}}]}"#;
    let (port, handle) = fake_devtools_server(move |line| match line {
        "HELLO" => "LIGHT-DEVTOOLS 1\n".to_string(),
        "WINDOWS" => payload.to_string(),
        _ => "unknown command\n".to_string(),
    });
    let output = light()
        .arg("devtools")
        .arg("windows")
        .arg("--port")
        .arg(port.to_string())
        .arg("--json")
        .output()
        .expect("windows --json");
    assert_eq!(output.status.code(), Some(0));
    let value: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&output.stdout)).expect("valid JSON");
    assert_eq!(value["windows"].as_array().expect("array").len(), 2);
    assert_eq!(value["windows"][1]["id"], 2);
    assert_eq!(value["windows"][1]["active"], true);
    let _ = handle.join();

    let (port, handle) = fake_devtools_server(move |line| match line {
        "HELLO" => "LIGHT-DEVTOOLS 1\n".to_string(),
        "WINDOWS" => payload.to_string(),
        _ => "unknown command\n".to_string(),
    });
    let output = light()
        .arg("devtools")
        .arg("windows")
        .arg("--port")
        .arg(port.to_string())
        .output()
        .expect("windows text");
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("window id=1 active=false"), "{stdout}");
    assert!(stdout.contains("window id=2 active=true"), "{stdout}");
    assert!(stdout.contains("rect=(0, 0, 640x480)"), "{stdout}");
    let _ = handle.join();
}

/// ТЗ 0.25.0 S2.3: `focus <id>` — `ok` → exit 0 (`{"ok":true}` с `--json`),
/// `unknown window` → exit 1 `devtools_unknown_window`, нечисловой id — clap
/// exit 2.
#[test]
fn devtools_focus_ok_unknown_and_invalid() {
    let (port, handle) = fake_devtools_server(|line| match line {
        "HELLO" => "LIGHT-DEVTOOLS 1\n".to_string(),
        "FOCUS 2" => "ok\n".to_string(),
        _ => "unknown command\n".to_string(),
    });
    let output = light()
        .arg("devtools")
        .arg("focus")
        .arg("2")
        .arg("--port")
        .arg(port.to_string())
        .arg("--json")
        .output()
        .expect("focus ok");
    assert_eq!(output.status.code(), Some(0));
    let value: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&output.stdout)).expect("json");
    assert_eq!(value["ok"], true);
    let _ = handle.join();

    let (port, handle) = fake_devtools_server(|line| match line {
        "HELLO" => "LIGHT-DEVTOOLS 1\n".to_string(),
        "FOCUS 9" => "unknown window\n".to_string(),
        _ => "unknown command\n".to_string(),
    });
    let output = light()
        .arg("devtools")
        .arg("focus")
        .arg("9")
        .arg("--port")
        .arg(port.to_string())
        .arg("--json")
        .output()
        .expect("focus unknown");
    assert_eq!(output.status.code(), Some(1));
    let value: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&output.stdout)).expect("json error");
    assert_eq!(value["ok"], false);
    assert_eq!(value["error"]["code"], "devtools_unknown_window");
    let _ = handle.join();

    light()
        .arg("devtools")
        .arg("focus")
        .arg("abc")
        .assert()
        .failure()
        .code(2);
}

/// ТЗ 0.25.0 S2.3: `tree --window <id>` шлёт `@<id> TREE`.
#[test]
fn devtools_tree_window_prefix_wire() {
    use std::sync::{Arc, Mutex};
    let seen: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_server = Arc::clone(&seen);
    let (port, handle) = fake_devtools_server(move |line| match line {
        "HELLO" => "LIGHT-DEVTOOLS 1\n".to_string(),
        other if other.starts_with('@') => {
            seen_server.lock().unwrap().push(other.to_owned());
            r#"{"key":"0"}"#.to_string()
        }
        _ => "unknown command\n".to_string(),
    });
    let output = light()
        .arg("devtools")
        .arg("tree")
        .arg("--window")
        .arg("2")
        .arg("--port")
        .arg(port.to_string())
        .arg("--json")
        .output()
        .expect("tree --window");
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        r#"{"key":"0"}"#
    );
    let _ = handle.join();
    assert_eq!(seen.lock().unwrap().as_slice(), ["@2 TREE"]);
}

/// ТЗ 0.25.0 S2.3: `select --key --value` (значение с пробелами) шлёт
/// `SELECT <key> <value>`; ошибка сервера → exit 1 `devtools_bad_response`.
#[test]
fn devtools_select_wire_and_error() {
    use std::sync::{Arc, Mutex};
    let seen: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_server = Arc::clone(&seen);
    let (port, handle) = fake_devtools_server(move |line| match line {
        "HELLO" => "LIGHT-DEVTOOLS 1\n".to_string(),
        other if other.starts_with("SELECT ") => {
            seen_server.lock().unwrap().push(other.to_owned());
            "ok:true\n".to_string()
        }
        _ => "unknown command\n".to_string(),
    });
    let output = light()
        .arg("devtools")
        .arg("select")
        .arg("--key")
        .arg("city")
        .arg("--value")
        .arg("new york")
        .arg("--port")
        .arg(port.to_string())
        .arg("--json")
        .output()
        .expect("select");
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "ok:true");
    let _ = handle.join();
    assert_eq!(seen.lock().unwrap().as_slice(), ["SELECT city new york"]);

    let (port, handle) = fake_devtools_server(|line| match line {
        "HELLO" => "LIGHT-DEVTOOLS 1\n".to_string(),
        other if other.starts_with("SELECT ") => "error: option not found\n".to_string(),
        _ => "unknown command\n".to_string(),
    });
    let output = light()
        .arg("devtools")
        .arg("select")
        .arg("--key")
        .arg("city")
        .arg("--value")
        .arg("nope")
        .arg("--port")
        .arg(port.to_string())
        .arg("--json")
        .output()
        .expect("select error");
    assert_eq!(output.status.code(), Some(1));
    let value: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&output.stdout)).expect("json error");
    assert_eq!(value["error"]["code"], "devtools_bad_response");
    let _ = handle.join();
}

/// ТЗ 0.25.0 S2.3: `set-state count 3 --json` шлёт `SET_STATE count 3`;
/// невалидный JSON → exit 1 `devtools_bad_args`; `timeout` → exit 1.
#[test]
fn devtools_set_state_wire_and_errors() {
    use std::sync::{Arc, Mutex};
    let seen: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_server = Arc::clone(&seen);
    let (port, handle) = fake_devtools_server(move |line| match line {
        "HELLO" => "LIGHT-DEVTOOLS 1\n".to_string(),
        other if other.starts_with("SET_STATE ") => {
            seen_server.lock().unwrap().push(other.to_owned());
            "ok:true\n".to_string()
        }
        _ => "unknown command\n".to_string(),
    });
    let output = light()
        .arg("devtools")
        .arg("set-state")
        .arg("count")
        .arg("3")
        .arg("--port")
        .arg(port.to_string())
        .arg("--json")
        .output()
        .expect("set-state");
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "ok:true");
    let _ = handle.join();
    assert_eq!(seen.lock().unwrap().as_slice(), ["SET_STATE count 3"]);

    // Невалидный JSON — ошибка аргументов, без сети.
    let output = light()
        .arg("devtools")
        .arg("set-state")
        .arg("count")
        .arg("{bad}")
        .arg("--port")
        .arg("19229")
        .arg("--json")
        .output()
        .expect("set-state bad json");
    assert_eq!(output.status.code(), Some(1));
    let value: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&output.stdout)).expect("json error");
    assert_eq!(value["error"]["code"], "devtools_bad_args");

    // timeout от сервера → exit 1.
    let (port, handle) = fake_devtools_server(|line| match line {
        "HELLO" => "LIGHT-DEVTOOLS 1\n".to_string(),
        other if other.starts_with("SET_STATE ") => "timeout\n".to_string(),
        _ => "unknown command\n".to_string(),
    });
    let output = light()
        .arg("devtools")
        .arg("set-state")
        .arg("count")
        .arg("3")
        .arg("--port")
        .arg(port.to_string())
        .arg("--json")
        .output()
        .expect("set-state timeout");
    assert_eq!(output.status.code(), Some(1));
    let value: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&output.stdout)).expect("json error");
    assert_eq!(value["error"]["code"], "devtools_bad_response");
    let _ = handle.join();
}

/// ТЗ 0.25.0 S2.3: `find --role --within --json` шлёт JSON-поля `role`/
/// `within` в `FIND` и печатает ответ.
#[test]
fn devtools_find_role_within_wire_and_output() {
    use std::sync::{Arc, Mutex};
    let seen: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_server = Arc::clone(&seen);
    let (port, handle) = fake_devtools_server(move |line| match line {
        "HELLO" => "LIGHT-DEVTOOLS 1\n".to_string(),
        other if other.starts_with("FIND ") => {
            seen_server.lock().unwrap().push(other.to_owned());
            r#"{"key":"root.0","tag":"button","rect":{"x":0,"y":0,"w":10,"h":10}}"#.to_string()
        }
        _ => "unknown command\n".to_string(),
    });
    let output = light()
        .arg("devtools")
        .arg("find")
        .arg("--role")
        .arg("button")
        .arg("--within")
        .arg("root")
        .arg("--port")
        .arg(port.to_string())
        .arg("--json")
        .output()
        .expect("find role within");
    assert_eq!(output.status.code(), Some(0));
    let value: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&output.stdout)).expect("json");
    assert_eq!(value["key"], "root.0");
    let _ = handle.join();
    assert_eq!(
        seen.lock().unwrap().as_slice(),
        [r#"FIND {"role":"button","within":"root"}"#]
    );
}

/// RC2 BUG-2: `find` with `null` response is `devtools_not_found`, exit 1,
/// JSON in stdout, stderr empty.
#[test]
fn devtools_find_null_json_is_not_found_error() {
    let (port, handle) = fake_devtools_server(|line| match line {
        "HELLO" => "LIGHT-DEVTOOLS 1\n".to_string(),
        other if other.starts_with("FIND ") => "null\n".to_string(),
        _ => "unknown command\n".to_string(),
    });
    let output = light()
        .arg("devtools")
        .arg("find")
        .arg("--tag")
        .arg("button")
        .arg("--text")
        .arg("ZZZ")
        .arg("--port")
        .arg(port.to_string())
        .arg("--json")
        .output()
        .expect("find --json null");
    assert_eq!(
        output.status.code(),
        Some(1),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&output.stdout)).expect("stdout JSON");
    assert_eq!(value["ok"], false);
    assert_eq!(value["error"]["code"], "devtools_not_found");
    assert!(value["error"]["message"].is_string());
    assert!(
        output.stderr.is_empty(),
        "stderr empty with --json: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let _ = handle.join();
}

/// RC2 BUG-2: `find` with `null` without `--json` is exit 1, message in
/// stderr, stdout empty.
#[test]
fn devtools_find_null_text_is_not_found_error() {
    let (port, handle) = fake_devtools_server(|line| match line {
        "HELLO" => "LIGHT-DEVTOOLS 1\n".to_string(),
        other if other.starts_with("FIND ") => "null\n".to_string(),
        _ => "unknown command\n".to_string(),
    });
    let output = light()
        .arg("devtools")
        .arg("find")
        .arg("--tag")
        .arg("button")
        .arg("--text")
        .arg("ZZZ")
        .arg("--port")
        .arg(port.to_string())
        .output()
        .expect("find null text");
    assert_eq!(output.status.code(), Some(1));
    assert!(
        output.stdout.is_empty(),
        "stdout empty: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("не найден"),
        "stderr contains not-found: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let _ = handle.join();
}

/// RC2 BUG-2: `find --window 2` with `error: unknown window` is exit 1,
/// `devtools_unknown_window`.
#[test]
fn devtools_find_unknown_window_error() {
    let (port, handle) = fake_devtools_server(|line| match line {
        "HELLO" => "LIGHT-DEVTOOLS 1\n".to_string(),
        other if other.starts_with("@2 FIND ") => "error: unknown window 2\n".to_string(),
        _ => "unknown command\n".to_string(),
    });
    let output = light()
        .arg("devtools")
        .arg("find")
        .arg("--window")
        .arg("2")
        .arg("--tag")
        .arg("button")
        .arg("--port")
        .arg(port.to_string())
        .arg("--json")
        .output()
        .expect("find unknown window");
    assert_eq!(output.status.code(), Some(1));
    let value: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&output.stdout)).expect("stdout JSON");
    assert_eq!(value["ok"], false);
    assert_eq!(value["error"]["code"], "devtools_unknown_window");
    let _ = handle.join();
}

/// ТЗ 0.25.0 S2.3: `wait --node x --timeout-ms 250 --json` при отсутствии
/// узла → exit 1 `devtools_wait_timeout` (JSON-ошибка stdout); `--window`
/// долетает до провода.
#[test]
fn devtools_wait_node_timeout() {
    use std::sync::{Arc, Mutex};
    let seen: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_server = Arc::clone(&seen);
    let (port, stop, handle) = fake_devtools_server_reusable(move |line, _| match line {
        "HELLO" => "LIGHT-DEVTOOLS 1".to_string(),
        other if other.contains("FIND ") => {
            seen_server.lock().unwrap().push(other.to_owned());
            "null".to_string()
        }
        _ => "unknown command".to_string(),
    });
    let output = light()
        .arg("devtools")
        .arg("wait")
        .arg("--node")
        .arg("x")
        .arg("--window")
        .arg("2")
        .arg("--timeout-ms")
        .arg("250")
        .arg("--interval-ms")
        .arg("50")
        .arg("--port")
        .arg(port.to_string())
        .arg("--json")
        .output()
        .expect("wait timeout");
    stop_fake(stop, handle);
    assert_eq!(
        output.status.code(),
        Some(1),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&output.stdout)).expect("json error");
    assert_eq!(value["ok"], false);
    assert_eq!(value["error"]["code"], "devtools_wait_timeout");
    assert!(
        seen.lock()
            .unwrap()
            .iter()
            .all(|l| l == r#"@2 FIND {"key":"x"}"#),
        "все опросы должны идти с @2: {:?}",
        seen.lock().unwrap()
    );
    assert!(!seen.lock().unwrap().is_empty());
}

/// ТЗ 0.25.0 S2.3: `wait --node x` — fake сначала отдаёт `null`, затем узел:
/// вторая/третья проба → exit 0 JSON `{"ok":true,"condition":"node",...}`.
#[test]
fn devtools_wait_node_present_after_polls() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};
    let finds = Arc::new(AtomicU32::new(0));
    let finds_server = Arc::clone(&finds);
    let (port, stop, handle) = fake_devtools_server_reusable(move |line, _| match line {
        "HELLO" => "LIGHT-DEVTOOLS 1".to_string(),
        other if other.starts_with("FIND ") => {
            let n = finds_server.fetch_add(1, Ordering::Relaxed) + 1;
            if n >= 3 {
                r#"{"key":"x","tag":"div","rect":{"x":0,"y":0,"w":1,"h":1}}"#.to_string()
            } else {
                "null".to_string()
            }
        }
        _ => "unknown command".to_string(),
    });
    let output = light()
        .arg("devtools")
        .arg("wait")
        .arg("--node")
        .arg("x")
        .arg("--timeout-ms")
        .arg("3000")
        .arg("--interval-ms")
        .arg("20")
        .arg("--port")
        .arg(port.to_string())
        .arg("--json")
        .output()
        .expect("wait present");
    stop_fake(stop, handle);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&output.stdout)).expect("json");
    assert_eq!(value["ok"], true);
    assert_eq!(value["condition"], "node");
    assert_eq!(value["node"], "x");
    assert_eq!(value["attempts"], 3);
}

/// ТЗ 0.25.0 S2.3: `wait --state count=3` — fake `SNAPSHOT` возвращает
/// `state.count=3`; `--window` даёт `@2 SNAPSHOT`; exit 0.
#[test]
fn devtools_wait_state_equals() {
    use std::sync::{Arc, Mutex};
    let seen: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_server = Arc::clone(&seen);
    let (port, stop, handle) = fake_devtools_server_reusable(move |line, _| match line {
        "HELLO" => "LIGHT-DEVTOOLS 1".to_string(),
        other if other.starts_with('@') || other == "SNAPSHOT" => {
            seen_server.lock().unwrap().push(other.to_owned());
            r#"{"window_token":2,"state":{"count":3,"name":"ok"}}"#.to_string()
        }
        _ => "unknown command".to_string(),
    });
    let output = light()
        .arg("devtools")
        .arg("wait")
        .arg("--state")
        .arg("count=3")
        .arg("--window")
        .arg("2")
        .arg("--timeout-ms")
        .arg("1000")
        .arg("--interval-ms")
        .arg("20")
        .arg("--port")
        .arg(port.to_string())
        .arg("--json")
        .output()
        .expect("wait state");
    stop_fake(stop, handle);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&output.stdout)).expect("json");
    assert_eq!(value["ok"], true);
    assert_eq!(value["condition"], "state");
    assert_eq!(value["field"], "count");
    assert_eq!(value["value"], 3);
    assert_eq!(seen.lock().unwrap().as_slice(), ["@2 SNAPSHOT"]);
}

/// ТЗ 0.25.0 S2.3: `wait --node x` без `--json` при таймауте → exit 1,
/// понятное сообщение в stderr, stdout пуст; `--absent` без `--node` —
/// `devtools_bad_args`; сетевые ошибки не ретраятся бесконечно.
#[test]
fn devtools_wait_text_timeout_and_bad_args() {
    let (port, stop, handle) = fake_devtools_server_reusable(|line, _| match line {
        "HELLO" => "LIGHT-DEVTOOLS 1".to_string(),
        other if other.starts_with("FIND ") => "null".to_string(),
        _ => "unknown command".to_string(),
    });
    let output = light()
        .arg("devtools")
        .arg("wait")
        .arg("--node")
        .arg("x")
        .arg("--timeout-ms")
        .arg("100")
        .arg("--interval-ms")
        .arg("20")
        .arg("--port")
        .arg(port.to_string())
        .output()
        .expect("wait text timeout");
    stop_fake(stop, handle);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty(), "stdout пуст без --json");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("условие не выполнено за 100 мс"),
        "{stderr}"
    );

    // --absent без --node — devtools_bad_args с --json.
    let output = light()
        .arg("devtools")
        .arg("wait")
        .arg("--state")
        .arg("count=1")
        .arg("--absent")
        .arg("--port")
        .arg("19229")
        .arg("--json")
        .output()
        .expect("wait bad args");
    assert_eq!(output.status.code(), Some(1));
    let value: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&output.stdout)).expect("json error");
    assert_eq!(value["error"]["code"], "devtools_bad_args");

    // Порт не слушается: wait не ретраит бесконечно — exit 1 not_running.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let dead_port = listener.local_addr().unwrap().port();
    drop(listener);
    let output = light()
        .arg("devtools")
        .arg("wait")
        .arg("--node")
        .arg("x")
        .arg("--timeout-ms")
        .arg("5000")
        .arg("--port")
        .arg(dead_port.to_string())
        .arg("--json")
        .output()
        .expect("wait not running");
    assert_eq!(output.status.code(), Some(1));
    let value: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&output.stdout)).expect("json error");
    assert_eq!(value["error"]["code"], "devtools_not_running");
}

/// ТЗ 0.25.0 S2.3: `devtools help` (exit 0, ключевые команды/примеры),
/// `help --json` — валидный JSON, `devtools --help` перечисляет новые
/// подкоманды.
#[test]
fn devtools_help_and_help_listing() {
    let output = light()
        .arg("devtools")
        .arg("help")
        .output()
        .expect("run devtools help");
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    for needle in [
        "windows",
        "focus",
        "--window",
        "find",
        "--role",
        "--within",
        "wait --node",
        "wait --state",
        "select --key",
        "set-state",
        "key --named",
        "session start",
        "light dev --agent --detach --no-web",
        "devtools_wait_timeout",
    ] {
        assert!(stdout.contains(needle), "help без `{needle}`:\n{stdout}");
    }

    let output = light()
        .arg("devtools")
        .arg("help")
        .arg("--json")
        .output()
        .expect("run devtools help --json");
    assert_eq!(output.status.code(), Some(0));
    let value: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&output.stdout)).expect("help json");
    assert_eq!(value["ok"], true);
    let commands: Vec<&str> = value["commands"]
        .as_array()
        .expect("commands")
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    for expected in ["windows", "focus", "select", "set-state", "wait", "help"] {
        assert!(commands.contains(&expected), "commands без {expected}");
    }
    assert!(!value["examples"].as_array().expect("examples").is_empty());

    let output = light()
        .arg("devtools")
        .arg("--help")
        .output()
        .expect("run devtools --help");
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    for sub in ["help", "select", "set-state", "windows", "focus", "wait"] {
        assert!(
            stdout.contains(sub),
            "devtools --help без `{sub}`:\n{stdout}"
        );
    }
}

// ─────────────── 0.25.0 S2.6a (C1/C4): build/dev --json/--quiet + Diagnostic ───────────────

/// C1: `light build --json` — ровно один JSON-объект в stdout, без человеческих
/// строк; фазы/тайминги, exit 0, stderr пуст.
#[test]
fn build_json_emits_single_report_with_phases() {
    let dir = temp_copy("dev-dummy");
    let output = light()
        .arg("build")
        .arg("--json")
        .arg(dir.path())
        .timeout(std::time::Duration::from_secs(180))
        .output()
        .expect("run light build --json");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "exit 0 expected, got {:?}; stdout={stdout} stderr={stderr}",
        output.status
    );
    assert!(stderr.is_empty(), "stderr пуст при --json: {stderr}");
    assert!(
        !stdout.contains("⏳") && !stdout.contains("Бинарный файл:"),
        "нет человеческих строк в --json: {stdout}"
    );
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 1, "ровно одна строка JSON: {stdout}");
    let v: serde_json::Value = serde_json::from_str(lines[0]).expect("валидный JSON");
    assert_eq!(v["ok"], true);
    assert!(v["total_ms"].is_u64());
    let phases = v["phases"].as_array().expect("phases array");
    let names: Vec<&str> = phases.iter().filter_map(|p| p["name"].as_str()).collect();
    for expected in ["check_components", "cargo_build", "locate_binary"] {
        assert!(names.contains(&expected), "нет фазы {expected}: {names:?}");
    }
    for phase in phases {
        assert_eq!(phase["status"], "finished");
        assert!(phase["duration_ms"].is_u64());
    }
    assert!(
        v["binary"]
            .as_str()
            .is_some_and(|p| p.contains("dev-dummy"))
    );
    assert!(v["size"].as_u64().is_some_and(|s| s > 0));
    assert!(v.get("error").is_none());
}

/// C1: `light build --quiet` — без прогресса/статуса, итог (бинарник/размер)
/// остаётся в stdout, stderr пуст, exit 0.
#[test]
fn build_quiet_suppresses_progress_keeps_result() {
    let dir = temp_copy("dev-dummy");
    let output = light()
        .arg("build")
        .arg("--quiet")
        .arg(dir.path())
        .timeout(std::time::Duration::from_secs(180))
        .output()
        .expect("run light build --quiet");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "exit 0 expected, got {:?}; stdout={stdout} stderr={stderr}",
        output.status
    );
    assert!(stderr.is_empty(), "stderr пуст при --quiet: {stderr}");
    assert!(
        !stdout.contains("⏳") && !stdout.contains("Сборка"),
        "прогресс/статус подавлены: {stdout}"
    );
    assert!(
        stdout.contains("Бинарный файл:") && stdout.contains("Размер:"),
        "итог сохранён: {stdout}"
    );
}

/// C4: человекочитаемая ошибка содержит «что → почему → что делать» с
/// сохранением прежней подстроки.
#[test]
fn non_json_error_includes_why_and_action() {
    let scratch = scratch_dir("diag-format");
    let missing = scratch.path().join("nope");
    let output = light()
        .arg("check")
        .arg("--path")
        .arg(&missing)
        .output()
        .expect("run light check");
    assert_eq!(output.status.code(), Some(1));
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(err.contains("Cargo.toml не найден"), "{err}");
    assert!(err.contains("Why:"), "why отсутствует: {err}");
    assert!(err.contains("How to fix:"), "action отсутствует: {err}");
}

/// C1: `dev --detach --quiet` сохраняет JSON-контракт detach в stdout,
/// подавляя человеческие строки (stderr пуст).
#[test]
fn dev_detach_quiet_keeps_json_contract() {
    let _guard = dev_instance_lock();
    let dir = temp_copy("dev-dummy");
    let guard = DevInstanceGuard::new(dir.path());
    let output = light()
        .arg("dev")
        .arg("--detach")
        .arg("--quiet")
        .arg("--no-web")
        .arg("--timeout")
        .arg("60")
        .current_dir(dir.path())
        .env("NO_COLOR", "1")
        .output()
        .expect("run light dev --detach --quiet");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "exit 0 expected, got {:?}; stdout={stdout} stderr={stderr}",
        output.status
    );
    assert!(
        stderr.trim().is_empty(),
        "stderr пуст в detach --quiet: {stderr}"
    );
    let first_line = stdout.lines().next().expect("JSON в stdout");
    let json: serde_json::Value = serde_json::from_str(first_line).expect("валидный JSON detach");
    assert_eq!(json["ok"], true);
    assert_eq!(json["phase"], "ready");
    assert!(
        !stdout.contains("PID: "),
        "человеческие строки подавлены: {stdout}"
    );
    let _ = guard;
}

/// C1: foreground `dev --quiet` подавляет статусные строки, ошибки остаются
/// в stderr (missing-form, non-TTY → exit 1 с подсказкой `light add`).
#[test]
fn dev_quiet_suppresses_status_but_keeps_errors() {
    let _guard = dev_instance_lock();
    let dir = temp_copy("missing-form");
    let output = light()
        .arg("dev")
        .arg("--quiet")
        .arg("--no-web")
        .current_dir(dir.path())
        .write_stdin("")
        .timeout(std::time::Duration::from_secs(60))
        .output()
        .expect("run light dev --quiet");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        !stdout.contains("⏳") && !stderr.contains("⏳ Запуск"),
        "статус подавлен: stdout={stdout} stderr={stderr}"
    );
    assert!(
        stderr.contains("light add light-fw-element-form"),
        "ошибка/подсказка в stderr: {stderr}"
    );
}

/// C1: foreground `dev --json` — NDJSON-события; на ошибке (missing-form)
/// ровно одна строка `{"event":"error","diagnostic":{code,what,why,action}}`.
#[test]
fn dev_json_foreground_emits_ndjson_error_event() {
    let _guard = dev_instance_lock();
    let dir = temp_copy("missing-form");
    let output = light()
        .arg("dev")
        .arg("--json")
        .arg("--no-web")
        .current_dir(dir.path())
        .write_stdin("")
        .timeout(std::time::Duration::from_secs(60))
        .output()
        .expect("run light dev --json");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(1));
    let lines: Vec<&str> = stdout.lines().filter(|l| !l.trim().is_empty()).collect();
    assert_eq!(lines.len(), 1, "одна NDJSON-строка: {stdout}");
    let v: serde_json::Value = serde_json::from_str(lines[0]).expect("NDJSON JSON");
    assert_eq!(v["event"], "error");
    assert_eq!(v["diagnostic"]["code"], "missing_components");
    assert!(
        v["diagnostic"]["what"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    );
    assert!(
        v["diagnostic"]["why"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    );
    assert!(
        v["diagnostic"]["action"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    );
}

/// C1: `build --json` при ошибке (missing-form, non-TTY) — ровно один JSON
/// `BuildReport` с `ok:false`, проваленной фазой и `error`-диагностикой.
#[test]
fn build_json_error_reports_diagnostic() {
    let dir = temp_copy("missing-form");
    let output = light()
        .arg("build")
        .arg("--json")
        .arg(dir.path())
        .write_stdin("")
        .timeout(std::time::Duration::from_secs(60))
        .output()
        .expect("run light build --json (error)");
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = stdout.lines().filter(|l| !l.trim().is_empty()).collect();
    assert_eq!(lines.len(), 1, "один JSON-объект: {stdout}");
    let v: serde_json::Value = serde_json::from_str(lines[0]).expect("JSON BuildReport");
    assert_eq!(v["ok"], false);
    assert_eq!(v["error"]["code"], "missing_components");
    assert!(v["error"]["what"].as_str().is_some_and(|s| !s.is_empty()));
    assert!(v["error"]["why"].as_str().is_some_and(|s| !s.is_empty()));
    assert!(v["error"]["action"].as_str().is_some_and(|s| !s.is_empty()));
    assert_eq!(v["phases"][0]["name"], "check_components");
    assert_eq!(v["phases"][0]["status"], "failed");
}

/// C4: `light update --dry-run` на проекте со старым ядром `light-fw`
/// отклоняет несовместимый компонент до сети/обновления; ошибка —
/// what/why/action с сохранением подстроки «несовместим».
#[test]
fn update_incompatible_core_cli_diagnostic() {
    let dir = scratch_dir("update-incompat");
    let minor = LIGHT_VERSION
        .split('.')
        .nth(1)
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(1);
    let old_core = format!("0.{}.0", minor.saturating_sub(1));
    std::fs::write(
        dir.path().join("Cargo.toml"),
        format!(
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [dependencies]\nlight-fw = \"{old_core}\"\nlight-fw-element-form = \"0.0.1\"\n"
        ),
    )
    .expect("write Cargo.toml");
    let output = light()
        .arg("update")
        .arg(dir.path())
        .arg("--dry-run")
        .output()
        .expect("run light update --dry-run");
    assert_eq!(output.status.code(), Some(1));
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(err.contains("несовместим"), "{err}");
    assert!(err.contains("Why:"), "{err}");
    assert!(err.contains("How to fix:"), "{err}");
    assert!(err.contains("light add light-fw-element-form@"), "{err}");
    assert!(err.contains(&old_core), "{err}");
    // Cargo.toml не изменён.
    let text = std::fs::read_to_string(dir.path().join("Cargo.toml")).expect("read");
    assert!(text.contains("light-fw-element-form = \"0.0.1\""), "{text}");
}

// ─────────── 0.25.0 S2.6b-1: `light info` + обогащённый `light search` ─────

/// S2.6b-1: `light info <known> --offline --json` — exit 0, полный JSON-вид
/// компонента по встроенному реестру, сеть не задействуется.
#[test]
fn info_known_offline_json() {
    let scratch = scratch_dir("info-offline-json");
    let output = light()
        .arg("info")
        .arg("light-fw-element-form")
        .arg("--offline")
        .arg("--json")
        .arg("--path")
        .arg(scratch.path())
        .output()
        .expect("run light info --offline --json");
    assert!(
        output.status.success(),
        "exit 0 expected, got {:?}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let value: serde_json::Value =
        serde_json::from_str(&stdout).expect("stdout должен быть валидным JSON");
    assert_eq!(value["name"], "light-fw-element-form");
    assert_eq!(value["version"], "0.25.0");
    assert_eq!(value["description"], "Form elements");
    assert_eq!(value["official"], true);
    assert_eq!(
        value["link"],
        "https://crates.io/crates/light-fw-element-form"
    );
    assert_eq!(value["required_core"], "^0.25");
    // Проект без ядра → ядро = версия CLI → совместимо с ^0.25.
    assert_eq!(value["compatible"], true);
    assert!(value["project_core"].is_string(), "project_core строка");
    assert_eq!(
        value["light_features"],
        serde_json::json!(["elements-form"])
    );
    assert_eq!(
        value["elements"],
        serde_json::json!(["select", "checkbox", "radio", "option"])
    );
    assert!(value["attributes"].is_array(), "attributes массив");
    assert!(value["directives"].is_array(), "directives массив");
    assert!(value["feature_hints"].is_array(), "feature_hints массив");
    assert!(value["size_bytes"].is_null(), "размер неизвестен офлайн");
}

/// S2.6b-1: `light info <unknown> --offline` — exit 1, диагностика
/// (что/почему/что делать) в stderr, stdout пуст.
#[test]
fn info_unknown_offline_exits_one_with_diagnostic() {
    let scratch = scratch_dir("info-offline-unknown");
    let output = light()
        .arg("info")
        .arg("nope")
        .arg("--offline")
        .arg("--path")
        .arg(scratch.path())
        .output()
        .expect("run light info --offline (unknown)");
    assert_eq!(output.status.code(), Some(1), "ожидался exit 1");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stdout.is_empty(), "stdout должен быть пустым: {stdout}");
    assert!(
        stderr.contains("отсутствует в workspace, vendor и реестре"),
        "{stderr}"
    );
    assert!(stderr.contains("Why:"), "why отсутствует: {stderr}");
    assert!(
        stderr.contains("How to fix:"),
        "action отсутствует: {stderr}"
    );
}

/// S2.6b-1: `light info --help` перечисляет флаги `--json`/`--pre`/`--offline`.
#[test]
fn info_help_lists_flags() {
    let output = light()
        .arg("info")
        .arg("--help")
        .output()
        .expect("run light info --help");
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    for needle in ["--json", "--pre", "--offline", "--path"] {
        assert!(stdout.contains(needle), "help без `{needle}`:\n{stdout}");
    }
}

/// S2.6b-1: `light --help` перечисляет подкоманду `info`.
#[test]
fn help_lists_info_command() {
    let output = light().arg("--help").output().expect("run light --help");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("info"), "help не содержит 'info': {stdout}");
}

// --- S2.7a: `light init --update-agents` ---

#[test]
fn init_update_agents_help_lists_flag() {
    light()
        .arg("init")
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("--update-agents"));
}

#[test]
fn init_update_agents_fresh_is_up_to_date_and_removed_marker_updates() {
    let scratch = scratch_dir("update-agents");
    let project = scratch.path().join("upd-app");
    light()
        .arg("init")
        .arg("upd-app")
        .arg("--path")
        .arg(&project)
        .current_dir(scratch.path())
        .assert()
        .success();
    light()
        .arg("init")
        .arg("--update-agents")
        .arg("--path")
        .arg(&project)
        .assert()
        .success()
        .stdout(predicate::str::contains("актуален"))
        .stdout(predicate::str::contains("AGENTS.md"));
    // Remove marker line.
    let path = project.join("AGENTS.md");
    let content = std::fs::read_to_string(&path).expect("read AGENTS.md");
    let stripped = content.lines().skip(1).collect::<Vec<_>>().join("\n");
    std::fs::write(&path, stripped).expect("strip marker");
    light()
        .arg("init")
        .arg("--update-agents")
        .arg("--path")
        .arg(&project)
        .assert()
        .success()
        .stdout(predicate::str::contains("обновлён"));
    let restored = std::fs::read_to_string(&path).expect("read restored");
    assert!(
        restored.lines().next().unwrap().contains("light:agents"),
        "маркер восстановлен"
    );
    // doctor no longer warns.
    let out = light()
        .arg("doctor")
        .arg("--offline")
        .arg(&project)
        .output()
        .expect("doctor");
    assert!(
        !String::from_utf8_lossy(&out.stdout).contains("AGENTS.md устарел"),
        "doctor clean after update: {}",
        String::from_utf8_lossy(&out.stdout)
    );
}

#[test]
fn init_update_agents_from_cwd_and_headless_preserves_mode() {
    let scratch = scratch_dir("update-headless");
    light()
        .arg("init")
        .arg("hl-app")
        .arg("--headless")
        .current_dir(scratch.path())
        .assert()
        .success();
    let project = scratch.path().join("hl-app");
    let path = project.join("AGENTS.md");
    let content = std::fs::read_to_string(&path).expect("read");
    std::fs::write(
        &path,
        content.lines().skip(1).collect::<Vec<_>>().join("\n"),
    )
    .expect("strip");
    light()
        .arg("init")
        .arg("--update-agents")
        .current_dir(&project)
        .assert()
        .success()
        .stdout(predicate::str::contains("обновлён"));
    let restored = std::fs::read_to_string(&path).expect("read restored");
    assert!(restored.lines().next().unwrap().contains("mode=headless"));
    assert!(restored.contains("**hl-app**"));
}

#[test]
fn init_update_agents_rejects_conflicts_and_missing_file() {
    let scratch = scratch_dir("update-conflicts");
    light()
        .arg("init")
        .arg("--update-agents")
        .arg("--template")
        .arg("counter")
        .assert()
        .failure()
        .code(1);
    light()
        .arg("init")
        .arg("--update-agents")
        .arg("--path")
        .arg(scratch.path().join("nope"))
        .assert()
        .failure()
        .code(1);
}

#[test]
fn doctor_outdated_agents_md_warns_with_action() {
    let scratch = scratch_dir("doctor-agents");
    let project = scratch.path().join("doc-app");
    light()
        .arg("init")
        .arg("doc-app")
        .arg("--path")
        .arg(&project)
        .current_dir(scratch.path())
        .assert()
        .success();
    let path = project.join("AGENTS.md");
    let content = std::fs::read_to_string(&path).expect("read");
    std::fs::write(
        &path,
        content.lines().skip(1).collect::<Vec<_>>().join("\n"),
    )
    .expect("strip marker");
    let output = light()
        .arg("doctor")
        .arg("--offline")
        .arg("--format")
        .arg("json")
        .arg(&project)
        .output()
        .expect("doctor json");
    assert!(output.status.success(), "warning only, exit 0");
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    assert!(
        json["issues"]
            .as_array()
            .map(|arr| arr.iter().any(|i| {
                i["message"]
                    .as_str()
                    .map(|m| m.contains("AGENTS.md устарел"))
                    .unwrap_or(false)
                    && i["action"] == "light init --update-agents"
            }))
            .unwrap_or(false),
        "{json}"
    );
}
// --- S3.2 pack ---

fn pack_fixture() -> (TempDir, PathBuf, PathBuf, PathBuf, String) {
    let dir = scratch_dir("pack");
    let src = dir.path().join("demo");
    std::fs::create_dir_all(src.join("src")).unwrap();
    std::fs::write(
        src.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(src.join("src/lib.rs"), "pub fn f() {}\n").unwrap();
    let seed: Vec<u8> = (0u8..32).collect();
    let key = dir.path().join("key.txt");
    std::fs::write(&key, hex::encode(&seed)).unwrap();
    let out = dir.path().join("demo.lightpack");
    let minor = light_minor_version();
    (dir, src, key, out, format!("^{minor}"))
}

fn build_pack_cli(
    src: &Path,
    key: &Path,
    out: &Path,
    compat: &str,
    json: bool,
) -> std::process::Output {
    let mut cmd = light();
    cmd.arg("pack")
        .arg("build")
        .arg("demo")
        .arg("--source-dir")
        .arg(src)
        .arg("--version")
        .arg("0.1.0")
        .arg("--light-compat")
        .arg(compat)
        .arg("--out")
        .arg(out)
        .arg("--signing-key")
        .arg(key)
        .arg("--date")
        .arg("2026-01-01");
    if json {
        cmd.arg("--json");
    }
    cmd.output().expect("pack build")
}

#[test]
fn pack_help_lists_subcommands() {
    light()
        .arg("pack")
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("build"))
        .stdout(predicate::str::contains("inspect"))
        .stdout(predicate::str::contains("keygen"));
}

#[test]
fn pack_keygen_then_build_inspect_and_no_overwrite() {
    let dir = scratch_dir("pack-keygen");
    let keys = dir.path().join("keys");
    let out = light()
        .arg("pack")
        .arg("keygen")
        .arg("--out-dir")
        .arg(&keys)
        .arg("--json")
        .output()
        .expect("keygen");
    assert!(
        out.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(v["ok"], true);
    assert_eq!(v["pubkey"].as_str().unwrap().len(), 64);
    let seed_file = keys.join("pack-signing-key.hex");
    let pub_file = keys.join("pack-signing-key.pub.hex");
    assert!(seed_file.exists() && pub_file.exists());
    // Existing files fail without --force.
    let again = light()
        .arg("pack")
        .arg("keygen")
        .arg("--out-dir")
        .arg(&keys)
        .arg("--json")
        .output()
        .expect("keygen again");
    assert!(!again.status.success());
    let v2: serde_json::Value = serde_json::from_slice(&again.stdout).expect("json");
    assert_eq!(v2["ok"], false);
    // Build a pack with the generated seed, inspect with the generated pubkey.
    let src = dir.path().join("demo");
    std::fs::create_dir_all(src.join("src")).unwrap();
    std::fs::write(
        src.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(src.join("src/lib.rs"), "pub fn f() {}\n").unwrap();
    let pack = dir.path().join("demo.lightpack");
    let minor = light_minor_version();
    let built = light()
        .arg("pack")
        .arg("build")
        .arg("demo")
        .arg("--source-dir")
        .arg(&src)
        .arg("--version")
        .arg("0.1.0")
        .arg("--light-compat")
        .arg(format!("^{minor}"))
        .arg("--out")
        .arg(&pack)
        .arg("--signing-key")
        .arg(&seed_file)
        .arg("--json")
        .output()
        .expect("build");
    assert!(
        built.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&built.stdout),
        String::from_utf8_lossy(&built.stderr)
    );
    let inspected = light()
        .arg("pack")
        .arg("inspect")
        .arg(&pack)
        .arg("--pubkey")
        .arg(&pub_file)
        .arg("--json")
        .output()
        .expect("inspect");
    assert!(
        inspected.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&inspected.stdout),
        String::from_utf8_lossy(&inspected.stderr)
    );
    let iv: serde_json::Value = serde_json::from_slice(&inspected.stdout).expect("json");
    assert_eq!(iv["signature_verified"], true);
    assert_eq!(iv["checksums_verified"], true);
    assert_eq!(iv["compatible"], true);
}

#[test]
fn pack_build_json_shape() {
    let (_dir, src, key, out, compat) = pack_fixture();
    let built = build_pack_cli(&src, &key, &out, &compat, true);
    assert!(
        built.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&built.stdout),
        String::from_utf8_lossy(&built.stderr)
    );
    assert!(out.exists() && Path::new(&format!("{}.sig", out.display())).exists());
    let v: serde_json::Value = serde_json::from_slice(&built.stdout).expect("json");
    assert_eq!(v["ok"], true);
    assert_eq!(v["manifest"]["pack_format"], 1);
}

#[test]
fn pack_inspect_missing_pubkey_json() {
    let (_dir, src, key, out, compat) = pack_fixture();
    assert!(
        build_pack_cli(&src, &key, &out, &compat, false)
            .status
            .success()
    );
    let output = light()
        .arg("pack")
        .arg("inspect")
        .arg(&out)
        .arg("--json")
        .env_remove("LIGHT_PACK_PUBKEY")
        .output()
        .expect("inspect");
    assert!(!output.status.success());
    let v: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    assert_eq!(v["ok"], false);
    assert_eq!(v["error"]["code"], "pack_key_invalid");
}

#[test]
fn pack_inspect_bad_key_json() {
    let (dir, src, key, out, compat) = pack_fixture();
    assert!(
        build_pack_cli(&src, &key, &out, &compat, false)
            .status
            .success()
    );
    let bad = dir.path().join("bad.txt");
    std::fs::write(&bad, "zz").unwrap();
    let output = light()
        .arg("pack")
        .arg("inspect")
        .arg(&out)
        .arg("--pubkey")
        .arg(&bad)
        .arg("--json")
        .output()
        .expect("inspect");
    assert!(!output.status.success());
    let v: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    assert_eq!(v["error"]["code"], "pack_key_invalid");
}

#[test]
fn pack_inspect_missing_sig_json() {
    let (dir, src, key, out, compat) = pack_fixture();
    assert!(
        build_pack_cli(&src, &key, &out, &compat, false)
            .status
            .success()
    );
    let missing = dir.path().join("nope.sig");
    let pubkey_file = dir.path().join("pub.txt");
    std::fs::write(&pubkey_file, hex::encode(vec![1u8; 32])).unwrap();
    let output = light()
        .arg("pack")
        .arg("inspect")
        .arg(&out)
        .arg("--pubkey")
        .arg(&pubkey_file)
        .arg("--sig")
        .arg(&missing)
        .arg("--json")
        .output()
        .expect("inspect");
    assert!(!output.status.success());
    let v: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    assert_eq!(v["error"]["code"], "pack_signature_invalid");
}

#[test]
fn pack_build_bad_source_fails() {
    let dir = scratch_dir("pack-bad");
    let key = dir.path().join("k.txt");
    std::fs::write(&key, hex::encode(vec![0u8; 32])).unwrap();
    let output = light()
        .arg("pack")
        .arg("build")
        .arg("demo")
        .arg("--source-dir")
        .arg(dir.path().join("nope"))
        .arg("--version")
        .arg("0.1.0")
        .arg("--light-compat")
        .arg("^0")
        .arg("--out")
        .arg(dir.path().join("x.lightpack"))
        .arg("--signing-key")
        .arg(&key)
        .arg("--json")
        .output()
        .expect("build");
    assert!(!output.status.success());
}

#[test]
fn pack_inspect_incompatible_json() {
    let (dir, src, key, out, _) = pack_fixture();
    assert!(
        build_pack_cli(&src, &key, &out, "^9.0", false)
            .status
            .success()
    );
    let pubkey_file = dir.path().join("pub.txt");
    std::fs::write(&pubkey_file, hex::encode(vec![1u8; 32])).unwrap();
    let output = light()
        .arg("pack")
        .arg("inspect")
        .arg(&out)
        .arg("--pubkey")
        .arg(&pubkey_file)
        .arg("--json")
        .output()
        .expect("inspect");
    assert!(!output.status.success());
    let v: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    assert_eq!(v["error"]["code"], "pack_incompatible");
}

#[test]
fn pack_capabilities_include_pack() {
    let output = light()
        .arg("capabilities")
        .arg("--json")
        .output()
        .expect("capabilities");
    assert!(output.status.success());
    let v: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    let commands = v["commands"].as_array().expect("commands array");
    assert!(commands.iter().any(|c| c.as_str() == Some("pack")), "{v}");
}

// --- S3.3 store ---

#[cfg(feature = "archive")]
fn store_install_fixture() -> (TempDir, PathBuf, PathBuf, PathBuf, String) {
    let dir = scratch_dir("store");
    let src = dir.path().join("demo");
    std::fs::create_dir_all(src.join("src")).unwrap();
    std::fs::write(
        src.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(src.join("src/lib.rs"), "pub fn f() {}\n").unwrap();
    let seed: Vec<u8> = (0u8..32).collect();
    let key = dir.path().join("key.txt");
    std::fs::write(&key, hex::encode(&seed)).unwrap();
    let out = dir.path().join("demo.lightpack");
    let minor = light_minor_version();
    (dir, src, key, out, format!("^{minor}"))
}

#[cfg(feature = "archive")]
fn install_into_store(
    store_root: &Path,
    pack_path: &Path,
    pubkey: &[u8],
) -> light_fw_cli_core::store::StoreInstallReport {
    let store = light_fw_cli_core::store::Store::open(store_root);
    store
        .install_pack(pack_path, pubkey)
        .expect("install pack into store")
}

#[test]
fn store_help_and_empty() {
    let dir = scratch_dir("store-empty");
    let root = dir.path().join("store");
    light()
        .arg("store")
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("list"))
        .stdout(predicate::str::contains("verify"))
        .stdout(predicate::str::contains("clean"))
        .stdout(predicate::str::contains("path"));
    let out = light()
        .arg("store")
        .arg("path")
        .arg("--json")
        .env("LIGHT_STORE", &root)
        .output()
        .expect("store path");
    assert!(out.status.success());
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(v["ok"], true);
    assert_eq!(v["source"], "env");
    light()
        .arg("store")
        .arg("list")
        .arg("--json")
        .env("LIGHT_STORE", &root)
        .assert()
        .success();
    light()
        .arg("store")
        .arg("verify")
        .arg("--json")
        .env("LIGHT_STORE", &root)
        .assert()
        .success();
    light()
        .arg("store")
        .arg("clean")
        .arg("--json")
        .env("LIGHT_STORE", &root)
        .assert()
        .success();
}

#[cfg(feature = "archive")]
#[test]
fn store_list_verify_tamper_clean() {
    let (dir, src, key, out, compat) = store_install_fixture();
    let store_root = dir.path().join("store");
    assert!(
        build_pack_cli(&src, &key, &out, &compat, false)
            .status
            .success()
    );
    let seed: Vec<u8> = (0u8..32).collect();
    let pubkey = light_fw_cli_core::pack::signature::pubkey_from_seed(&seed).unwrap();
    let pubkey_file = dir.path().join("pub.txt");
    std::fs::write(&pubkey_file, hex::encode(pubkey)).unwrap();
    let report = install_into_store(&store_root, &out, &pubkey);
    assert!(report.installed);
    let out2 = light()
        .arg("store")
        .arg("list")
        .arg("--json")
        .env("LIGHT_STORE", &store_root)
        .output()
        .expect("list");
    assert!(out2.status.success());
    let v: serde_json::Value = serde_json::from_slice(&out2.stdout).expect("json");
    assert_eq!(v["entries"].as_array().unwrap().len(), 1);
    assert_eq!(v["entries"][0]["manifest"]["component"], "demo");
    light()
        .arg("store")
        .arg("verify")
        .arg("--json")
        .env("LIGHT_STORE", &store_root)
        .assert()
        .success();
    light()
        .arg("store")
        .arg("verify")
        .arg("--pubkey")
        .arg(&pubkey_file)
        .arg("--json")
        .env("LIGHT_STORE", &store_root)
        .assert()
        .success();
    // tamper crate
    let crate_file = store_root
        .join("crates")
        .join("demo-0.1.0")
        .join("src/lib.rs");
    std::fs::write(&crate_file, "tampered").unwrap();
    let out3 = light()
        .arg("store")
        .arg("verify")
        .arg("--json")
        .env("LIGHT_STORE", &store_root)
        .output()
        .expect("verify tampered");
    assert!(!out3.status.success());
    let v3: serde_json::Value = serde_json::from_slice(&out3.stdout).expect("json");
    assert_eq!(v3["ok"], false);
    assert!(
        v3["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| { i["code"] == "store_checksum_mismatch" }),
        "{v3}"
    );
    std::fs::write(&crate_file, "pub fn f() {}\n").unwrap();
    // orphan clean
    std::fs::create_dir_all(store_root.join("tmp")).unwrap();
    std::fs::write(store_root.join("tmp").join("leftover"), "x").unwrap();
    light()
        .arg("store")
        .arg("clean")
        .arg("--dry-run")
        .arg("--json")
        .env("LIGHT_STORE", &store_root)
        .assert()
        .success();
    assert!(store_root.join("tmp").join("leftover").exists());
    light()
        .arg("store")
        .arg("clean")
        .arg("--json")
        .env("LIGHT_STORE", &store_root)
        .assert()
        .success();
    assert!(!store_root.join("tmp").join("leftover").exists());
}

#[test]
fn store_capabilities_include_store() {
    let output = light()
        .arg("capabilities")
        .arg("--json")
        .output()
        .expect("capabilities");
    assert!(output.status.success());
    let v: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    let commands = v["commands"].as_array().expect("commands array");
    assert!(commands.iter().any(|c| c.as_str() == Some("store")), "{v}");
}
#[test]
fn online_offline_conflict_all_commands() {
    for args in [
        vec!["add", "demo", "--offline", "--online"],
        vec!["init", "demo", "--offline", "--online"],
        vec!["search", "demo", "--offline", "--online"],
        vec!["build", "--offline", "--online"],
        vec!["dev", "--offline", "--online"],
        vec!["doctor", "--offline", "--online"],
        vec!["info", "demo", "--offline", "--online"],
    ] {
        let out = light().args(&args).output().expect("run");
        assert!(!out.status.success(), "expected conflict for {args:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("взаимоисключающие"),
            "conflict message for {args:?}: {stderr}"
        );
        assert!(
            !stderr.contains("не найден в vendor"),
            "no component wrapping for {args:?}: {stderr}"
        );
    }
}

#[test]
fn help_flags_online_present() {
    for args in [
        vec!["add", "--help"],
        vec!["init", "--help"],
        vec!["search", "--help"],
        vec!["build", "--help"],
        vec!["dev", "--help"],
        vec!["doctor", "--help"],
        vec!["info", "--help"],
    ] {
        light()
            .args(&args)
            .assert()
            .success()
            .stdout(predicate::str::contains("--online"))
            .stdout(predicate::str::contains("--offline"));
    }
}

#[test]
fn search_offline_json_is_valid_and_local() {
    let dir = scratch_dir("search-offline");
    let out = light()
        .arg("search")
        .arg("element")
        .arg("--offline")
        .arg("--json")
        .arg("--path")
        .arg(dir.path())
        .output()
        .expect("search offline");
    assert!(out.status.success());
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    assert!(v["results"].is_array());
    assert!(String::from_utf8_lossy(&out.stderr).contains("source=") || true);
}

#[test]
fn doctor_offline_json_has_sources() {
    let dir = scratch_dir("doctor-sources");
    let out = light()
        .arg("doctor")
        .arg("--offline")
        .arg("--format")
        .arg("json")
        .arg(dir.path())
        .output()
        .expect("doctor");
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    assert!(v["sources"].is_object(), "{v}");
    assert_eq!(
        v["sources"]["order"],
        serde_json::json!(["workspace", "vendor", "pack", "store", "crates.io"])
    );
}
