//! ТЗ 0.25.0 S2.6a (C4): единая диагностика «что → почему → что делать».
//!
//! [`Diagnostic`] — value object с машиночитаемым `code` (стабильный
//! snake_case, совпадает с [`Error::code`]) и тремя человекочитаемыми полями.
//! `Display` печатает `what`, затем строки `Why:` и `How to fix:`; `what`
//! сохраняет прежний текст ошибки, чтобы существующие проверки подстрок не
//! ломались.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::devtools::DevtoolsError;
use crate::error::Error;

/// Диагностическое сообщение (Value Object).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    /// Стабильный код ошибки (snake_case).
    pub code: String,
    /// Что произошло (первая строка, сохраняет прежний текст ошибки).
    pub what: String,
    /// Почему это произошло.
    pub why: String,
    /// Что сделать пользователю (конкретная команда/действие).
    pub action: String,
}

impl Diagnostic {
    /// Создаёт диагностику из частей.
    pub fn new(
        code: impl Into<String>,
        what: impl Into<String>,
        why: impl Into<String>,
        action: impl Into<String>,
    ) -> Self {
        Self {
            code: code.into(),
            what: what.into(),
            why: why.into(),
            action: action.into(),
        }
    }

    /// Компактная JSON-строка `{"code","what","why","action"}`.
    pub fn to_json(&self) -> String {
        // Сериализация String-полей не может завершиться ошибкой.
        serde_json::to_string(self).unwrap_or_default()
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}\n  Why: {}\n  How to fix: {}",
            self.what, self.why, self.action
        )
    }
}

impl Error {
    /// Машиночитаемая диагностика для ошибки: `what` — прежний текст
    /// (`self.to_string()`), `why`/`action` — пояснение и следующее действие.
    pub fn diagnostic(&self) -> Diagnostic {
        let code = self.code();
        let what = self.to_string();
        let (why, action) = match self {
            Error::Io(e) => (
                format!("ошибка ввода-вывода: {e}"),
                "проверьте права на файлы/каталоги и повторите команду".to_string(),
            ),
            Error::Toml(e) => (
                format!("не удалось разобрать TOML: {e}"),
                "исправьте синтаксис Cargo.toml и повторите команду".to_string(),
            ),
            Error::TomlSer(e) => (
                format!("не удалось сериализовать TOML: {e}"),
                "проверьте структуру Cargo.toml и повторите команду".to_string(),
            ),
            Error::Json(e) => (
                format!("не удалось разобрать JSON: {e}"),
                "проверьте входные/выходные данные JSON и повторите".to_string(),
            ),
            Error::Semver(e) => (
                format!("некорректная semver-версия/диапазон: {e}"),
                "исправьте версию в Cargo.toml или реестре и повторите".to_string(),
            ),
            Error::Walkdir(e) => (
                format!("ошибка обхода каталога: {e}"),
                "проверьте путь и права доступа, затем повторите".to_string(),
            ),
            Error::Ignore(e) => (
                format!("ошибка чтения .gitignore: {e}"),
                "исправьте .gitignore и повторите".to_string(),
            ),
            Error::TemplateParse(e) => (
                format!("ошибка разбора HTML-шаблона: {e}"),
                "проверьте разметку шаблона и запустите `light check`".to_string(),
            ),
            Error::Manifest(_) => (
                "манифест проекта/компонента отсутствует или некорректен".to_string(),
                "проверьте Cargo.toml (нужна секция [package]) и выполните `light check`"
                    .to_string(),
            ),
            Error::CommandFailed { program, code, .. } => (
                format!("команда `{program}` завершилась с кодом {code}"),
                "исправьте ошибки из вывода команды и повторите (например, `light check`)"
                    .to_string(),
            ),
            Error::CommandNotFound(program) => (
                format!("исполняемый файл `{program}` не найден в PATH"),
                format!("установите `{program}` (для Rust: https://rustup.rs) и повторите команду"),
            ),
            Error::ComponentNotFound(name) => (
                format!("компонент `{name}` отсутствует в workspace, vendor и реестре"),
                format!(
                    "проверьте имя: `light search {name}`; для тега шаблона — `light search <tag>`"
                ),
            ),
            Error::NotComponent(name) => (
                format!("`{name}` не является компонентом Light"),
                "укажите крейт `light-fw-*` (или `light-widget-*`) и повторите".to_string(),
            ),
            Error::NoCompatibleComponent(query) => (
                "совместимость определяется по требованию `core` из встроенного реестра \
                 и версии ядра проекта"
                    .to_string(),
                format!(
                    "обновите ядро проекта до совместимой версии или выполните `light search {query}` \
                     без --yes, чтобы выбрать совместимый компонент вручную"
                ),
            ),
            Error::Incompatible { component, reason } => (
                reason.clone(),
                format!(
                    "обновите ядро/проект до совместимой версии или установите совместимый \
                     компонент: `light add {component}@<версия>`; проверьте `light check` и \
                     `light doctor`"
                ),
            ),
            Error::NotInstalled(name) => (
                format!("компонент `{name}` не подключён к проекту"),
                format!("установите его: `light add {name}`"),
            ),
            Error::Conflict { .. } => (
                "компонент конфликтует с уже установленным".to_string(),
                "используйте `light add <компонент> --force` или удалите конфликтующий \
                 компонент (`light remove <компонент>`)"
                    .to_string(),
            ),
            Error::InUse(name) => (
                format!("от компонента `{name}` зависят другие компоненты"),
                format!("удалите зависимые компоненты вместе: `light remove {name}`"),
            ),
            Error::Aborted => (
                "операция прервана пользователем".to_string(),
                "повторите команду, когда будете готовы".to_string(),
            ),
            Error::Offline(name) => (
                format!("компонент `{name}` недоступен без сети/отсутствует в vendor/"),
                "повторите без `--offline` на машине с сетью или скопируйте компонент в vendor/"
                    .to_string(),
            ),
            Error::FlagConflict(_) => (
                "флаги взаимоисключающие".to_string(),
                "укажите только один из взаимоисключающих флагов".to_string(),
            ),
            Error::NonInteractive(_) => (
                "неинтерактивный режим: подтверждение невозможно без промпта".to_string(),
                "добавьте --yes (или --force); для --offline компонент должен быть \
                 доступен локально (workspace/vendor/) или используйте --online"
                    .to_string(),
            ),
            Error::Lockfile(_) => (
                "light.lock отсутствует или повреждён".to_string(),
                "пересоздайте его командой `light lock`".to_string(),
            ),
            Error::Backup(_) => (
                "не удалось сохранить/восстановить резервную копию".to_string(),
                "проверьте права на каталог проекта и повторите команду".to_string(),
            ),
            Error::Publish(_) => (
                "ошибка публикации крейтов".to_string(),
                "исправьте замечания pre-flight и повторите `light publish`".to_string(),
            ),
            Error::Init(_) => (
                "не удалось создать проект".to_string(),
                "исправьте параметры `light init` (имя/путь) и повторите".to_string(),
            ),
            Error::AlreadyPublished { name, version } => (
                format!("crate {name} v{version} уже опубликован"),
                "поднимите версию в Cargo.toml перед публикацией".to_string(),
            ),
            Error::Pack(_) => (
                "ошибка pack".to_string(),
                "проверьте параметры `light pack` и повторите".to_string(),
            ),
            Error::PackSignatureInvalid(_) => (
                "подпись pack недействительна".to_string(),
                "пересоберите pack или проверьте ключ/подпись".to_string(),
            ),
            Error::PackChecksumMismatch(_) => (
                "контрольная сумма pack не совпадает".to_string(),
                "пересоберите pack из исходников".to_string(),
            ),
            Error::PackIncompatible(_) => (
                "pack несовместим с текущим ядром".to_string(),
                "используйте pack с совместимым `light_compat`".to_string(),
            ),
            Error::PackUnsupportedFormat(_) => (
                "неподдерживаемая версия формата pack".to_string(),
                "используйте pack формата 1".to_string(),
            ),
            Error::PackCorrupt(_) => (
                "архив pack повреждён".to_string(),
                "пересоберите pack из исходников".to_string(),
            ),
            Error::PackKeyInvalid(_) => (
                "некорректный ключ pack".to_string(),
                "укажите hex-ключ длиной 32 байта".to_string(),
            ),
            Error::StoreCorrupt(_) => (
                "локальный store повреждён".to_string(),
                "проверьте `light store verify` и пересоберите/переустановите pack".to_string(),
            ),
            Error::StoreChecksumMismatch(_) => (
                "контрольная сумма store не совпадает".to_string(),
                "переустановите pack в store".to_string(),
            ),
            Error::StoreMissing(_) => (
                "объект store отсутствует".to_string(),
                "переустановите pack в store".to_string(),
            ),
            Error::StoreConflict(_) => (
                "конфликт в store".to_string(),
                "удалите конфликтующую запись store или используйте другой pack".to_string(),
            ),
            Error::StoreInvalidName(_) => (
                "некорректное имя в store".to_string(),
                "используйте безопасное имя без `/`, `\\` и `..`".to_string(),
            ),
            Error::StoreRootUnavailable(_) => (
                "корень store недоступен".to_string(),
                "задайте LIGHT_STORE или HOME/XDG_DATA_HOME/LOCALAPPDATA".to_string(),
            ),
            Error::StoreSignatureInvalid(_) => (
                "подпись store недействительна".to_string(),
                "проверьте ключ/подпись pack".to_string(),
            ),
            #[cfg(feature = "network")]
            Error::Http(e) => (
                format!("сетевой запрос не удался: {e}"),
                "проверьте сеть и `registry` в light.config.json (`light doctor`) и повторите"
                    .to_string(),
            ),
        };
        Diagnostic::new(code, what, why, action)
    }
}

impl DevtoolsError {
    /// Диагностика для ошибок DevTools (what сохраняет прежний текст).
    pub fn diagnostic(&self) -> Diagnostic {
        let code = self.code();
        let what = self.to_string();
        let (why, action) = match self {
            DevtoolsError::NotRunning => (
                "порт DevTools не отвечает: приложение не запущено или ещё не готово".to_string(),
                "запустите `light dev` (или `light dev --detach --agent`) и повторите команду"
                    .to_string(),
            ),
            DevtoolsError::Io(e) => (
                format!("ошибка ввода-вывода DevTools: {e}"),
                "проверьте, что приложение запущено, и повторите команду".to_string(),
            ),
            DevtoolsError::BadArgs(_) => (
                "неверные аргументы команды DevTools".to_string(),
                "проверьте синтаксис: `light devtools help`".to_string(),
            ),
            DevtoolsError::ForeignPeer { port } => (
                format!("порт {port} занят процессом, не прошедшим handshake Light"),
                format!("освободите порт {port} или остановите чужой процесс, затем повторите"),
            ),
            DevtoolsError::UnsupportedProtocol {
                peer, supported, ..
            } => (
                format!("протокол приложения v{peer} несовместим с CLI v{supported}"),
                "обновите приложение и CLI до одной версии Light и повторите".to_string(),
            ),
            DevtoolsError::WaitTimeout { timeout_ms } => (
                format!("условие не выполнено за {timeout_ms} мс"),
                "увеличьте `--timeout-ms` или проверьте состояние приложения (`light dev --status`)"
                    .to_string(),
            ),
            DevtoolsError::UnknownWindow { .. } => (
                "указанное окно не найдено в приложении".to_string(),
                "получите список окон: `light devtools windows`".to_string(),
            ),
            DevtoolsError::BadResponse(_) => (
                "приложение вернуло неожиданный ответ".to_string(),
                "проверьте версию приложения/CLI и повторите команду".to_string(),
            ),
        };
        Diagnostic::new(code, what, why, action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostic_display_and_json() {
        let d = Diagnostic::new(
            "incompatible",
            "компонент `light-fw-x` несовместим",
            "требуется ядро ^0.24",
            "обновите проект",
        );
        let text = d.to_string();
        assert!(text.starts_with("компонент `light-fw-x` несовместим"));
        assert!(text.contains("Why: требуется ядро ^0.24"));
        assert!(text.contains("How to fix: обновите проект"));
        let v: serde_json::Value = serde_json::from_str(&d.to_json()).expect("json");
        assert_eq!(v["code"], "incompatible");
        assert_eq!(v["what"], "компонент `light-fw-x` несовместим");
        assert_eq!(v["why"], "требуется ядро ^0.24");
        assert_eq!(v["action"], "обновите проект");
    }

    #[test]
    fn error_diagnostic_preserves_existing_substrings() {
        let manifest = Error::Manifest("Cargo.toml не найден в /tmp/x".to_string());
        let d = manifest.diagnostic();
        assert_eq!(d.code, "manifest");
        assert!(d.what.contains("Cargo.toml не найден"));
        assert!(!d.why.is_empty());
        assert!(d.action.contains("light check"));

        let dt = DevtoolsError::NotRunning;
        let d = dt.diagnostic();
        assert_eq!(d.code, "devtools_not_running");
        assert!(d.what.contains("Приложение не запущено"));
        assert!(d.action.contains("light dev"));
    }
}
