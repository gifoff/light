//! ТЗ 0.25.0 S2.1 (D4/C7-база): стабильные коды возврата процесса и
//! машиночитаемый JSON-ошибка (одна строка, компактная, UTF-8).

use std::io::IsTerminal;

/// Код возврата при успехе.
pub const EXIT_OK: i32 = 0;

/// Код возврата при ошибке выполнения.
pub const EXIT_ERROR: i32 = 1;

/// Код возврата при ошибке аргументов (clap).
pub const EXIT_USAGE: i32 = 2;

/// Код возврата, когда `--wait-ready` не дождался готовности (ТЗ 0.25.0 S2.4).
pub const EXIT_NOT_READY: i32 = 3;

/// Машиночитаемая JSON-ошибка: ровно одна строка
/// `{"ok":false,"error":{"code":"<code>","message":"<message>"}}`
/// (компактная сериализация, корректное экранирование кавычек/юникода).
pub fn error_json(code: &str, message: &str) -> String {
    // Структура (а не `json!`/`Map`): serde сохраняет порядок полей структуры,
    // а `Map` без `preserve_order` сортирует ключи алфавитом.
    #[derive(serde::Serialize)]
    struct ErrorJson {
        ok: bool,
        error: ErrorJsonInner,
    }
    #[derive(serde::Serialize)]
    struct ErrorJsonInner {
        code: String,
        message: String,
    }
    // Сериализация структуры из String/bool не может завершиться ошибкой
    // (fallback недостижим).
    serde_json::to_string(&ErrorJson {
        ok: false,
        error: ErrorJsonInner {
            code: code.to_owned(),
            message: message.to_owned(),
        },
    })
    .unwrap_or_default()
}

/// Включены ли цвет/ANSI-выводы: только если stderr — терминал и переменная
/// `NO_COLOR` не задана непустым значением.
pub fn color_enabled() -> bool {
    color_enabled_for(
        std::env::var("NO_COLOR").ok().as_deref(),
        std::io::stderr().is_terminal(),
    )
}

/// Тестируемая чистая версия [`color_enabled`]: цвет включён только если
/// `is_tty` и `NO_COLOR` не задан непустым значением (`None` или `Some("")`
/// не отключают; `Some("1")`/`Some("0")`/любое другое значение — выключает).
pub fn color_enabled_for(no_color: Option<&str>, is_tty: bool) -> bool {
    is_tty && no_color.is_none_or(|v| v.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ТЗ 0.25.0 S2.1: формат `error_json` — одна строка, поля `ok`/`error.code`/
    /// `error.message`, экранирование кавычек и юникода.
    #[test]
    fn error_json_shape() {
        let s = error_json(
            "devtools_not_running",
            "Приложение не запущено. Запустите light dev",
        );
        assert!(
            !s.contains('\n'),
            "error_json должен быть одной строкой: {s}"
        );
        let v: serde_json::Value = serde_json::from_str(&s).expect("валидный JSON");
        assert_eq!(v["ok"], false);
        assert_eq!(v["error"]["code"], "devtools_not_running");
        assert_eq!(
            v["error"]["message"],
            "Приложение не запущено. Запустите light dev"
        );
        // Экранирование кавычек.
        let s = error_json("io", "ошибка: \"unexpected\"");
        let v: serde_json::Value = serde_json::from_str(&s).expect("валидный JSON");
        assert_eq!(v["error"]["message"], "ошибка: \"unexpected\"");
        // Экранирование спецсимволов.
        let s = error_json("io", "a\nb\rc");
        let v: serde_json::Value = serde_json::from_str(&s).expect("валидный JSON");
        assert_eq!(v["error"]["message"], "a\nb\rc");
        // UTF-8: кириллица не искажается.
        let s = error_json("io", "Привет, мир");
        let v: serde_json::Value = serde_json::from_str(&s).expect("валидный JSON");
        assert_eq!(v["error"]["message"], "Привет, мир");
        assert_eq!(
            s,
            r#"{"ok":false,"error":{"code":"io","message":"Привет, мир"}}"#
        );
    }

    /// ТЗ 0.25.0 S2.1: матрица `color_enabled_for` (NO_COLOR × TTY).
    #[test]
    fn color_enabled_for_matrix() {
        // Не терминал — цвет всегда выключен.
        assert!(!color_enabled_for(None, false));
        assert!(!color_enabled_for(Some(""), false));
        assert!(!color_enabled_for(Some("1"), false));
        // Терминал, NO_COLOR не задан или пустой — цвет включён.
        assert!(color_enabled_for(None, true));
        assert!(color_enabled_for(Some(""), true));
        // Терминал, NO_COLOR непустой — цвет выключен.
        assert!(!color_enabled_for(Some("1"), true));
        assert!(!color_enabled_for(Some("0"), true));
        assert!(!color_enabled_for(Some("anything"), true));
    }
}
