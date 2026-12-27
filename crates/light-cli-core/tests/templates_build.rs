//! Regression-тесты 0.25.0 S1.7 (BUG-09): каждый вариант `light init` должен
//! реально компилироваться.
//!
//! Для каждого варианта (`counter`, `todo`, `calculator`, базовый проект без
//! шаблона, `--minimal`, `--headless`):
//!
//! 1. `plan()` + `scaffold()` складывают проект в временный каталог (чистые
//!    записи файлов — без `cargo`);
//! 2. версионные зависимости (`light-fw = "0.24"`, …) заменяются на path-
//!    зависимости к крейтам этого воркспейса (offline-реproducibility: проект
//!    собирается против локального кода, а не против crates.io-релиза);
//! 3. копируется `Cargo.lock` воркспейса — все версии зафиксированы как в
//!    локальном кэше реестра, поэтому `cargo check --offline` детерминирован;
//! 4. `cargo check --offline` с общим `--target-dir` — компиляция (включая
//!    макросы `#[template]`/`#[proxy]` и шаблоны) должна succeed.
//!
//! Запуск: `cargo test -p light-fw-cli-core --no-default-features --test templates_build`

use std::path::{Path, PathBuf};
use std::process::Command;

use light_fw_cli_core::init::{InitComponent, InitOptions, InitTemplate, plan, scaffold};
use tempfile::tempdir;

/// Корень репозитория (из `crates/light-cli-core` вверх на два уровня).
///
/// На Windows `canonicalize` может вернуть расширенный путь с префиксом
/// `\\?\` — его срезаем строково (через `Path::strip_prefix` не сработает:
/// вербальный префикс — отдельный компонент), чтобы в манифесте оказался
/// обычный абсолютный путь.
fn repo_root() -> PathBuf {
    let raw = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("canonicalize repo root")
        .to_string_lossy()
        .to_string();
    let raw = raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string();
    PathBuf::from(raw)
}

/// Минорная версия (`major.minor`), как её пишет `light init` в `Cargo.toml`
/// (зеркало `minor_version()` из `init/config.rs`).
fn minor_version() -> String {
    env!("CARGO_PKG_VERSION")
        .rsplit_once('.')
        .map(|(prefix, _)| prefix.to_string())
        .unwrap()
}

/// Заменяет версионные зависимости сгенерированного `Cargo.toml` на path-
/// зависимости к крейтам этого воркспейса (только `/` — TOML-пути).
fn patch_to_path_deps(project: &Path) {
    let toml = std::fs::read_to_string(project.join("Cargo.toml")).expect("read Cargo.toml");
    let v = minor_version();
    let fw = repo_root()
        .join("crates")
        .join("light-fw")
        .to_string_lossy()
        .replace('\\', "/");
    let core = repo_root()
        .join("crates")
        .join("light-core")
        .to_string_lossy()
        .replace('\\', "/");
    let form = repo_root()
        .join("crates")
        .join("light-element-form")
        .to_string_lossy()
        .replace('\\', "/");
    let validation = repo_root()
        .join("crates")
        .join("light-behavior-validation")
        .to_string_lossy()
        .replace('\\', "/");

    let mut out = String::new();
    for line in toml.lines() {
        let line = if line.starts_with("light-fw =") {
            if line.starts_with(&format!("light-fw = \"{}\"", v)) {
                format!("light-fw = {{ path = \"{}\" }}", fw)
            } else {
                line.replace(
                    &format!("version = \"{}\"", v),
                    &format!("path = \"{}\"", fw),
                )
            }
        } else if line.starts_with("light-fw-core =") {
            line.replace(
                &format!("version = \"{}\"", v),
                &format!("path = \"{}\"", core),
            )
        } else if line.starts_with("light-fw-element-form =") {
            line.replace(
                &format!("light-fw-element-form = \"{}\"", v),
                &format!("light-fw-element-form = {{ path = \"{}\" }}", form),
            )
        } else if line.starts_with("light-fw-behavior-validation =") {
            line.replace(
                &format!("light-fw-behavior-validation = \"{}\"", v),
                &format!(
                    "light-fw-behavior-validation = {{ path = \"{}\" }}",
                    validation
                ),
            )
        } else {
            line.to_string()
        };
        out.push_str(&line);
        out.push('\n');
    }
    std::fs::write(project.join("Cargo.toml"), out).expect("write Cargo.toml");
}

/// Копирует `Cargo.lock` воркспейса в проект: версии зафиксированы так, как
/// они есть в локальном кэше реестра, и offline-решение детерминировано.
fn copy_workspace_lock(project: &Path) {
    std::fs::copy(repo_root().join("Cargo.lock"), project.join("Cargo.lock"))
        .expect("copy Cargo.lock");
}

/// `cargo check --offline` в проекте с общим target-каталогом.
fn check_offline(project: &Path, target_dir: &Path, label: &str) {
    let output = Command::new("cargo")
        .args(["check", "--offline"])
        .arg("--target-dir")
        .arg(target_dir)
        .current_dir(project)
        .env("CARGO_NET_OFFLINE", "true")
        .output()
        .expect("run cargo check");
    assert!(
        output.status.success(),
        "[{label}] cargo check --offline завершился с ошибкой ({}):\nstdout: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Полный цикл для одного варианта: план → скелет → path-депы → lock → check.
fn check_init_variant(
    label: &str,
    name: &str,
    template: Option<InitTemplate>,
    components: Vec<InitComponent>,
    minimal: bool,
    headless: bool,
) {
    let dir = tempdir().expect("tempdir");
    let project = dir.path().join(name);
    let options = InitOptions {
        name: name.to_string(),
        path: Some(project.clone()),
        minimal,
        components,
        template,
        headless,
    };
    let plan = plan(&options).expect("plan");
    scaffold(&plan).expect("scaffold");
    patch_to_path_deps(&plan.directory);
    copy_workspace_lock(&plan.directory);

    let target_dir = repo_root().join("target").join("temp").join("s17-target");
    std::fs::create_dir_all(&target_dir).expect("create target dir");
    check_offline(&plan.directory, &target_dir, label);
}

/// S1.7 (BUG-09): `light init --template counter` — сгенерированный проект
/// компилируется (offline, path-зависимости).
#[test]
fn init_counter_compiles_offline() {
    check_init_variant(
        "counter",
        "s17-counter",
        Some(InitTemplate::Counter),
        vec![],
        false,
        false,
    );
}

/// S1.7 (BUG-09): `light init --template todo` — `v-model`/`v-for`/`v-if`
/// компилируются.
#[test]
fn init_todo_compiles_offline() {
    check_init_variant(
        "todo",
        "s17-todo",
        Some(InitTemplate::Todo),
        vec![],
        false,
        false,
    );
}

/// S1.7 (BUG-09): `light init --template calculator` — обработчики кнопок
/// компилируются.
#[test]
fn init_calculator_compiles_offline() {
    check_init_variant(
        "calculator",
        "s17-calculator",
        Some(InitTemplate::Calculator),
        vec![],
        false,
        false,
    );
}

/// S1.7 (BUG-09): `light init` без шаблона — базовый проект компилируется.
#[test]
fn init_base_no_template_compiles_offline() {
    check_init_variant("base", "s17-base", None, vec![], false, false);
}

/// S1.7 (BUG-09): `light init --minimal` — скелет без `.gitignore`/`light.lock`
/// компилируется.
#[test]
fn init_minimal_compiles_offline() {
    check_init_variant("minimal", "s17-minimal", None, vec![], true, false);
}

/// S1.7 (BUG-09): `light init --headless` — проект только на `light-fw-core`
/// (без GUI) компилируется.
#[test]
fn init_headless_compiles_offline() {
    check_init_variant("headless", "s17-headless", None, vec![], false, true);
}
