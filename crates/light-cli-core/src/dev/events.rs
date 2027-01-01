//! ТЗ 0.25.0 S2.6a (C1): NDJSON-события `light dev --json` (foreground).
//!
//! Схема — одна JSON-строка на событие в stdout:
//! * `{"event":"phase","phase":"<DevPhase>","build_status":"<BuildStatus>"}`
//! * `{"event":"build","status":"<BuildStatus>","duration_ms":<u64>}`
//! * `{"event":"ready","phase":"ready","build_status":"succeeded","app_pid":<u32>,"devtools_port":<u16>}`
//! * `{"event":"error","diagnostic":{"code","what","why","action"}}`
//!
//! Фазы берутся из той же машины состояний [`super::lifecycle`], что и
//! sidecar (`DevEvent`/`transition`), — дублирующего state machine нет.

use crate::dev::lifecycle::{BuildStatus, DevPhase};
use crate::diagnostics::Diagnostic;

/// Событие смены фазы (`phase`/`build_status`).
pub fn phase_event_json(phase: DevPhase, build_status: BuildStatus) -> String {
    serde_json::json!({
        "event": "phase",
        "phase": phase,
        "build_status": build_status,
    })
    .to_string()
}

/// Событие результата сборки с длительностью.
pub fn build_event_json(status: BuildStatus, duration_ms: u64) -> String {
    serde_json::json!({
        "event": "build",
        "status": status,
        "duration_ms": duration_ms,
    })
    .to_string()
}

/// Событие готовности приложения.
pub fn ready_event_json(app_pid: Option<u32>, devtools_port: u16) -> String {
    serde_json::json!({
        "event": "ready",
        "phase": DevPhase::Ready,
        "build_status": BuildStatus::Succeeded,
        "app_pid": app_pid,
        "devtools_port": devtools_port,
    })
    .to_string()
}

/// Событие ошибки (вложенная [`Diagnostic`] `code/what/why/action`).
pub fn error_event_json(diagnostic: &Diagnostic) -> String {
    serde_json::json!({
        "event": "error",
        "diagnostic": diagnostic,
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ndjson_events_have_stable_shapes() {
        let phase = phase_event_json(DevPhase::Building, BuildStatus::Running);
        let v: serde_json::Value = serde_json::from_str(&phase).expect("phase json");
        assert_eq!(v["event"], "phase");
        assert_eq!(v["phase"], "building");
        assert_eq!(v["build_status"], "running");

        let build = build_event_json(BuildStatus::Succeeded, 123);
        let v: serde_json::Value = serde_json::from_str(&build).expect("build json");
        assert_eq!(v["event"], "build");
        assert_eq!(v["status"], "succeeded");
        assert_eq!(v["duration_ms"], 123);

        let ready = ready_event_json(Some(42), 9229);
        let v: serde_json::Value = serde_json::from_str(&ready).expect("ready json");
        assert_eq!(v["event"], "ready");
        assert_eq!(v["phase"], "ready");
        assert_eq!(v["app_pid"], 42);
        assert_eq!(v["devtools_port"], 9229);

        let diag = Diagnostic::new("build_failed", "сборка не удалась", "ошибка", "исправьте");
        let err = error_event_json(&diag);
        let v: serde_json::Value = serde_json::from_str(&err).expect("error json");
        assert_eq!(v["event"], "error");
        assert_eq!(v["diagnostic"]["code"], "build_failed");
        assert_eq!(v["diagnostic"]["what"], "сборка не удалась");
        assert_eq!(v["diagnostic"]["why"], "ошибка");
        assert_eq!(v["diagnostic"]["action"], "исправьте");
        for line in [phase, build, ready, err] {
            assert!(
                !line.contains('\n'),
                "NDJSON line must be single line: {line}"
            );
        }
    }
}
