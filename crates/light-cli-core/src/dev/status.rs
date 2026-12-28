//! ТЗ 0.25.0 S2.4: чистые функции статуса экземпляра `light dev`.
//!
//! [`status_json`] строит машиночитаемый ответ `light dev --status --json`
//! (живой sidecar → `running:true`; отсутствие/протухание → `running:false`,
//! `phase:null`, `ok:true`). [`wait_ready_step`] — чистая логика ожидания
//! готовности для `--status --wait-ready`. Ошибка тайм-аута —
//! [`not_ready_json`] с кодом [`DEV_NOT_READY_CODE`] (exit 3).

use std::time::Instant;

use serde_json::{Value, json};

use crate::dev::instance::Sidecar;
use crate::dev::lifecycle::DevPhase;
use crate::output::error_json;

/// Project-relative путь к логу фонового `--detach` (с `/`).
pub const LOG_REL_PATH: &str = ".light/agent-sessions/dev-detach.log";

/// Код ошибки тайм-аута `--wait-ready` (exit 3).
pub const DEV_NOT_READY_CODE: &str = "dev_not_ready";

/// Project-relative каталог agent-сессии из sidecar
/// (`.light/agent-sessions/<id>`); `None`, если `session_id` нет.
pub fn session_dir(sidecar: &Sidecar) -> Option<String> {
    sidecar
        .session_id
        .as_ref()
        .map(|id| format!(".light/agent-sessions/{id}"))
}

/// Готов ли экземпляр: фаза `Ready` и флаг `ready`.
pub fn is_ready(sidecar: &Sidecar) -> bool {
    sidecar.phase == DevPhase::Ready && sidecar.ready && sidecar.app_pid.is_some()
}

/// Строит JSON-объект статуса `light dev --status --json`.
///
/// `sidecar: None` (нет файла или протухший lock) — экземпляр не запущен:
/// `ok:true`, `running:false`, `phase:null`, PID/порты/сессия `null`. Живой
/// `Some(sc)` — факты из sidecar, `ok:true`, `running:true`, `session_dir`
/// выводится из `session_id`.
pub fn status_json(sidecar: Option<&Sidecar>) -> Value {
    match sidecar {
        Some(sc) => json!({
            "ok": true,
            "running": true,
            "phase": sc.phase,
            "build_status": sc.build_status,
            "app_ready": is_ready(sc),
            "app_pid": sc.app_pid,
            "supervisor_pid": sc.supervisor_pid,
            "devtools_port": sc.devtools_port,
            "web_port": sc.web_port,
            "session_dir": session_dir(sc),
            "log_path": LOG_REL_PATH,
            "started_at": sc.started_at,
        }),
        None => json!({
            "ok": true,
            "running": false,
            "phase": Value::Null,
            "build_status": Value::Null,
            "app_ready": false,
            "app_pid": Value::Null,
            "supervisor_pid": Value::Null,
            "devtools_port": Value::Null,
            "web_port": Value::Null,
            "session_dir": Value::Null,
            "log_path": LOG_REL_PATH,
        }),
    }
}

/// Решение одного шага ожидания готовности `--wait-ready`.
#[derive(Debug, Clone, PartialEq)]
pub enum ReadyDecision {
    /// Экземпляр жив и готов (фаза `Ready`, `ready == true`, есть `app_pid`).
    Ready(Sidecar),
    /// Ещё не готов и дедлайн не истёк — продолжить опрос.
    Pending,
    /// Дедлайн истёк — exit 3 / `dev_not_ready`.
    Timeout,
}

/// Один шаг `--wait-ready`: готовый живой sidecar важнее дедлайна (если
/// готовность уже видна — успех); иначе при истёкшем дедлайне — тайм-аут;
/// иначе — ожидание.
pub fn wait_ready_step(sidecar: Option<Sidecar>, now: Instant, deadline: Instant) -> ReadyDecision {
    if let Some(sc) = sidecar
        && is_ready(&sc)
    {
        return ReadyDecision::Ready(sc);
    }
    if now >= deadline {
        ReadyDecision::Timeout
    } else {
        ReadyDecision::Pending
    }
}

/// JSON-ошибка тайм-аута `--wait-ready` (`ok:false`, код `dev_not_ready`).
pub fn not_ready_json(timeout_secs: u64) -> String {
    error_json(
        DEV_NOT_READY_CODE,
        &format!("light dev не готов за {timeout_secs} с (--wait-ready)"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dev::lifecycle::{BuildStatus, DevPhase};
    use std::path::PathBuf;
    use std::time::Duration;

    fn sidecar(
        phase: DevPhase,
        build_status: BuildStatus,
        ready: bool,
        app_pid: Option<u32>,
        session_id: Option<&str>,
    ) -> Sidecar {
        Sidecar {
            schema: 1,
            supervisor_pid: 4242,
            app_pid,
            devtools_port: 9229,
            web_port: Some(9228),
            ready,
            phase,
            build_status,
            session_id: session_id.map(str::to_owned),
            workspace_root: Some(PathBuf::from("/ws")),
            package_root: Some(PathBuf::from("/pkg")),
            binary: None,
            started_at: "2026-12-05T12:00:00Z".to_owned(),
        }
    }

    #[test]
    fn status_json_not_running() {
        let v = status_json(None);
        assert_eq!(v["ok"], true);
        assert_eq!(v["running"], false);
        assert!(v["phase"].is_null());
        assert!(v["build_status"].is_null());
        assert_eq!(v["app_ready"], false);
        assert!(v["app_pid"].is_null());
        assert!(v["supervisor_pid"].is_null());
        assert!(v["devtools_port"].is_null());
        assert!(v["web_port"].is_null());
        assert!(v["session_dir"].is_null());
        assert_eq!(v["log_path"], LOG_REL_PATH);
    }

    #[test]
    fn status_json_running_ready_with_session() {
        let sc = sidecar(
            DevPhase::Ready,
            BuildStatus::Succeeded,
            true,
            Some(777),
            Some("2026-12-05_12-00-00_a1b2c"),
        );
        let v = status_json(Some(&sc));
        assert_eq!(v["ok"], true);
        assert_eq!(v["running"], true);
        assert_eq!(v["phase"], "ready");
        assert_eq!(v["build_status"], "succeeded");
        assert_eq!(v["app_ready"], true);
        assert_eq!(v["app_pid"], 777);
        assert_eq!(v["supervisor_pid"], 4242);
        assert_eq!(v["devtools_port"], 9229);
        assert_eq!(v["web_port"], 9228);
        assert_eq!(
            v["session_dir"],
            ".light/agent-sessions/2026-12-05_12-00-00_a1b2c"
        );
        assert_eq!(v["log_path"], LOG_REL_PATH);
    }

    #[test]
    fn status_json_running_not_ready_no_session() {
        let sc = sidecar(DevPhase::Building, BuildStatus::Running, false, None, None);
        let v = status_json(Some(&sc));
        assert_eq!(v["running"], true);
        assert_eq!(v["phase"], "building");
        assert_eq!(v["app_ready"], false);
        assert!(v["app_pid"].is_null());
        assert!(v["session_dir"].is_null());
    }

    #[test]
    fn wait_ready_step_pending_ready_timeout() {
        let now = Instant::now();
        let future = now + Duration::from_secs(10);
        let past = now - Duration::from_secs(1);
        let not_ready = sidecar(DevPhase::Building, BuildStatus::Running, false, None, None);
        let ready = sidecar(DevPhase::Ready, BuildStatus::Succeeded, true, Some(1), None);
        assert_eq!(
            wait_ready_step(Some(not_ready.clone()), now, future),
            ReadyDecision::Pending
        );
        assert_eq!(wait_ready_step(None, now, future), ReadyDecision::Pending);
        assert_eq!(
            wait_ready_step(Some(ready.clone()), now, future),
            ReadyDecision::Ready(ready.clone())
        );
        // Готовность важнее дедлайна.
        assert_eq!(
            wait_ready_step(Some(ready), now, past),
            ReadyDecision::Ready(ready_clone())
        );
        assert_eq!(wait_ready_step(None, now, past), ReadyDecision::Timeout);
        assert_eq!(
            wait_ready_step(Some(not_ready), now, past),
            ReadyDecision::Timeout
        );
    }

    fn ready_clone() -> Sidecar {
        sidecar(DevPhase::Ready, BuildStatus::Succeeded, true, Some(1), None)
    }

    #[test]
    fn not_ready_json_shape() {
        let s = not_ready_json(1);
        let v: Value = serde_json::from_str(&s).expect("valid json");
        assert_eq!(v["ok"], false);
        assert_eq!(v["error"]["code"], DEV_NOT_READY_CODE);
        assert!(
            v["error"]["message"]
                .as_str()
                .is_some_and(|m| !m.is_empty())
        );
    }
}
