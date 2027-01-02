use thiserror::Error;

/// Ошибки CLI-операций `light`.
#[derive(Debug, Error)]
pub enum Error {
    /// Ошибка ввода-вывода.
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    /// Ошибка разбора TOML.
    #[error("TOML parse error: {0}")]
    Toml(#[from] toml_edit::TomlError),

    /// Ошибка сериализации TOML.
    #[error("TOML serialize error: {0}")]
    TomlSer(#[from] toml_edit::ser::Error),

    /// Ошибка JSON.
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    /// Ошибка разбора semver-версии или диапазона.
    #[error("Semver error: {0}")]
    Semver(#[from] semver::Error),

    /// Ошибка обхода каталога.
    #[error("Walkdir error: {0}")]
    Walkdir(#[from] walkdir::Error),

    /// Ошибка чтения `.gitignore`/`.ignore`.
    #[error("Ignore error: {0}")]
    Ignore(#[from] ignore::Error),

    /// Ошибка разбора HTML-шаблона.
    #[error("Template parse error: {0}")]
    TemplateParse(String),

    /// Ошибка манифеста компонента.
    #[error("Manifest error: {0}")]
    Manifest(String),

    /// Внешний процесс завершился с ненулевым кодом.
    #[error("команда `{program}` завершилась с кодом {code}: {stderr}")]
    CommandFailed {
        /// Имя запущенной программы.
        program: String,
        /// Код возврата.
        code: i32,
        /// Вывод в stderr.
        stderr: String,
    },

    /// Исполняемый файл не найден в `PATH`.
    #[error("команда `{0}` не найдена (установлен ли инструмент?)")]
    CommandNotFound(String),

    /// Компонент не найден ни в workspace, ни в vendor, ни в реестре.
    #[error("компонент `{0}` не найден")]
    ComponentNotFound(String),

    /// Имя не относится к компонентам Light (не `light-fw-*`).
    #[error("`{0}` не является компонентом Light: имя должно начинаться с `light-fw-`")]
    NotComponent(String),

    /// Для запроса не найдено ни одного совместимого компонента (`search --yes`).
    #[error("для запроса `{0}` не найдено ни одного совместимого компонента")]
    NoCompatibleComponent(String),

    /// Компонент несовместим с текущим ядром проекта или другими компонентами.
    #[error("компонент `{component}` несовместим: {reason}")]
    Incompatible {
        /// Имя компонента.
        component: String,
        /// Причина несовместимости.
        reason: String,
    },

    /// Компонент не подключён к проекту.
    #[error("компонент `{0}` не установлен")]
    NotInstalled(String),

    /// Конфликт при добавлении компонента (этап 2 Plugin API).
    ///
    /// Возникает в двух случаях:
    /// - новый компонент «вытесняет» уже установленный владельца общего
    ///   элемента: `tag` — элемент из `provides.elements`, `new_crate` —
    ///   добавляемый крейт, `existing_crate` — текущий владелец тега;
    /// - новый компонент несовместим с установленным по `conflicts`:
    ///   `tag` — имя конфликтующего крейта, `new_crate` — добавляемый,
    ///   `existing_crate` — установленный конфликтант.
    ///
    /// Структурированное, а не строковое, потому что CLI (`cmd_add`) по нему
    /// строит интерактивный промпт и различает «отмена» и `--force`.
    #[error(
        "конфликт: `{tag}` уже предоставлен компонентом `{existing_crate}`; \
         добавить `{new_crate}`? используйте --force"
    )]
    Conflict {
        /// Элемент/тег, который конфликтует (или имя конфликтанта).
        tag: String,
        /// Уже установленный владелец/конфликтант.
        existing_crate: String,
        /// Добавляемый компонент.
        new_crate: String,
    },

    /// От него зависят другие компоненты.
    #[error("от компонента `{0}` зависят другие компоненты — удалите их вместе")]
    InUse(String),

    /// Операция отменена пользователем.
    #[error("операция отменена")]
    Aborted,

    /// Требуется сеть, но включён `--offline`.
    #[error(
        "компонент `{0}` не найден в vendor/, установите его без `--offline` на машине с сетью"
    )]
    Offline(String),

    /// Взаимно исключающие флаги (например, `--offline` и `--online`).
    #[error("{0}")]
    FlagConflict(String),

    /// Неинтерактивный режим: подтверждение требуется, но промпт невозможен.
    #[error("{0}")]
    NonInteractive(String),

    /// Ошибка работы с `light.lock`.
    #[error("ошибка light.lock: {0}")]
    Lockfile(String),

    /// Ошибка резервного копирования/восстановления.
    #[error("ошибка резервной копии: {0}")]
    Backup(String),

    /// Ошибка публикации: граф зависимостей, версии, pre-flight.
    #[error("ошибка публикации: {0}")]
    Publish(String),

    /// Ошибка создания проекта (`light init`).
    #[error("ошибка init: {0}")]
    Init(String),

    /// Pack error (generic).
    #[error("ошибка pack: {0}")]
    Pack(String),
    /// Invalid pack signature.
    #[error("pack signature invalid: {0}")]
    PackSignatureInvalid(String),
    /// Pack checksum mismatch.
    #[error("pack checksum mismatch: {0}")]
    PackChecksumMismatch(String),
    /// Pack incompatible with current core.
    #[error("pack incompatible: {0}")]
    PackIncompatible(String),
    /// Unsupported pack format.
    #[error("pack unsupported format: {0}")]
    PackUnsupportedFormat(String),
    /// Corrupt pack archive.
    #[error("pack corrupt: {0}")]
    PackCorrupt(String),
    /// Invalid pack key.
    #[error("pack key invalid: {0}")]
    PackKeyInvalid(String),
    /// Corrupt local store.
    #[error("store corrupt: {0}")]
    StoreCorrupt(String),
    /// Store checksum mismatch.
    #[error("store checksum mismatch: {0}")]
    StoreChecksumMismatch(String),
    /// Missing store object/signature/crate.
    #[error("store missing: {0}")]
    StoreMissing(String),
    /// Store conflict.
    #[error("store conflict: {0}")]
    StoreConflict(String),
    /// Invalid store name.
    #[error("store invalid name: {0}")]
    StoreInvalidName(String),
    /// Store root unavailable.
    #[error("store root unavailable: {0}")]
    StoreRootUnavailable(String),
    /// Store signature invalid.
    #[error("store signature invalid: {0}")]
    StoreSignatureInvalid(String),

    /// Версия крейта уже опубликована на crates.io.
    #[error(
        "crate {name} v{version} already published; bump version in Cargo.toml before publishing"
    )]
    AlreadyPublished {
        /// Имя крейта.
        name: String,
        /// Уже опубликованная версия.
        version: String,
    },

    /// Сетевой запрос к crates.io завершился ошибкой.
    #[cfg(feature = "network")]
    #[error("сетевой запрос не удался: {0}")]
    Http(#[from] reqwest::Error),
}

impl Error {
    /// Стабильный машиночитаемый код ошибки (snake_case).
    ///
    /// Коды — контракты: не менять в будущем; новая ошибка = новый код.
    pub fn code(&self) -> &'static str {
        match self {
            Error::Io(_) => "io",
            Error::Toml(_) => "toml_parse",
            Error::TomlSer(_) => "toml_serialize",
            Error::Json(_) => "json",
            Error::Semver(_) => "semver",
            Error::Walkdir(_) => "walkdir",
            Error::Ignore(_) => "ignore",
            Error::TemplateParse(_) => "template_parse",
            Error::Manifest(_) => "manifest",
            Error::CommandFailed { .. } => "command_failed",
            Error::CommandNotFound(_) => "command_not_found",
            Error::ComponentNotFound(_) => "component_not_found",
            Error::NotComponent(_) => "not_component",
            Error::NoCompatibleComponent(_) => "no_compatible_component",
            Error::Incompatible { .. } => "incompatible",
            Error::NotInstalled(_) => "not_installed",
            Error::Conflict { .. } => "conflict",
            Error::InUse(_) => "in_use",
            Error::Aborted => "aborted",
            Error::Offline(_) => "offline",
            Error::FlagConflict(_) => "flag_conflict",
            Error::NonInteractive(_) => "non_interactive",
            Error::Lockfile(_) => "lockfile",
            Error::Backup(_) => "backup",
            Error::Publish(_) => "publish",
            Error::Init(_) => "init",
            Error::Pack(_) => "pack",
            Error::PackSignatureInvalid(_) => "pack_signature_invalid",
            Error::PackChecksumMismatch(_) => "pack_checksum_mismatch",
            Error::PackIncompatible(_) => "pack_incompatible",
            Error::PackUnsupportedFormat(_) => "pack_unsupported_format",
            Error::PackCorrupt(_) => "pack_corrupt",
            Error::PackKeyInvalid(_) => "pack_key_invalid",
            Error::StoreCorrupt(_) => "store_corrupt",
            Error::StoreChecksumMismatch(_) => "store_checksum_mismatch",
            Error::StoreMissing(_) => "store_missing",
            Error::StoreConflict(_) => "store_conflict",
            Error::StoreInvalidName(_) => "store_invalid_name",
            Error::StoreRootUnavailable(_) => "store_root_unavailable",
            Error::StoreSignatureInvalid(_) => "store_signature_invalid",
            Error::AlreadyPublished { .. } => "already_published",
            #[cfg(feature = "network")]
            Error::Http(_) => "http",
        }
    }

    /// Код возврата процесса для этой ошибки (сейчас всегда EXIT_ERROR = 1).
    pub fn exit_code(&self) -> i32 {
        crate::output::EXIT_ERROR
    }
}

/// Результат CLI-операции с [`enum@Error`].
pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;

    /// ТЗ 0.25.0 S2.1: коды ошибок — стабильные snake_case строки, ненулевые,
    /// уникальные; `exit_code()` всегда 1.
    #[test]
    fn error_codes_are_stable_snake_case() {
        // Каждый вариант — «представитель», который мы сами конструируем.
        let cases: Vec<(Error, &str)> = vec![
            (Error::Io(std::io::Error::other("io")), "io"),
            (
                Error::Toml(toml_edit::TomlError::from(
                    toml_edit::ser::Error::UnsupportedNone,
                )),
                "toml_parse",
            ),
            (
                Error::TomlSer(toml_edit::ser::Error::UnsupportedNone),
                "toml_serialize",
            ),
            (
                Error::Json(
                    serde_json::from_str::<serde_json::Value>("not a json value").unwrap_err(),
                ),
                "json",
            ),
            (
                Error::Semver(semver::Version::parse("not-a-version").unwrap_err()),
                "semver",
            ),
            (
                Error::Walkdir(
                    walkdir::WalkDir::new("target/nonexistent_wxdir_dir_12345")
                        .into_iter()
                        .next()
                        .expect("walkdir: первый элемент итератора")
                        .expect_err("ожидалась ошибка walkdir"),
                ),
                "walkdir",
            ),
            (
                Error::Ignore(ignore::Error::Io(std::io::Error::other("ignore"))),
                "ignore",
            ),
            (Error::TemplateParse("tpl".to_owned()), "template_parse"),
            (Error::Manifest("manifest".to_owned()), "manifest"),
            (
                Error::CommandFailed {
                    program: "prog".to_owned(),
                    code: 1,
                    stderr: "stderr".to_owned(),
                },
                "command_failed",
            ),
            (
                Error::CommandNotFound("cmd".to_owned()),
                "command_not_found",
            ),
            (
                Error::ComponentNotFound("light-fw-x".to_owned()),
                "component_not_found",
            ),
            (
                Error::NotComponent("not-light-fw".to_owned()),
                "not_component",
            ),
            (
                Error::Incompatible {
                    component: "light-fw-x".to_owned(),
                    reason: "reason".to_owned(),
                },
                "incompatible",
            ),
            (
                Error::NotInstalled("light-fw-x".to_owned()),
                "not_installed",
            ),
            (
                Error::Conflict {
                    tag: "tag".to_owned(),
                    existing_crate: "existing".to_owned(),
                    new_crate: "new".to_owned(),
                },
                "conflict",
            ),
            (Error::InUse("light-fw-x".to_owned()), "in_use"),
            (Error::Aborted, "aborted"),
            (Error::Offline("light-fw-x".to_owned()), "offline"),
            (
                Error::NonInteractive("неинтерактивный режим".to_owned()),
                "non_interactive",
            ),
            (Error::Lockfile("lock".to_owned()), "lockfile"),
            (Error::Backup("backup".to_owned()), "backup"),
            (Error::Publish("publish".to_owned()), "publish"),
            (Error::Init("init".to_owned()), "init"),
            (
                Error::AlreadyPublished {
                    name: "crate".to_owned(),
                    version: "0.1.0".to_owned(),
                },
                "already_published",
            ),
        ];

        let mut codes = Vec::new();
        for (err, expected) in &cases {
            let code = err.code();
            assert_eq!(code, *expected, "неверный код для ошибки: {err:?}");
            // snake_case: только [a-z0-9_], непустой.
            assert!(!code.is_empty(), "код не может быть пустым");
            assert!(
                code.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
                "код не в snake_case: {code}"
            );
            assert_eq!(err.exit_code(), 1, "exit_code() должен быть 1: {err:?}");
            codes.push(code);
        }

        // Уникальность кодов.
        let mut unique = codes.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(
            codes.len(),
            unique.len(),
            "коды должны быть уникальными: {codes:?}"
        );
    }
}
