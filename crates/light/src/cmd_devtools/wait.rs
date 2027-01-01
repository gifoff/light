//! ТЗ 0.25.0 S2.3: `light devtools wait` — опрос через протокол DevTools.

use std::time::{Duration, Instant};

use clap::Args;
use light_fw_cli_core::devtools::{DEFAULT_PORT, DevtoolsError, WindowTarget, send_request};
use light_fw_cli_core::output::{EXIT_ERROR, EXIT_OK, error_json};
use light_fw_cli_core::wait::WaitCondition;

use super::log_action;

/// Аргументы `light devtools wait`.
#[derive(Args, Debug)]
#[command(group(
    clap::ArgGroup::new("wait_condition")
        .required(true)
        .multiple(false)
        .args(["node", "state"])
))]
pub struct WaitArgs {
    /// Порт DevTools (по умолчанию 9229).
    #[arg(long, default_value_t = DEFAULT_PORT)]
    pub port: u16,
    /// Выдавать JSON как есть.
    #[arg(long, default_value_t = false)]
    pub json: bool,
    /// Ожидать появление узла с ключом (или исчезновение с `--absent`).
    #[arg(long)]
    pub node: Option<String>,
    /// Ожидать значение состояния: `<field>=<json>` (верхний уровень `state`).
    #[arg(long)]
    pub state: Option<String>,
    /// Ожидать исчезновения узла `--node` (только с `--node`).
    #[arg(long, default_value_t = false)]
    pub absent: bool,
    /// Таймаут ожидания в миллисекундах (по умолчанию 5000).
    #[arg(long, default_value_t = 5000)]
    pub timeout_ms: u64,
    /// Интервал между опросами в миллисекундах (по умолчанию 100).
    #[arg(long, default_value_t = 100)]
    pub interval_ms: u64,
}

/// Строит чистое условие из аргументов (валидация конфликтов/JSON).
pub fn build_condition(args: &WaitArgs) -> Result<WaitCondition, DevtoolsError> {
    if args.absent && args.node.is_none() {
        return Err(DevtoolsError::BadArgs(
            "--absent requires --node".to_owned(),
        ));
    }
    if let Some(node) = &args.node {
        if node.trim().is_empty() {
            return Err(DevtoolsError::BadArgs(
                "--node expects non-empty key".to_owned(),
            ));
        }
        return Ok(WaitCondition::node(node.clone(), args.absent));
    }
    if let Some(state) = &args.state {
        return WaitCondition::parse_state(state);
    }
    Err(DevtoolsError::BadArgs(
        "wait requires --node <key> or --state <field>=<json>".to_owned(),
    ))
}

/// Печатает ошибку (JSON в stdout или текст в stderr) и возвращает exit 1.
fn emit_error(json: bool, code: &str, message: &str) -> i32 {
    if json {
        println!("{}", error_json(code, message));
    } else {
        eprintln!("{message}");
    }
    EXIT_ERROR
}

/// Печатает успех: `ok` или одна JSON-строка с деталями условия.
fn emit_success(condition: &WaitCondition, attempts: u64, json: bool) {
    if !json {
        println!("ok");
        return;
    }
    let value = match condition {
        WaitCondition::NodePresent(key) | WaitCondition::NodeAbsent(key) => serde_json::json!({
            "ok": true,
            "condition": "node",
            "node": key,
            "absent": condition.is_absent(),
            "attempts": attempts,
        }),
        WaitCondition::StateEquals { field, value } => serde_json::json!({
            "ok": true,
            "condition": "state",
            "field": field,
            "value": value,
            "attempts": attempts,
        }),
    };
    println!("{value}");
}

/// Выполняет `wait`: опрос через `FIND` (`--node`) или `SNAPSHOT` (`--state`).
pub fn run(
    args: &WaitArgs,
    window: Option<WindowTarget>,
    cwd: &std::path::Path,
) -> anyhow::Result<i32> {
    let condition = match build_condition(args) {
        Ok(condition) => condition,
        Err(e) => return Ok(emit_error(args.json, e.code(), &e.to_string())),
    };
    let request = condition.poll_request(window);
    let deadline = Instant::now() + Duration::from_millis(args.timeout_ms);
    let mut attempts: u64 = 0;
    loop {
        attempts += 1;
        let raw = match send_request(args.port, &request) {
            Ok(raw) => raw,
            Err(e) => {
                let _ = log_action(cwd, &request, &format!("error: {e}"));
                return Ok(emit_error(args.json, e.code(), &e.to_string()));
            }
        };
        if condition.matches(&raw) {
            let _ = log_action(cwd, &request, &raw);
            emit_success(&condition, attempts, args.json);
            return Ok(EXIT_OK);
        }
        // Явные ошибки сервера/окна прерывают ожидание без бесконечного
        // ретрая (сетевые/пировые ошибки отсекаются выше в send_request).
        let trimmed = raw.trim();
        if trimmed.contains("unknown window") {
            let id = window.map(WindowTarget::id);
            let err = DevtoolsError::UnknownWindow { id };
            let _ = log_action(cwd, &request, &raw);
            return Ok(emit_error(args.json, err.code(), &err.to_string()));
        }
        if trimmed.starts_with("error:") {
            let err = DevtoolsError::BadResponse(trimmed.to_owned());
            let _ = log_action(cwd, &request, &raw);
            return Ok(emit_error(args.json, err.code(), &err.to_string()));
        }
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        let remaining = deadline.saturating_duration_since(now);
        let interval = Duration::from_millis(args.interval_ms);
        let wait = interval.min(remaining);
        if !wait.is_zero() {
            std::thread::sleep(wait);
        } else {
            std::thread::yield_now();
        }
    }
    let err = DevtoolsError::WaitTimeout {
        timeout_ms: args.timeout_ms,
    };
    let _ = log_action(cwd, &request, &format!("error: {err}"));
    Ok(emit_error(args.json, err.code(), &err.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    fn parse(args: &[&str]) -> WaitArgs {
        let cli = crate::Cli::try_parse_from(args).expect("parse wait");
        match cli.command {
            crate::Command::Devtools(a) => match a.cmd {
                crate::cmd_devtools::DevtoolsCmd::Wait(w) => w,
                _ => panic!("ожидался Wait"),
            },
            _ => panic!("ожидался Devtools"),
        }
    }

    /// Дефолты таймаута/интервала и разбор `--node`/`--state`; `--absent`
    /// без `--node` и невалидный JSON — `devtools_bad_args`.
    #[test]
    fn wait_args_defaults_and_validation() {
        let w = parse(&["light", "devtools", "wait", "--node", "x"]);
        assert_eq!(w.timeout_ms, 5000);
        assert_eq!(w.interval_ms, 100);
        assert!(!w.absent);
        assert!(build_condition(&w).expect("node").matches(r#"{"key":"x"}"#));

        let w = parse(&[
            "light",
            "devtools",
            "wait",
            "--state",
            "count=3",
            "--timeout-ms",
            "250",
            "--interval-ms",
            "50",
        ]);
        assert_eq!(w.timeout_ms, 250);
        assert_eq!(w.interval_ms, 50);
        assert!(
            build_condition(&w)
                .expect("state")
                .matches(r#"{"state":{"count":3}}"#)
        );

        let w = parse(&[
            "light", "devtools", "wait", "--state", "count=3", "--absent",
        ]);
        let err = build_condition(&w).expect_err("absent без node");
        assert_eq!(err.code(), "devtools_bad_args");

        let w = parse(&["light", "devtools", "wait", "--state", "count={bad}"]);
        let err = build_condition(&w).expect_err("bad json");
        assert_eq!(err.code(), "devtools_bad_args");
    }

    /// `--node` и `--state` взаимоисключающие и обязательные (clap exit 2).
    #[test]
    fn wait_args_condition_conflicts_are_clap_errors() {
        assert!(
            crate::Cli::try_parse_from(["light", "devtools", "wait"]).is_err(),
            "без условия — ошибка"
        );
        assert!(
            crate::Cli::try_parse_from([
                "light", "devtools", "wait", "--node", "x", "--state", "count=1"
            ])
            .is_err(),
            "оба условия — ошибка"
        );
    }
}
