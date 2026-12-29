use std::time::Duration;

/// Интервал опроса файловой системы [`PollWatcher`]. На UNC- и сетевых дисках
/// нативный watcher события не ловит, поэтому используем периодическое
/// опросование (500 мс — разумный баланс между задержкой реакции и нагрузкой).
/// Порт TCP-сервера DevTools. **Фиксирован**: с PHASE3-04 порты не гадается —
/// при конфликте `light dev` останавливает предыдущий экземпляр или выходит
/// с ошибкой (см. [`crate::dev::instance`]).
pub const DEVTOOLS_PORT: u16 = 9229;
#[cfg(feature = "dev")]
pub(super) const POLL_INTERVAL: Duration = Duration::from_millis(500);
/// Максимум времени, которое наблюдатель игнорирует события, пока приложение
/// собирается/стартует. Защита от вечной блокировки: если порт 9229 так и не
/// открылся (например, сборка зависла), по истечении этого дедлайна наблюдение
/// всё равно возобновляется.
#[cfg(feature = "dev")]
pub(super) const STARTUP_IGNORE: Duration = Duration::from_secs(30);
/// Максимум времени ожидания восстановления TCP-доступа к порту 9229 после
/// неудачной отправки `RELOAD_TEMPLATE` (приложение могло умереть или
/// пересобраться). Каждые 200 мс пробуем TCP-подключение; если порт снова
/// принимает соединения — повторяем `RELOAD_TEMPLATE` (без полной пересборки).
pub(super) const RELOAD_WAIT_MAX: Duration = Duration::from_secs(3);
/// Период опроса TCP при ожидании восстановления после неудачного reload.
pub(super) const RELOAD_POLL_INTERVAL: Duration = Duration::from_millis(200);
/// Дебаунс для изменений `.rs`/`Cargo.toml` (полная пересборка + рестарт).
#[cfg(feature = "dev")]
pub(super) const RS_DEBOUNCE: Duration = Duration::from_millis(500);
/// Дебаунс для изменений `.html` (runtime-перезагрузка шаблона без пересборки).
#[cfg(feature = "dev")]
pub(super) const HTML_DEBOUNCE: Duration = Duration::from_millis(100);
/// ТЗ 0.25.0 S1.6: дефолтный тайм-аут ожидания готовности приложения/сборки
/// (`--timeout` не задан). 120 с — достаточно для холодной `cargo build`.
pub const DEFAULT_READY_TIMEOUT: Duration = Duration::from_secs(120);

/// Разобранные параметры команды `light dev`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DevArgs {
    /// Пакет воркспейса, который запускается (копия из `target/hot-run/`).
    pub package: Option<String>,
    /// Дополнительные флаги cargo, передаваемые после имени пакета
    /// (например, `--release`).
    pub extra_cargo_args: Vec<String>,
    /// Включить подробные логи (debounce, hash-dedup, notify events).
    pub verbose: bool,
    /// Полный сброс кэша dev-сборки перед стартом (hot-build, hot-run, state,
    /// deps текущего пакета). Смысл — при смене версии фреймворка, когда
    /// auto-invalidation уже не помогает.
    pub clean: bool,
    /// Сохранять state.json между ВСЕМИ запусками (в т.ч. cold start).
    /// Эквивалент LIGHT_PRESERVE_STATE=1. По умолчанию false.
    pub preserve_state: bool,
    /// ТЗ 0.16.0: запустить в режиме агента — автоматически создавать
    /// session recorder, логировать все DevTools-команды и генерировать
    /// summary.md при завершении процесса.
    pub agent: bool,
    /// ТЗ 0.18.0: не запускать web UI DevTools (по умолчанию включён).
    pub no_web: bool,
    /// ТЗ 0.18.0: порт web UI DevTools (по умолчанию 9228; при указании
    /// web-сервер включается даже если в конфиге `enabled: false`).
    pub web_port: Option<u16>,
    /// ТЗ 0.25.0 S1.6: тайм-аут ожидания готовности приложения/сборки.
    /// `None` → [`DEFAULT_READY_TIMEOUT`]. Не передётся в cargo.
    pub timeout: Option<Duration>,
    /// ТЗ 0.25.0 S2.4: не создавать/не финализировать agent-сессию даже при
    /// `--agent` (машинный запуск без recorder). Без `--agent` — no-op.
    pub no_session: bool,
    /// ТЗ 0.25.0 S2.6a: подавить прогресс/человекочитаемые статусные строки
    /// (`--quiet`); ошибки остаются в stderr.
    pub quiet: bool,
    /// ТЗ 0.25.0 S2.6a: NDJSON-события в stdout (`--json` в foreground).
    pub json: bool,
}

/// Чистый разбор сырых аргументов командной строки в [`DevArgs`].
///
/// Правила: первый аргумент (если он существует и не начинается с `-`)
/// считается именем пакета; `--verbose` включает подробные логи; всё
/// остальное попадает в `extra_cargo_args`. Это изолировано от `clap`,
/// чтобы тестировать парсинг без запуска бинарника.
///
/// # Примеры
///
/// ```
/// use light_fw_cli_core::dev::parse_dev_command;
///
/// // `light dev example-devtools-demo --release`
/// let args = parse_dev_command(&["example-devtools-demo".into(), "--release".into()]);
/// assert_eq!(args.package.as_deref(), Some("example-devtools-demo"));
/// assert_eq!(args.extra_cargo_args, vec!["--release"]);
/// assert!(!args.verbose);
///
/// // `light dev --verbose`
/// let args = parse_dev_command(&["--verbose".into()]);
/// assert!(args.verbose);
/// assert_eq!(args.package, None);
/// assert!(args.extra_cargo_args.is_empty());
///
/// // `light dev` (без имени пакета)
/// let empty: &[String] = &[];
/// let args = parse_dev_command(empty);
/// assert_eq!(args.package, None);
/// assert!(args.extra_cargo_args.is_empty());
/// ```
pub fn parse_dev_command(raw: &[String]) -> DevArgs {
    let mut out = DevArgs::default();
    let mut i = 0;
    while i < raw.len() {
        let arg = &raw[i];
        if arg == "--verbose" {
            out.verbose = true;
        } else if arg == "--clean" {
            // Полный сброс кэша (TZ 0.14.4): не передаём в cargo, а обрабатываем
            // до warm-up build.
            out.clean = true;
        } else if arg == "--preserve-state" {
            // ТЗ 0.14.3-fix4: сохранять state между всеми запусками.
            out.preserve_state = true;
        } else if arg == "--agent" {
            // ТЗ 0.16.0: режим агента (session recorder + summary.md).
            out.agent = true;
        } else if arg == "--no-web" {
            // ТЗ 0.18.0: не запускать web UI DevTools.
            out.no_web = true;
        } else if arg == "--no-session" {
            // ТЗ 0.25.0 S2.4: без agent-сессии (не передаётся в cargo).
            out.no_session = true;
        } else if let Some(port_str) = arg.strip_prefix("--web-port=") {
            // ТЗ 0.18.0: порт web UI DevTools.
            if let Ok(p) = port_str.parse::<u16>() {
                out.web_port = Some(p);
            }
        } else if arg == "--timeout" {
            // ТЗ 0.25.0 S1.6: тайм-аут готовности, значение — следующий токен.
            // Нечисловое/нулевое значение игнорируется (дефолт), без паники.
            if let Some(next) = raw.get(i + 1) {
                if let Ok(secs) = next.parse::<u64>()
                    && secs >= 1
                {
                    out.timeout = Some(Duration::from_secs(secs));
                }
                i += 1; // пропускаем значение
            }
        } else if let Some(secs_str) = arg.strip_prefix("--timeout=") {
            // ТЗ 0.25.0 S1.6: тайм-аут готовности (`--timeout=<secs>`).
            if let Ok(secs) = secs_str.parse::<u64>()
                && secs >= 1
            {
                out.timeout = Some(Duration::from_secs(secs));
            }
        } else if i == 0 && !arg.starts_with('-') {
            out.package = Some(arg.clone());
        } else {
            out.extra_cargo_args.push(arg.clone());
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ТЗ 0.25.0 S2.4: `--no-session` разбирается и не попадает в cargo.
    #[test]
    fn parse_no_session() {
        let args = parse_dev_command(&["--agent".into(), "--no-session".into(), "--no-web".into()]);
        assert!(args.agent);
        assert!(args.no_session);
        assert!(args.no_web);
        assert!(args.extra_cargo_args.is_empty());
        let plain = parse_dev_command(&[]);
        assert!(!plain.no_session);
    }
}
