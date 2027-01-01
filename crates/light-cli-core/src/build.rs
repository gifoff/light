//! Логика команды `light build`: сборка приложения через `cargo build --release`.
//!
//! Разделение на чистые функции ([`build_args`], [`locate_binary`],
//! [`format_size`]) и запуск процесса ([`run_build`]) позволяет тестировать
//! формирование аргументов и поиск бинарного файла без реального запуска cargo.

use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::diagnostics::Diagnostic;
use crate::error::{Error, Result};
use crate::process::CommandRunner;

/// Статус фазы сборки (стабильный JSON: `started|finished|failed`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuildPhaseStatus {
    /// Фаза началась.
    Started,
    /// Фаза успешно завершена.
    Finished,
    /// Фаза завершилась ошибкой.
    Failed,
}

/// Событие/фаза сборки с длительностью (стабильная JSON-схема).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildEvent {
    /// Имя фазы (`check_components`, `cargo_build`, `locate_binary`, …).
    pub name: String,
    /// Статус фазы.
    pub status: BuildPhaseStatus,
    /// Длительность фазы в миллисекундах.
    pub duration_ms: u64,
    /// Дополнительная деталь (опускается в JSON, если `None`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Тайминги сборки: список фаз и общее время.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildTimings {
    /// Фазы сборки.
    pub phases: Vec<BuildEvent>,
    /// Общее время в миллисекундах.
    pub total_ms: u64,
}

impl BuildTimings {
    /// Пустые тайминги.
    pub fn new() -> Self {
        Self::default()
    }

    /// Записывает завершённую/проваленную фазу (длительность — из `Instant`).
    pub fn record(
        &mut self,
        name: impl Into<String>,
        status: BuildPhaseStatus,
        started: Instant,
        detail: Option<String>,
    ) {
        self.phases.push(BuildEvent {
            name: name.into(),
            status,
            duration_ms: started.elapsed().as_millis() as u64,
            detail,
        });
    }

    /// Итоговое время от старта сборки.
    pub fn finish(&mut self, started: Instant) {
        self.total_ms = started.elapsed().as_millis() as u64;
    }
}

/// Итоговый отчёт сборки (`light build --json` — ровно один объект).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildReport {
    /// Успешна ли сборка.
    pub ok: bool,
    /// Суммарное время в миллисекундах.
    pub total_ms: u64,
    /// Фазы сборки.
    pub phases: Vec<BuildEvent>,
    /// Путь к собранному бинарнику (если определён).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binary: Option<String>,
    /// Размер бинарника в байтах (если файл найден).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// Диагностика ошибки (если `ok == false`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<Diagnostic>,
}

impl BuildReport {
    /// Создаёт отчёт из таймингов.
    pub fn from_timings(ok: bool, timings: &BuildTimings) -> Self {
        Self {
            ok,
            total_ms: timings.total_ms,
            phases: timings.phases.clone(),
            binary: None,
            size: None,
            error: None,
        }
    }

    /// Компактная JSON-строка (одна строка, стабильный порядок полей).
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// Печатать ли человекочитаемый прогресс/статус (`--quiet`/`--json` — нет).
pub fn human_status_enabled(quiet: bool, json: bool) -> bool {
    !quiet && !json
}

/// Форматирует длительность в миллисекундах для человекочитаемых логов.
pub fn format_timing_ms(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms} ms")
    } else {
        format!("{:.2} s", ms as f64 / 1000.0)
    }
}

/// Опции сборки.
#[derive(Debug, Clone, Default)]
pub struct BuildOptions {
    /// Релизная сборка (по умолчанию).
    pub release: bool,
    /// Фичи для включения (`--features a,b`).
    pub features: Vec<String>,
    /// Не включать дефолтные фичи (`--no-default-features`).
    pub no_default_features: bool,
    /// Дополнительные аргументы, передаваемые в `cargo build` как есть.
    pub extra_cargo_args: Vec<String>,
    /// Подавить прогресс/спиннер (`--quiet` или `--json`).
    pub quiet: bool,
}

impl BuildOptions {
    /// Опции по умолчанию: релизная сборка без фич.
    pub fn default_release() -> Self {
        Self {
            release: true,
            ..Self::default()
        }
    }
}

/// Формирует вектор аргументов для `cargo build`.
pub fn build_args(opts: &BuildOptions) -> Vec<String> {
    let mut args = vec!["build".to_string()];
    if opts.release {
        args.push("--release".to_string());
    }
    if opts.no_default_features {
        args.push("--no-default-features".to_string());
    }
    if !opts.features.is_empty() {
        args.push("--features".to_string());
        args.push(opts.features.join(","));
    }
    args.extend(opts.extra_cargo_args.iter().cloned());
    args
}

/// Запускает `cargo build` и проверяет код возврата.
pub fn run_build(
    runner: &dyn CommandRunner,
    cwd: &Path,
    opts: &BuildOptions,
) -> Result<crate::process::CommandOutput> {
    let label = if opts.release {
        "Сборка (cargo build --release)"
    } else {
        "Сборка (cargo build)"
    };
    let args = build_args(opts);
    let output = if opts.quiet {
        runner.run("cargo", &args, Some(cwd))?
    } else {
        runner.run_with_progress("cargo", &args, Some(cwd), label)?
    };
    if !output.success() {
        return Err(Error::CommandFailed {
            program: "cargo build".to_string(),
            code: output.status,
            stderr: output.stderr.trim().to_string(),
        });
    }
    Ok(output)
}

/// Определяет путь к собранному бинарнику.
///
/// Ищет `<target_dir>/<release|debug>/<bin_name>` с учётом расширения `.exe`
/// на Windows.
pub fn locate_binary(target_dir: &Path, bin_name: &str, release: bool) -> Result<PathBuf> {
    let profile = if release { "release" } else { "debug" };
    let base = target_dir.join(profile).join(bin_name);
    let candidates = [
        format!("{}.exe", base.display()),
        base.to_string_lossy().into_owned(),
    ];
    for candidate in &candidates {
        let p = PathBuf::from(candidate);
        if p.exists() {
            return Ok(p);
        }
    }
    // Возвращаем ожидаемый путь, даже если файл не найден — вызывающий код
    // может отобразить его пользователю.
    Ok(candidates[0].clone().into())
}

/// Форматирует размер файла в человекочитаемом виде.
pub fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.1} GiB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_build_args() {
        let opts = BuildOptions::default_release();
        assert_eq!(build_args(&opts), vec!["build", "--release"]);
    }

    #[test]
    fn debug_build_args() {
        let opts = BuildOptions::default();
        assert_eq!(build_args(&opts), vec!["build"]);
    }

    #[test]
    fn build_args_with_features() {
        let mut opts = BuildOptions::default_release();
        opts.features = vec!["a".to_string(), "b".to_string()];
        assert_eq!(
            build_args(&opts),
            vec!["build", "--release", "--features", "a,b"]
        );
    }

    #[test]
    fn build_args_no_default_features() {
        let mut opts = BuildOptions::default_release();
        opts.no_default_features = true;
        assert_eq!(
            build_args(&opts),
            vec!["build", "--release", "--no-default-features"]
        );
    }

    #[test]
    fn build_args_with_extra() {
        let mut opts = BuildOptions::default_release();
        opts.extra_cargo_args = vec!["--jobs".to_string(), "4".to_string()];
        assert_eq!(build_args(&opts), vec!["build", "--release", "--jobs", "4"]);
    }

    #[test]
    fn format_size_bytes() {
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(1023), "1023 B");
    }

    #[test]
    fn format_size_kib() {
        assert_eq!(format_size(1024), "1.0 KiB");
        assert_eq!(format_size(1536), "1.5 KiB");
    }

    #[test]
    fn format_size_mib() {
        assert_eq!(format_size(1024 * 1024), "1.0 MiB");
        assert_eq!(format_size(2 * 1024 * 1024 + 512 * 1024), "2.5 MiB");
    }

    #[test]
    fn format_size_gib() {
        assert_eq!(format_size(1024 * 1024 * 1024), "1.0 GiB");
    }

    #[test]
    fn locate_binary_existent() {
        let dir = std::env::temp_dir().join(format!("light-build-test-{}", std::process::id()));
        let release_dir = dir.join("release");
        if let Err(e) = std::fs::create_dir_all(&release_dir) {
            eprintln!("skip: cannot create temp dir: {e}");
            return;
        }
        let bin = release_dir.join("myapp.exe");
        std::fs::write(&bin, b"fake").unwrap();
        let found = locate_binary(&dir, "myapp", true).unwrap();
        assert_eq!(found, bin);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn locate_binary_nonexistent_returns_expected_path() {
        let dir = std::env::temp_dir().join("light-build-missing");
        let expected = dir.join("release").join("nothere.exe");
        let found = locate_binary(&dir, "nothere", true).unwrap();
        assert_eq!(found, expected);
    }

    #[test]
    fn build_report_json_schema() {
        let start = Instant::now();
        let mut timings = BuildTimings::new();
        timings.record("check_components", BuildPhaseStatus::Finished, start, None);
        timings.total_ms = 42;
        let mut report = BuildReport::from_timings(true, &timings);
        report.binary = Some("target/release/app".to_string());
        report.size = Some(1024);
        let json = report.to_json();
        assert!(!json.contains('\n'), "one line: {json}");
        let v: serde_json::Value = serde_json::from_str(&json).expect("valid json");
        assert_eq!(v["ok"], true);
        assert_eq!(v["total_ms"], 42);
        assert_eq!(v["phases"][0]["name"], "check_components");
        assert_eq!(v["phases"][0]["status"], "finished");
        assert!(v["phases"][0]["duration_ms"].is_u64());
        assert!(v["phases"][0].get("detail").is_none(), "detail omitted");
        assert_eq!(v["binary"], "target/release/app");
        assert_eq!(v["size"], 1024);
        assert!(v.get("error").is_none());
        // Стабильная схема десериализуется обратно.
        let back: BuildReport = serde_json::from_str(&json).expect("roundtrip");
        assert_eq!(back, report);
    }

    #[test]
    fn build_report_error_diagnostic_in_json() {
        let mut report = BuildReport::from_timings(false, &BuildTimings::new());
        report.error = Some(Diagnostic::new(
            "command_failed",
            "команда `cargo build` завершилась с кодом 101",
            "ошибка компиляции",
            "исправьте ошибки и повторите `light build`",
        ));
        let v: serde_json::Value = serde_json::from_str(&report.to_json()).expect("json");
        assert_eq!(v["ok"], false);
        assert_eq!(v["error"]["code"], "command_failed");
        assert_eq!(
            v["error"]["what"],
            "команда `cargo build` завершилась с кодом 101"
        );
        assert_eq!(v["error"]["why"], "ошибка компиляции");
        assert!(
            v["error"]["action"]
                .as_str()
                .unwrap()
                .contains("light build")
        );
    }

    #[test]
    fn timing_formatting_and_quiet_decision() {
        assert_eq!(format_timing_ms(0), "0 ms");
        assert_eq!(format_timing_ms(999), "999 ms");
        assert_eq!(format_timing_ms(1500), "1.50 s");
        assert!(human_status_enabled(false, false));
        assert!(!human_status_enabled(true, false));
        assert!(!human_status_enabled(false, true));
        assert!(!human_status_enabled(true, true));
    }
}
