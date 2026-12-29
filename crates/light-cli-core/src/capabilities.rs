//! ТЗ 0.25.0 S2.1 (D4): `light capabilities` — машиночитаемый и
//! человекочитаемый отчёт о возможностях сборки CLI.
//!
//! [`Capabilities`] — Value Object: неизменяемая структура, сериализуемая в
//! JSON; текст и JSON — два представления одних и тех же данных. Собирается
//! один раз [`Capabilities::collect`] из констант, `cfg!` и списка подкоманд,
//! переданного из бинарного кreira (`clap`).

use serde::Serialize;

/// Платформа, на которой собран бинарник `light` (`std::env::consts`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Platform {
    /// ОС: `windows`, `linux`, `macos` и т.д. (`std::env::consts::OS`).
    pub os: String,
    /// Архитектура: `x86_64`, `aarch64` и т.д. (`std::env::consts::ARCH`).
    pub arch: String,
    /// Семейство ОС: `unix`, `windows` (`std::env::consts::FAMILY`).
    pub family: String,
}

/// Возможности DevTools-клиента: версия протокола, handshake и команды.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DevtoolsCapabilities {
    /// Версия протокола DevTools (совпадает с сервером, см. `devtools::PROTOCOL_VERSION`).
    pub protocol_version: u32,
    /// Команда handshake, которую клиент шлёт первым (`HELLO`).
    pub handshake: String,
    /// Команды протокола DevTools (отсортированы, уникальны).
    pub commands: Vec<String>,
}

/// Возможности session recorder (`.light/agent-sessions`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SessionCapabilities {
    /// Поддерживается ли session recorder в этой сборке.
    pub supported: bool,
    /// Каталог сессий относительно корня проекта.
    pub dir: String,
}

/// Полная картина возможностей CLI (D4): версия, платформа, фичи,
/// DevTools-протокол, подкоманды, session recorder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Capabilities {
    /// Флаг успешной сборки отчёта (всегда `true`).
    pub ok: bool,
    /// Версия `light` (`env!("CARGO_PKG_VERSION")`).
    pub version: String,
    /// Платформа сборки.
    pub platform: Platform,
    /// Компиляционные фичи CLI (отсортированы; пусто при отсутствии `network`).
    pub features: Vec<String>,
    /// Сетевой бэкенд: `rustls` при `feature = "network"`, иначе `none`.
    pub backend: String,
    /// Возможности DevTools.
    pub devtools: DevtoolsCapabilities,
    /// Подкоманды CLI (отсортированы, уникальны; передаются из бинарного кreira).
    pub commands: Vec<String>,
    /// Возможности session recorder.
    pub session: SessionCapabilities,
}

impl Capabilities {
    /// Собирает возможности CLI: сортирует/дедуплицирует `cli_commands`,
    /// остальные поля — константы и `cfg!`-флаги сборки.
    pub fn collect(cli_commands: Vec<String>) -> Self {
        let mut commands = cli_commands;
        commands.sort();
        commands.dedup();

        let mut features = Vec::new();
        if cfg!(feature = "network") {
            features.push("network".to_owned());
        }
        if cfg!(feature = "dev") {
            features.push("dev".to_owned());
        }
        if cfg!(feature = "archive") {
            features.push("archive".to_owned());
        }
        let backend = if cfg!(feature = "network") {
            "rustls".to_owned()
        } else {
            "none".to_owned()
        };

        let protocol_commands: Vec<String> = crate::devtools::PROTOCOL_COMMANDS
            .iter()
            .map(|c| c.to_string())
            .collect();

        Self {
            ok: true,
            version: env!("CARGO_PKG_VERSION").to_owned(),
            platform: Platform {
                os: std::env::consts::OS.to_owned(),
                arch: std::env::consts::ARCH.to_owned(),
                family: std::env::consts::FAMILY.to_owned(),
            },
            features,
            backend,
            devtools: DevtoolsCapabilities {
                protocol_version: crate::devtools::PROTOCOL_VERSION,
                handshake: "HELLO".to_owned(),
                commands: protocol_commands,
            },
            commands,
            session: SessionCapabilities {
                supported: true,
                dir: ".light/agent-sessions".to_owned(),
            },
        }
    }

    /// Человекочитаемый вывод (стабильный порядок строк).
    pub fn render_text(&self) -> String {
        let features = if self.features.is_empty() {
            "none".to_owned()
        } else {
            self.features.join(", ")
        };
        let mut out = String::new();
        out.push_str(&format!(
            "light {} ({}/{})\n",
            self.version, self.platform.os, self.platform.arch
        ));
        out.push_str(&format!("features: {}\n", features));
        out.push_str(&format!("backend: {}\n", self.backend));
        out.push_str(&format!(
            "devtools protocol: {} (handshake {})\n",
            self.devtools.protocol_version, self.devtools.handshake
        ));
        out.push_str(&format!(
            "devtools commands: {}\n",
            self.devtools.commands.join(", ")
        ));
        out.push_str(&format!("commands: {}\n", self.commands.join(", ")));
        out.push_str(&format!("session: supported ({})\n", self.session.dir));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ТЗ 0.25.0 S2.1: `collect` заполняет все обязательные поля.
    #[test]
    fn capabilities_collect_required_fields() {
        let caps = Capabilities::collect(vec!["b".into(), "a".into(), "a".into()]);
        assert!(caps.ok);
        assert_eq!(caps.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(caps.platform.os, std::env::consts::OS);
        assert_eq!(caps.platform.arch, std::env::consts::ARCH);
        assert_eq!(caps.platform.family, std::env::consts::FAMILY);
        assert_eq!(
            caps.devtools.protocol_version,
            crate::devtools::PROTOCOL_VERSION
        );
        assert_eq!(caps.devtools.handshake, "HELLO");
        assert_eq!(
            caps.devtools.commands,
            crate::devtools::PROTOCOL_COMMANDS
                .iter()
                .map(|c| c.to_string())
                .collect::<Vec<_>>()
        );
        assert!(caps.devtools.commands.contains(&"HELLO".into()));
        assert!(caps.devtools.commands.contains(&"SNAPSHOT".into()));
        assert!(caps.devtools.commands.contains(&"TREE".into()));
        assert!(caps.devtools.commands.contains(&"PING".into()));
        assert!(caps.devtools.commands.contains(&"QUIT".into()));
        // ТЗ 0.25.0 S2.1 (fix): команды отсортированы и уникальны
        // (строгий `<` покрывает и уникальность).
        assert!(
            caps.devtools.commands.windows(2).all(|w| w[0] < w[1]),
            "caps.devtools.commands должен быть отсортирован и уникален: {:?}",
            caps.devtools.commands
        );
        assert_eq!(caps.commands, vec!["a".to_owned(), "b".to_owned()]);
        assert!(caps.session.supported);
        assert_eq!(caps.session.dir, ".light/agent-sessions");
    }

    /// ТЗ 0.25.0 S2.1: `features`/`backend` соответствуют `cfg!` фич сборки.
    #[test]
    fn capabilities_features_backend_match_cfg() {
        let caps = Capabilities::collect(Vec::new());
        assert_eq!(
            caps.features.contains(&"network".to_owned()),
            cfg!(feature = "network")
        );
        assert_eq!(
            caps.features.contains(&"dev".to_owned()),
            cfg!(feature = "dev")
        );
        assert_eq!(
            caps.features.contains(&"archive".to_owned()),
            cfg!(feature = "archive")
        );
        if cfg!(feature = "network") {
            assert_eq!(caps.backend, "rustls");
        } else {
            assert_eq!(caps.backend, "none");
        }
    }

    /// ТЗ 0.25.0 S2.1: JSON-схема содержит все ожидаемые ключи.
    #[test]
    fn capabilities_json_schema() {
        let caps = Capabilities::collect(vec!["a".into()]);
        let value = serde_json::to_value(&caps).expect("serialize");
        assert_eq!(value["ok"], true);
        assert_eq!(value["version"], env!("CARGO_PKG_VERSION"));
        assert!(value["platform"]["os"].is_string());
        assert!(value["platform"]["arch"].is_string());
        assert!(value["platform"]["family"].is_string());
        assert!(value["features"].is_array());
        assert!(value["backend"].is_string());
        assert_eq!(value["devtools"]["protocol_version"], 1);
        assert_eq!(value["devtools"]["handshake"], "HELLO");
        assert!(value["devtools"]["commands"].is_array());
        assert!(value["commands"].is_array());
        assert_eq!(value["session"]["supported"], true);
        assert_eq!(value["session"]["dir"], ".light/agent-sessions");
    }

    /// ТЗ 0.25.0 S2.1: `render_text` содержит ключевые поля.
    #[test]
    fn render_text_contains_key_fields() {
        let caps = Capabilities::collect(vec!["dev".into()]);
        let text = caps.render_text();
        assert!(
            text.starts_with(&format!(
                "light {} ({}/{})\n",
                caps.version,
                std::env::consts::OS,
                std::env::consts::ARCH
            )),
            "первая строка должна быть 'light <version> (<os>/<arch>)': {text}"
        );
        assert!(text.contains("backend:"), "{text}");
        assert!(
            text.contains(&format!(
                "devtools protocol: {} (handshake {})\n",
                caps.devtools.protocol_version, caps.devtools.handshake
            )),
            "{text}"
        );
        assert!(text.contains("session: supported"), "{text}");
    }
}
