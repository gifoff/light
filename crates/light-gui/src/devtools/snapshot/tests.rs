//! ТЗ 0.23.0 (Phase C): тесты `snapshot_json_with_metrics` и сериализации
//! `DevToolsSnapshot` (поле `metrics`).

use super::*;
use crate::devtools::metrics::DurationStats;
use crate::devtools::{find_element, serialize_tree};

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
        schema_version: SNAPSHOT_SCHEMA_VERSION,
        windows: Vec::new(),
        a11y: None,
        widgets: None,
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
        schema_version: SNAPSHOT_SCHEMA_VERSION,
        windows: Vec::new(),
        a11y: None,
        widgets: None,
    };
    let json = serde_json::to_string(&snap).unwrap();
    assert!(json.contains("\"metrics\""), "сериализовано: {json}");
    let back: DevToolsSnapshot = serde_json::from_str(&json).unwrap();
    assert_eq!(back.metrics, Some(metrics));
}

// ─── ТЗ 0.25.0 S2.2: schema_version, windows, a11y, widgets, attrs/options ──

/// Дерево для S2.2-тестов: поле ввода `<text key="field">` + кнопка.
fn field_tree() -> light_vdom::VElement {
    use light_vdom::{ButtonType, NodeKind, VElement};
    VElement::container(
        "0",
        NodeKind::Window,
        vec![
            VElement::leaf(
                "field",
                NodeKind::TextField {
                    value: String::new(),
                    placeholder: String::new(),
                    disabled: false,
                    multiline: false,
                    resize: Default::default(),
                    masked: false,
                },
            )
            .with_tag("text"),
            VElement::container(
                "btn",
                NodeKind::Button {
                    disabled: false,
                    button_type: ButtonType::default(),
                },
                vec![],
            )
            .with_tag("button"),
        ],
    )
    .with_tag("window")
}

/// Новый снимок: `schema_version == 1`, старые поля на месте.
#[test]
fn snapshot_builder_schema_version_and_base_fields() {
    let tree = field_tree();
    let snap = SnapshotBuilder::new(7, tree)
        .with_state(serde_json::json!({"count": 3}))
        .build();
    assert_eq!(snap.schema_version, SNAPSHOT_SCHEMA_VERSION);
    assert_eq!(snap.window_token, 7);
    assert_eq!(snap.state["count"], 3);
    assert_eq!(snap.vdom["key"], "0");
    assert_eq!(snap.vdom["tag"], "window");
    assert!(snap.widgets.is_some(), "builder всегда заполняет widgets");
    assert_eq!(snap.widgets, Some(WidgetsSnapshot::default()));
    let json: serde_json::Value = serde_json::to_value(&snap).unwrap();
    assert_eq!(json["schema_version"], 1);
    assert_eq!(json["window_token"], 7);
    assert!(json.get("vdom").is_some());
    assert!(json.get("state").is_some());
    assert!(json.get("layout").is_some());
}

/// `windows`: несколько окон, активное/неактивное, rect в физических пикселях.
#[test]
fn snapshot_windows_two_windows_active_and_rect() {
    let snap = SnapshotBuilder::new(1, field_tree())
        .with_windows(vec![
            WindowInfo {
                id: 1,
                active: true,
                rect: RectJson {
                    x: 0.0,
                    y: 0.0,
                    w: 800.0,
                    h: 600.0,
                },
            },
            WindowInfo {
                id: 2,
                active: false,
                rect: RectJson {
                    x: 0.0,
                    y: 0.0,
                    w: 400.0,
                    h: 300.0,
                },
            },
        ])
        .build();
    assert_eq!(snap.windows.len(), 2);
    assert_eq!(snap.windows[0].id, 1);
    assert!(snap.windows[0].active);
    assert_eq!(snap.windows[0].rect.w, 800.0);
    assert_eq!(snap.windows[1].id, 2);
    assert!(!snap.windows[1].active);
    assert_eq!(snap.windows[1].rect.h, 300.0);
    let value = serde_json::to_value(&snap).unwrap();
    assert_eq!(value["windows"][0]["active"], true);
    assert_eq!(value["windows"][0]["rect"]["w"], 800.0);
    assert_eq!(value["windows"][1]["rect"]["h"], 300.0);
}

/// `a11y`: focused + журналы; `take_announcements` журнал не очищает.
#[test]
fn snapshot_a11y_focused_journals() {
    crate::a11y::clear_journal_for_test();
    crate::a11y::clear_focus_log_for_test();
    crate::a11y::record_focus_change(Some("field"));
    #[cfg(feature = "a11y-live")]
    {
        crate::a11y::set_enabled(true);
        let _ = crate::a11y::take_announcements();
        crate::a11y::announce("Сохранено", crate::a11y::Politeness::Assertive);
    }
    let snap = SnapshotBuilder::new(1, field_tree())
        .with_a11y(Some(A11ySnapshot::from_journals(Some("field".to_owned()))))
        .build();
    let a11y = snap.a11y.expect("a11y present");
    assert_eq!(a11y.focused.as_deref(), Some("field"));
    assert_eq!(a11y.focus_log.len(), 1);
    assert_eq!(a11y.focus_log[0].key, "field");
    #[cfg(feature = "a11y-live")]
    {
        assert_eq!(a11y.announcements.len(), 1);
        assert_eq!(a11y.announcements[0].message, "Сохранено");
        assert_eq!(a11y.announcements[0].politeness, "assertive");
        // Очередь AccessKit забрана, журнал снимка остаётся.
        let _ = crate::a11y::take_announcements();
        let again = A11ySnapshot::from_journals(Some("field".to_owned()));
        assert_eq!(again.announcements.len(), 1);
    }
    #[cfg(not(feature = "a11y-live"))]
    assert!(a11y.announcements.is_empty());
    crate::a11y::clear_journal_for_test();
    crate::a11y::clear_focus_log_for_test();
}

/// `widgets`: эффективные значения progress/tooltip/toast из дерева.
#[test]
fn snapshot_widgets_effective_values() {
    use light_vdom::{NodeKind, Size, VElement};
    let mut progress_fill = VElement::leaf("progress-fill", NodeKind::Column);
    progress_fill.style.width = Size::Percent(15.0);
    let progress = VElement::container(
        "progress",
        NodeKind::Custom("progress"),
        vec![progress_fill],
    );
    let tooltip = VElement::container(
        "tip",
        NodeKind::Custom("tooltip"),
        vec![VElement::leaf(
            "tooltip-text",
            NodeKind::Text {
                content: "Подсказка".to_owned(),
            },
        )],
    );
    let toast_container = VElement::container(
        "toasts",
        NodeKind::Custom("toast-container"),
        vec![
            VElement::leaf(
                "toast",
                NodeKind::Text {
                    content: "Первый".to_owned(),
                },
            ),
            VElement::leaf(
                "toast",
                NodeKind::Text {
                    content: "Второй".to_owned(),
                },
            ),
        ],
    );
    let mut overwide_fill = VElement::leaf("progress-fill", NodeKind::Column);
    overwide_fill.style.width = Size::Percent(200.0);
    let overwide = VElement::container(
        "progress-2",
        NodeKind::Custom("progress"),
        vec![overwide_fill],
    );
    let root = VElement::container(
        "0",
        NodeKind::Window,
        vec![progress, tooltip, toast_container, overwide],
    );
    let snap = SnapshotBuilder::new(1, root).build();
    let widgets = snap.widgets.expect("widgets present");
    assert_eq!(widgets.progress.len(), 2);
    assert_eq!(widgets.progress[0].key, "progress");
    assert!((widgets.progress[0].percent - 15.0).abs() < 1e-3);
    assert!((widgets.progress[1].percent - 100.0).abs() < 1e-3);
    assert_eq!(widgets.tooltips.len(), 1);
    assert_eq!(widgets.tooltips[0].key, "tip");
    assert_eq!(widgets.tooltips[0].text, "Подсказка");
    let texts: Vec<&str> = widgets.toasts.iter().map(|t| t.text.as_str()).collect();
    assert_eq!(texts, ["Первый", "Второй"]);
    assert!(widgets.toasts.iter().all(|t| t.key == "toast"));
    // Нет виджетов — пустые Vec (не None).
    let empty = SnapshotBuilder::new(1, field_tree())
        .build()
        .widgets
        .expect("widgets present");
    assert!(empty.progress.is_empty());
    assert!(empty.tooltips.is_empty());
    assert!(empty.toasts.is_empty());
}

/// BUG-04: validation применяется к дереву снимка/`TREE`/`FIND` через builder.
#[cfg(feature = "window")]
#[test]
fn snapshot_validation_attrs_in_vdom_tree_and_find() {
    use std::collections::HashMap;
    let mut validation = HashMap::new();
    validation.insert("field".to_owned(), "Обязательное поле".to_owned());
    let builder = SnapshotBuilder::new(1, field_tree()).with_validation(&validation);
    let tree_json = serialize_tree(builder.tree());
    let field_json = &tree_json["children"][0];
    assert_eq!(field_json["attrs"]["invalid"], "true");
    assert_eq!(field_json["attrs"]["aria-description"], "Обязательное поле");
    // Пустые attrs — всегда объект `{}`.
    let button = &tree_json["children"][1];
    assert_eq!(button["attrs"], serde_json::json!({}));
    // FIND по атрибуту валидации находит поле.
    let found = find_element(
        builder.tree(),
        None,
        r#"{"tag":"text","attr":{"invalid":"true"}}"#,
    )
    .expect("field found by invalid attr");
    assert_eq!(found["key"], "field");
    // SNAPSHOT.vdom (to_json) содержит пару attrs `["invalid","true"]`.
    let snap = builder.build();
    let field = &snap.vdom["children"][0];
    let attrs = field["attrs"].as_array().expect("attrs array in vdom");
    assert!(
        attrs
            .iter()
            .any(|pair| pair == &serde_json::json!(["invalid", "true"]))
    );
    assert!(attrs.iter().any(|pair| {
        pair == &serde_json::json!(["aria-description", "Обязательное поле"])
    }));
}

/// Старый raw JSON без новых полей парсится (defaults 0/пусто/None).
#[test]
fn devtools_snapshot_old_json_defaults_new_fields() {
    let snap: DevToolsSnapshot = serde_json::from_str(SNAPSHOT_JSON).unwrap();
    assert_eq!(snap.schema_version, 0);
    assert!(snap.windows.is_empty());
    assert!(snap.a11y.is_none());
    assert!(snap.widgets.is_none());
    assert!(snap.metrics.is_none());
}

/// `snapshot_json_with_metrics` сохраняет новые поля снимка.
#[test]
fn snapshot_json_with_metrics_preserves_new_fields() {
    let snap = SnapshotBuilder::new(3, field_tree())
        .with_state(serde_json::json!({"count": 1}))
        .with_windows(vec![WindowInfo {
            id: 3,
            active: true,
            rect: RectJson {
                x: 0.0,
                y: 0.0,
                w: 640.0,
                h: 480.0,
            },
        }])
        .with_a11y(Some(A11ySnapshot {
            focused: Some("field".to_owned()),
            announcements: Vec::new(),
            focus_log: Vec::new(),
        }))
        .build();
    let raw = serde_json::to_string(&snap).unwrap();
    let json = snapshot_json_with_metrics(&raw, test_metrics());
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(value["schema_version"], 1);
    assert_eq!(value["windows"][0]["id"], 3);
    assert_eq!(value["windows"][0]["rect"]["h"], 480.0);
    assert_eq!(value["a11y"]["focused"], "field");
    assert!(value["widgets"].is_object());
    assert_eq!(value["metrics"]["fps"], 60.0);
    assert_eq!(value["state"]["count"], 1);
}

/// Метрики read-only: подмешивание метрик не мутирует исходный снимок и
/// `inject_state` его не меняет.
#[test]
fn metrics_are_read_only_for_state_injection() {
    let raw = SNAPSHOT_JSON;
    let before = crate::devtools::metrics::snapshot();
    let _ = snapshot_json_with_metrics(raw, test_metrics());
    let after = crate::devtools::metrics::snapshot();
    assert_eq!(before, after, "snapshot_json_with_metrics не пишет метрики");
    assert_eq!(raw, SNAPSHOT_JSON, "исходный raw не изменён");
}
