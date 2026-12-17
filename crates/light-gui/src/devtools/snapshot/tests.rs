//! ТЗ 0.23.0 (Phase C): тесты `snapshot_json_with_metrics` и сериализации
//! `DevToolsSnapshot` (поле `metrics`).

use super::*;
use crate::devtools::metrics::DurationStats;

/// Снимок «в полном виде» (все поля, метрики ещё не подмешаны).
const SNAPSHOT_JSON: &str = r#"{"window_token":1,"vdom":{"tag":"div"},"state":{},"layout":null}"#;

/// Метрики для проверок.
fn test_metrics() -> DevToolsMetrics {
    DevToolsMetrics {
        fps: 60.0,
        idle_ms: Some(16.0),
        frame_ms: DurationStats {
            count: 10,
            last: Some(16.0),
            avg: Some(15.5),
            max: Some(20.0),
        },
        diff_ms: DurationStats {
            count: 10,
            last: None,
            avg: None,
            max: None,
        },
        layout_ms: DurationStats {
            count: 10,
            last: Some(5.0),
            avg: Some(5.0),
            max: Some(5.0),
        },
        click_ms: DurationStats {
            count: 2,
            last: Some(3.0),
            avg: Some(3.0),
            max: Some(3.0),
        },
        click_to_frame_ms: DurationStats {
            count: 2,
            last: Some(20.0),
            avg: Some(20.0),
            max: Some(20.0),
        },
        count: 12,
    }
}

/// Подмешивает метрики в обычный снимок: поле появляется с правильными значениями.
#[test]
fn snapshot_json_with_metrics_adds_metrics() {
    let raw = SNAPSHOT_JSON;
    let metrics = test_metrics();
    let json = snapshot_json_with_metrics(raw, metrics);
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(value["window_token"], 1);
    assert_eq!(value["vdom"]["tag"], "div");
    assert_eq!(
        value["state"],
        serde_json::Value::Object(Default::default())
    );
    assert!(value["layout"].is_null());
    assert_eq!(value["metrics"]["fps"], 60.0);
    assert_eq!(value["metrics"]["idle_ms"], 16.0);
    assert_eq!(value["metrics"]["frame_ms"]["count"], 10);
    assert_eq!(value["metrics"]["frame_ms"]["max"], 20.0);
    assert_eq!(value["metrics"]["click_ms"]["count"], 2);
    assert_eq!(value["metrics"]["click_to_frame_ms"]["last"], 20.0);
    assert_eq!(value["metrics"]["count"], 12);
}

/// Если метрики уже есть в JSON — заменяются новыми значениями.
#[test]
fn snapshot_json_with_metrics_replaces_metrics() {
    let raw = r#"{"window_token":1,"vdom":{"tag":"div"},"state":{},"layout":null,"metrics":{"fps":1.0,"idle_ms":null,"frame_ms":{"count":1,"last":null,"avg":null,"max":null},"diff_ms":{"count":0,"last":null,"avg":null,"max":null},"layout_ms":{"count":0,"last":null,"avg":null,"max":null},"click_ms":{"count":0,"last":null,"avg":null,"max":null},"click_to_frame_ms":{"count":0,"last":null,"avg":null,"max":null},"count":1}}"#;
    let json = snapshot_json_with_metrics(raw, test_metrics());
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(value["metrics"]["fps"], 60.0);
    assert_eq!(value["metrics"]["frame_ms"]["count"], 10);
    assert_eq!(value["metrics"]["count"], 12);
}

/// `null` — passthrough: строка возвращается без изменений.
#[test]
fn snapshot_json_with_metrics_null_passthrough() {
    assert_eq!(snapshot_json_with_metrics("null", test_metrics()), "null");
}

/// Невалидный JSON — passthrough: строка возвращается без изменений.
#[test]
fn snapshot_json_with_metrics_bad_json_passthrough() {
    let raw = "это не json";
    assert_eq!(snapshot_json_with_metrics(raw, test_metrics()), raw);
}

/// Старый снимок (0.22.x, без поля `metrics`) разбирается, метрики подмешиваются.
#[test]
fn snapshot_json_with_metrics_old_json() {
    let raw = r#"{"window_token":7,"vdom":{"tag":"span"},"state":{"clicks":5}}"#;
    let json = snapshot_json_with_metrics(raw, test_metrics());
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(value["window_token"], 7);
    assert_eq!(value["state"]["clicks"], 5);
    assert_eq!(value["metrics"]["fps"], 60.0);
}

/// `metrics: None` не сериализуется (skip_serializing_if): ключа `metrics` нет.
#[test]
fn devtools_snapshot_metrics_none_not_serialized() {
    let snap = DevToolsSnapshot {
        window_token: 1,
        vdom: serde_json::json!({"tag": "div"}),
        state: serde_json::json!({}),
        layout: None,
        metrics: None,
    };
    let json = serde_json::to_string(&snap).unwrap();
    assert!(!json.contains("\"metrics\""), "сериализовано: {json}");
    let back: DevToolsSnapshot = serde_json::from_str(&json).unwrap();
    assert_eq!(back.metrics, None);
}

/// `metrics: Some(..)` сериализуется и разбирается обратно.
#[test]
fn devtools_snapshot_metrics_some_roundtrip() {
    let metrics = test_metrics();
    let snap = DevToolsSnapshot {
        window_token: 1,
        vdom: serde_json::json!({"tag": "div"}),
        state: serde_json::json!({}),
        layout: None,
        metrics: Some(metrics.clone()),
    };
    let json = serde_json::to_string(&snap).unwrap();
    assert!(json.contains("\"metrics\""), "сериализовано: {json}");
    let back: DevToolsSnapshot = serde_json::from_str(&json).unwrap();
    assert_eq!(back.metrics, Some(metrics));
}
