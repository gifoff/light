//! Подкоманда `light build`: сборка приложения в release-режиме.
//!
//! Запускает `cargo build --release` (с опциональными фичами и дополнительными
//! аргументами), затем находит собранный бинарный файл и выводит его путь
//! и размер. Перед сборкой автоматически проверяет наличие недостающих
//! компонентов.
//!
//! ТЗ 0.25.0 S2.6a (C1): фазы (`check_components`, `cargo_build`,
//! `locate_binary`) с таймингами; `--json` — ровно один JSON-объект
//! [`light_fw_cli_core::build::BuildReport`] в stdout; `--quiet` подавляет
//! прогресс/статус (итоговые строки о бинарнике остаются в stdout, ошибки —
//! в stderr).

use std::io::IsTerminal;
use std::path::PathBuf;
use std::time::Instant;

use light_fw_cli_core::build::{
    self, BuildOptions, BuildPhaseStatus, BuildReport, BuildTimings, human_status_enabled,
};
use light_fw_cli_core::check::{
    AutoInstallMode, InteractionPolicy, ensure_components_present_with_policy_quiet,
    env_noninteractive,
};
use light_fw_cli_core::diagnostics::Diagnostic;
use light_fw_cli_core::process::SystemRunner;

use crate::interaction;

/// Аргументы подкоманды `build`.
#[derive(clap::Args, Debug)]
pub struct BuildArgs {
    /// Каталог проекта (по умолчанию — текущий).
    #[arg(default_value = ".")]
    pub path: PathBuf,
    /// Релизная сборка (по умолчанию). Для отладочной — `--no-release`.
    #[arg(short = 'r', long, default_value_t = true)]
    pub release: bool,
    /// Не релизная сборка.
    #[arg(long, conflicts_with = "release")]
    pub no_release: bool,
    /// Фичи для включения (через запятую).
    #[arg(short = 'f', long)]
    pub features: Vec<String>,
    /// Не включать дефолтные фичи.
    #[arg(long)]
    pub no_default_features: bool,
    /// Установить недостающие компоненты автоматически, не спрашивая.
    #[arg(long, conflicts_with = "no")]
    pub yes: bool,
    /// Не устанавливать недостающие компоненты автоматически: показать список
    /// и инструкции `light add`. Альтернативное имя: `--no-auto-install`.
    #[arg(long, alias = "no-auto-install", conflicts_with = "yes")]
    pub no: bool,
    /// ТЗ 0.25.0 S2.6a: машиночитаемый вывод — ровно один JSON-объект
    /// (`BuildReport`: `ok`, `total_ms`, `phases[]`, `binary?`, `size?`,
    /// `error?`).
    #[arg(long, default_value_t = false)]
    pub json: bool,
    /// ТЗ 0.25.0 S2.6a: подавить прогресс/человекочитаемый статус (ошибки
    /// остаются в stderr; итоговые строки о бинарнике сохраняются).
    #[arg(long, default_value_t = false)]
    pub quiet: bool,
    /// Не обращаться к сети при автоустановке компонентов.
    #[arg(long)]
    pub offline: bool,
    /// Обращаться к сети при автоустановке (переопределяет --offline/LIGHT_OFFLINE).
    #[arg(long)]
    pub online: bool,
    /// Дополнительные аргументы cargo (передаются как есть).
    #[arg(trailing_var_arg = true)]
    pub extra: Vec<String>,
}

/// Определяет имя бинарного файла через `cargo metadata`.
fn bin_name_from_metadata(cwd: &std::path::Path) -> anyhow::Result<String> {
    let output = std::process::Command::new("cargo")
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .current_dir(cwd)
        .output()
        .map_err(|e| anyhow::anyhow!("не удалось запустить cargo metadata: {e}"))?;
    if !output.status.success() {
        anyhow::bail!(
            "cargo metadata завершилась с ошибкой: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let json: serde_json::Value =
        serde_json::from_slice(&output.stdout).map_err(|e| anyhow::anyhow!("JSON parse: {e}"))?;
    // Берём первый пакет с bintype bin (обычно — корневой проект).
    for pkg in json
        .get("packages")
        .and_then(|p| p.as_array())
        .into_iter()
        .flatten()
    {
        for target in pkg
            .get("targets")
            .and_then(|t| t.as_array())
            .into_iter()
            .flatten()
        {
            if target
                .get("kind")
                .and_then(|k| k.as_array())
                .is_some_and(|kinds| kinds.contains(&serde_json::json!("bin")))
                && let Some(name) = target.get("name").and_then(|n| n.as_str())
            {
                return Ok(name.to_string());
            }
        }
    }
    anyhow::bail!("не удалось определить имя бинарного файла");
}

/// Печатает JSON-отчёт об ошибке и возвращает код 1 (для `--json`).
fn finish_json_error(mut timings: BuildTimings, started: Instant, error: Diagnostic) -> i32 {
    timings.finish(started);
    let mut report = BuildReport::from_timings(false, &timings);
    report.error = Some(error);
    println!("{}", report.to_json());
    1
}

/// Точка входа подкоманды `light build`.
pub fn run(args: BuildArgs) -> anyhow::Result<i32> {
    let offline = light_fw_cli_core::fetch::resolve_offline(
        args.offline,
        args.online,
        light_fw_cli_core::fetch::env_offline(),
    )
    .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    let release = args.release && !args.no_release;
    let cwd = PathBuf::from(&args.path);
    let started = Instant::now();
    let mut timings = BuildTimings::new();
    let human = human_status_enabled(args.quiet, args.json);

    if !cwd.exists() {
        let what = format!("каталог {} не существует", args.path.display());
        if args.json {
            let diag = Diagnostic::new(
                "invalid_path",
                what,
                "указанный путь не найден на диске",
                "укажите существующий каталог проекта `light build <путь>`",
            );
            return Ok(finish_json_error(timings, started, diag));
        }
        anyhow::bail!("{what}");
    }

    // Автоматическая проверка компонентов перед сборкой (C2: явная политика).
    let check_phase = Instant::now();
    let mut install_fn = |name: &str| -> light_fw_cli_core::Result<()> {
        // ТЗ 0.17.2: автоподгрузка явно уважает дефолтные фичи `light-fw`
        // (не отключает их); опция прописана в обоих вызовах.
        let opts = light_fw_cli_core::add::AddOptions {
            offline,
            default_features: true,
            ..Default::default()
        };
        let plan = light_fw_cli_core::add::plan_add(&cwd, name, &opts)?;
        let _ = light_fw_cli_core::add::apply_add(&cwd, &SystemRunner, &plan, &opts)?;
        Ok(())
    };
    // Политика (C2): явные флаги `--yes`/`--no`, TTY, `LIGHT_NONINTERACTIVE`.
    // `build` не имеет `--agent`, поэтому `agent` всегда `false`.
    let mode = if args.yes {
        AutoInstallMode::Yes
    } else if args.no {
        AutoInstallMode::No
    } else {
        AutoInstallMode::Ask
    };
    let policy = InteractionPolicy {
        mode,
        stdin_is_tty: std::io::stdin().is_terminal(),
        env_noninteractive: env_noninteractive(
            std::env::var("LIGHT_NONINTERACTIVE").ok().as_deref(),
        ),
        agent: false,
        prompt_timeout: std::time::Duration::from_secs(30),
    };
    let ready = match ensure_components_present_with_policy_quiet(
        &cwd,
        &mut install_fn,
        &policy,
        &mut |names, timeout| interaction::prompt_install(names, timeout),
        args.quiet || args.json,
    ) {
        Ok(ready) => ready,
        Err(e) => {
            timings.record(
                "check_components",
                BuildPhaseStatus::Failed,
                check_phase,
                Some(e.to_string()),
            );
            if args.json {
                return Ok(finish_json_error(timings, started, e.diagnostic()));
            }
            return Err(e.into());
        }
    };
    if !ready {
        timings.record(
            "check_components",
            BuildPhaseStatus::Failed,
            check_phase,
            Some("missing components".to_string()),
        );
        if args.json {
            let diag = Diagnostic::new(
                "missing_components",
                "light build: недостающие компоненты не установлены",
                "в шаблонах проекта используются компоненты, отсутствующие в зависимостях",
                "установите их вручную (`light add <компонент>`) или повторите с `--yes`",
            );
            return Ok(finish_json_error(timings, started, diag));
        }
        return Ok(1);
    }
    timings.record(
        "check_components",
        BuildPhaseStatus::Finished,
        check_phase,
        None,
    );

    let opts = BuildOptions {
        release,
        features: args.features.clone(),
        no_default_features: args.no_default_features,
        extra_cargo_args: args.extra.clone(),
        quiet: args.quiet || args.json,
    };

    if human {
        eprintln!(
            "⏳ Сборка (cargo build{})…",
            if release { " --release" } else { "" }
        );
    }

    let cargo_phase = Instant::now();
    let runner = SystemRunner;
    if let Err(e) = build::run_build(&runner, &cwd, &opts) {
        timings.record(
            "cargo_build",
            BuildPhaseStatus::Failed,
            cargo_phase,
            Some(e.to_string()),
        );
        if args.json {
            return Ok(finish_json_error(timings, started, e.diagnostic()));
        }
        return Err(e.into());
    }
    timings.record("cargo_build", BuildPhaseStatus::Finished, cargo_phase, None);

    // Определяем имя бинарного файла.
    let locate_phase = Instant::now();
    let bin_name = match bin_name_from_metadata(&cwd) {
        Ok(name) => name,
        Err(_) => {
            timings.record(
                "locate_binary",
                BuildPhaseStatus::Finished,
                locate_phase,
                Some("binary_name_not_detected".to_string()),
            );
            timings.finish(started);
            if args.json {
                let report = BuildReport::from_timings(true, &timings);
                println!("{}", report.to_json());
                return Ok(0);
            }
            if !args.quiet {
                eprintln!(
                    "light build: не удалось определить имя бинарника, пропускаю поиск файла"
                );
            }
            return Ok(0);
        }
    };

    // Ищем бинарный файл.
    let target_dir = cwd.join("target");
    let binary_path = build::locate_binary(&target_dir, &bin_name, release)?;
    let size = if binary_path.exists() {
        Some(
            std::fs::metadata(&binary_path)
                .map(|m| m.len())
                .unwrap_or(0),
        )
    } else {
        None
    };
    timings.record(
        "locate_binary",
        BuildPhaseStatus::Finished,
        locate_phase,
        (size.is_none()).then(|| "binary_not_found".to_string()),
    );
    timings.finish(started);

    if args.json {
        let mut report = BuildReport::from_timings(true, &timings);
        report.binary = Some(binary_path.display().to_string());
        report.size = size;
        println!("{}", report.to_json());
        return Ok(0);
    }

    if let Some(size) = size {
        println!("Бинарный файл: {}", binary_path.display());
        println!("Размер: {}", build::format_size(size));
    } else {
        eprintln!(
            "light build: бинарный файл не найден по пути {}",
            binary_path.display()
        );
    }

    Ok(0)
}
