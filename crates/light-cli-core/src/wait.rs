//! ТЗ 0.25.0 S2.3: чистые условия ожидания `light devtools wait`.
//!
//! Условие — закрытый [`WaitCondition`] (Strategy/чистый предикат): проверка
//! по ответу протокола тестируется без сети; цикл опроса живёт в CLI.
//! `--node` опрашивает `FIND {"key":"<key>"}`, `--state` — `SNAPSHOT`
//! (`state` верхнего уровня, вложенность `a.b` не поддерживается).

use serde_json::Value;

use crate::devtools::{DevtoolsError, DevtoolsRequest, WindowTarget};

/// Условие ожидания DevTools (`wait --node` / `wait --state`).
#[derive(Debug, Clone, PartialEq)]
pub enum WaitCondition {
    /// Узел с ключом `key` присутствует в дереве (`--node <key>`).
    NodePresent(String),
    /// Узел с ключом `key` отсутствует в дереве (`--node <key> --absent`).
    NodeAbsent(String),
    /// Поле `field` верхнего уровня в `SNAPSHOT.state` равно `value`
    /// (`--state <field>=<json>`).
    StateEquals {
        /// Имя поля состояния (верхний уровень).
        field: String,
        /// Ожидаемое JSON-значение.
        value: Value,
    },
}

impl WaitCondition {
    /// Строит условие для `--node <key> [--absent]`.
    pub fn node(key: impl Into<String>, absent: bool) -> Self {
        let key = key.into();
        if absent {
            Self::NodeAbsent(key)
        } else {
            Self::NodePresent(key)
        }
    }

    /// Разбирает `--state <field>=<json>`; невалидный JSON или отсутствие `=`
    /// — [`DevtoolsError::BadArgs`].
    pub fn parse_state(spec: &str) -> Result<Self, DevtoolsError> {
        let (field, raw) = spec.split_once('=').ok_or_else(|| {
            DevtoolsError::BadArgs(format!("--state expects <field>=<json>, got `{spec}`"))
        })?;
        let field = field.trim();
        if field.is_empty() {
            return Err(DevtoolsError::BadArgs(format!(
                "--state expects non-empty field, got `{spec}`"
            )));
        }
        let value: Value = serde_json::from_str(raw.trim()).map_err(|e| {
            DevtoolsError::BadArgs(format!("invalid json in --state `{spec}`: {e}"))
        })?;
        Ok(Self::StateEquals {
            field: field.to_owned(),
            value,
        })
    }

    /// Имя вида условия для `--json`-ответа: `node` или `state`.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::NodePresent(_) | Self::NodeAbsent(_) => "node",
            Self::StateEquals { .. } => "state",
        }
    }

    /// Ключ узла (для `--node`-условий).
    pub fn node_key(&self) -> Option<&str> {
        match self {
            Self::NodePresent(key) | Self::NodeAbsent(key) => Some(key.as_str()),
            Self::StateEquals { .. } => None,
        }
    }

    /// Ожидается ли отсутствие узла (`--absent`).
    pub fn is_absent(&self) -> bool {
        matches!(self, Self::NodeAbsent(_))
    }

    /// Поле и значение состояния (для `--state`-условий).
    pub fn state_field(&self) -> Option<(&str, &Value)> {
        match self {
            Self::StateEquals { field, value } => Some((field.as_str(), value)),
            Self::NodePresent(_) | Self::NodeAbsent(_) => None,
        }
    }

    /// Запрос протокола для одного шага опроса: `FIND` по ключу для `--node`,
    /// `SNAPSHOT` (CLI-команда `state`) для `--state`; цель окна сохраняется.
    pub fn poll_request(&self, window: Option<WindowTarget>) -> DevtoolsRequest {
        let (cmd, body) = match self {
            Self::NodePresent(key) | Self::NodeAbsent(key) => (
                "find".to_owned(),
                Some(serde_json::json!({ "key": key }).to_string()),
            ),
            Self::StateEquals { .. } => ("state".to_owned(), None),
        };
        DevtoolsRequest {
            cmd,
            body,
            save_path: None,
            json: false,
            window,
        }
    }

    /// Чистая проверка ответа протокола на соответствие условию.
    ///
    /// `--node`: `FIND` вернул JSON-объект найденного узла с `key == <key>`
    /// (присутствие) либо `null` (отсутствие). `--state`: `SNAPSHOT` вернул
    /// `{"state":{...}}`, где `state[field] == value` (сравнение JSON-значений).
    pub fn matches(&self, response: &str) -> bool {
        let trimmed = response.trim();
        match self {
            Self::NodePresent(key) => serde_json::from_str::<Value>(trimmed)
                .ok()
                .and_then(|v| v.get("key").and_then(Value::as_str).map(|k| k == key))
                .unwrap_or(false),
            Self::NodeAbsent(_) => {
                matches!(serde_json::from_str::<Value>(trimmed), Ok(Value::Null))
            }
            Self::StateEquals { field, value } => serde_json::from_str::<Value>(trimmed)
                .ok()
                .and_then(|v| v.get("state").and_then(|s| s.get(field)).cloned())
                .is_some_and(|got| got == *value),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `--state <field>=<json>`: числа, строки, массивы, объекты; невалидный
    /// JSON и отсутствие `=` — `BadArgs`.
    #[test]
    fn parse_state_accepts_json_values() {
        assert_eq!(
            WaitCondition::parse_state("count=3").expect("number"),
            WaitCondition::StateEquals {
                field: "count".to_owned(),
                value: serde_json::json!(3),
            }
        );
        assert_eq!(
            WaitCondition::parse_state(r#"name="ok""#).expect("string"),
            WaitCondition::StateEquals {
                field: "name".to_owned(),
                value: serde_json::json!("ok"),
            }
        );
        assert_eq!(
            WaitCondition::parse_state(r#"flags=[1,true]"#).expect("array"),
            WaitCondition::StateEquals {
                field: "flags".to_owned(),
                value: serde_json::json!([1, true]),
            }
        );
        assert_eq!(
            WaitCondition::parse_state(r#"obj={"a":1}"#).expect("object"),
            WaitCondition::StateEquals {
                field: "obj".to_owned(),
                value: serde_json::json!({"a": 1}),
            }
        );
        for bad in ["no-equals", "=3", "count=", "count={bad}"] {
            let err = WaitCondition::parse_state(bad).expect_err(bad);
            assert_eq!(err.code(), "devtools_bad_args", "{bad}: {err}");
        }
    }

    /// Проверка `--node`: присутствие по `FIND` с тем же `key`, отсутствие —
    /// только `null` (ошибка/чужой ответ не считаются отсутствием).
    #[test]
    fn matches_node_present_and_absent() {
        let present = WaitCondition::node("x", false);
        assert!(present.matches(r#"{"key":"x","tag":"div"}"#));
        assert!(!present.matches(r#"{"key":"y","tag":"div"}"#));
        assert!(!present.matches("null"));
        assert!(!present.matches("error: unknown window"));
        assert_eq!(present.kind(), "node");
        assert_eq!(present.node_key(), Some("x"));
        assert!(!present.is_absent());

        let absent = WaitCondition::node("x", true);
        assert!(absent.matches("null"));
        assert!(absent.matches(" null "));
        assert!(!absent.matches(r#"{"key":"x"}"#));
        assert!(!absent.matches("error: unknown window"));
        assert!(!absent.matches("not-json"));
        assert!(absent.is_absent());
    }

    /// Проверка `--state`: сравнение JSON-значений верхнего уровня `state`.
    #[test]
    fn matches_state_top_level() {
        let cond = WaitCondition::parse_state("count=3").expect("parse");
        assert!(cond.matches(r#"{"state":{"count":3,"name":"a"}}"#));
        assert!(!cond.matches(r#"{"state":{"count":4}}"#));
        assert!(!cond.matches(r#"{"state":{"count":"3"}}"#));
        assert!(!cond.matches(r#"{"state":{}}"#));
        assert!(!cond.matches("null"));
        assert!(!cond.matches("error: unknown window"));
        assert_eq!(cond.kind(), "state");
        assert_eq!(
            cond.state_field().map(|(f, v)| (f, v.clone())),
            Some(("count", serde_json::json!(3)))
        );
    }

    /// Запрос опроса: `FIND {"key":"x"}` / `SNAPSHOT` (CLI `state`) с
    /// сохранением `--window`-цели.
    #[test]
    fn poll_request_carries_window_target() {
        let node = WaitCondition::node("x", false).poll_request(Some(WindowTarget::new(2)));
        assert_eq!(node.to_wire(), r#"@2 FIND {"key":"x"}"#);
        let state = WaitCondition::parse_state("count=1")
            .expect("parse")
            .poll_request(Some(WindowTarget::new(5)));
        assert_eq!(state.to_wire(), "@5 SNAPSHOT");
        assert_eq!(
            WaitCondition::node("x", true).poll_request(None).to_wire(),
            r#"FIND {"key":"x"}"#
        );
    }
}
