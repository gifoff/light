//! ТЗ 0.16.0: клиент DevTools по TCP для `light devtools <cmd>`.
//!
//! Подключается к `127.0.0.1:<port>` (по умолчанию 9229), выполняет handshake
//! DevTools v1 (`HELLO\n` → `LIGHT-DEVTOOLS <version>\n`), отправляет одну
//! команду в текстовом виде (line-delimited, `\n`) и читает ответ до
//! следующего `\n`. Если порт не принимает соединения — ошибка «Приложение не
//! запущено»; если порт отвечает не как Light (чужой листенер) —
//! [`DevtoolsError::ForeignPeer`] (BUG-12, ТЗ 0.25.0 S2.1).

use std::io::Write;
use std::net::TcpStream;
use std::time::Duration;

/// Порт DevTools по умолчанию (совпадает с `DEVTOOLS_PORT` в [`crate::dev`]).
pub const DEFAULT_PORT: u16 = 9229;

/// Версия протокола DevTools, поддерживаемая CLI (совпадает с сервером).
///
/// Дублирует `light-gui::devtools::server::PROTOCOL_VERSION` — крейты не могут
/// импортировать друг друга; расхождение ловит drift-guard-тест
/// (`protocol_commands_drift_guard`).
pub const PROTOCOL_VERSION: u32 = 1;

/// Префикс ответа сервера на `HELLO`: `LIGHT-DEVTOOLS <версия>`.
pub const HELLO_PREFIX: &str = "LIGHT-DEVTOOLS";

/// Код ошибки для ответа `shot`, который не является скриншотом (пир прошёл
/// handshake, т.е. это ответ Light, но не base64-PNG).
pub const BAD_RESPONSE_CODE: &str = "devtools_bad_response";

/// Error code when `devtools find` matches no element (`null`/`not found`).
pub const NOT_FOUND_CODE: &str = "devtools_not_found";

/// Список команд протокола DevTools (отсортирован, уникален) — для
/// `capabilities`. Все команды провода, реально обрабатываемые сервером.
pub const PROTOCOL_COMMANDS: &[&str] = &[
    "CLICK",
    "DBLCLICK",
    "FIND",
    "FOCUS",
    "HELLO",
    "KEY",
    "LAYOUT",
    "MOUSEDOWN",
    "MOUSEMOVE",
    "MOUSEUP",
    "MOVE",
    "MOVE_LEAVE",
    "PING",
    "QUIT",
    "RELOAD_TEMPLATE",
    "SAVE_ALL",
    "SAVE_STATE",
    "SELECT",
    "SET_STATE",
    "SHOT",
    "SHUTDOWN",
    "SNAPSHOT",
    "TREE",
    "TYPE",
    "WHEEL",
    "WINDOWS",
];

/// Идентификатор окна-цели DevTools (Value Object, ТЗ 0.25.0 S2.3).
///
/// Сериализуется в протокол префиксом `@<id> ` перед оконными командами
/// (`@2 TREE`, `@2 SELECT city msk`, …). В CLI задаётся флагом `--window`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowTarget(u32);

impl WindowTarget {
    /// Создаёт цель по идентификатору окна (токену из `WINDOWS`).
    pub fn new(id: u32) -> Self {
        Self(id)
    }

    /// Идентификатор окна (число).
    pub fn id(self) -> u32 {
        self.0
    }

    /// Разбирает строку с числовым id окна.
    pub fn parse(raw: &str) -> std::result::Result<Self, DevtoolsError> {
        raw.trim()
            .parse::<u32>()
            .map(Self)
            .map_err(|_| DevtoolsError::BadArgs(format!("invalid window id: {raw}")))
    }
}

impl std::fmt::Display for WindowTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::str::FromStr for WindowTarget {
    type Err = std::num::ParseIntError;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        s.trim().parse::<u32>().map(Self)
    }
}

/// Ошибка клиента DevTools.
#[derive(Debug, thiserror::Error)]
pub enum DevtoolsError {
    /// Приложение не запущено (порт не отвечает).
    #[error("Приложение не запущено. Запустите light dev")]
    NotRunning,
    /// IO-ошибка (таймаут, разрыв соединения, …).
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    /// Неверные аргументы команды (например, пустой key).
    #[error("{0}")]
    BadArgs(String),
    /// Порт отвечает, но handshake DevTools не пройден (чужой/не-Light листенер).
    #[error(
        "порт DevTools {port} занят не процессом Light (handshake не пройден); \
         освободите порт или остановите чужой процесс"
    )]
    ForeignPeer {
        /// Порт, на котором найден чужой листенер.
        port: u16,
    },
    /// Пир — Light, но его версия протокола не совпадает с поддерживаемой CLI.
    #[error(
        "несовместимая версия протокола DevTools на порту {port}: \
         приложение сообщает {peer}, CLI поддерживает {supported}; \
         обновите приложение или light"
    )]
    UnsupportedProtocol {
        /// Порт, на котором найден несовместимый пир.
        port: u16,
        /// Версия протокола, сообщённая пиром.
        peer: u32,
        /// Версия протокола, которую поддерживает CLI.
        supported: u32,
    },
    /// Условие `devtools wait` не выполнено за отведённый таймаут.
    #[error("условие не выполнено за {timeout_ms} мс")]
    WaitTimeout {
        /// Таймаут ожидания в миллисекундах.
        timeout_ms: u64,
    },
    /// Окно-цель не найдено на сервере (`unknown window`).
    #[error("unknown window{}", unknown_window_suffix(*.id))]
    UnknownWindow {
        /// Идентификатор окна, если он известен CLI.
        id: Option<u32>,
    },
    /// Ответ сервера не соответствует ожидаемому (например, `error: ...`).
    #[error("{0}")]
    BadResponse(String),
}

/// Суффикс сообщения `unknown window [<id>]`.
fn unknown_window_suffix(id: Option<u32>) -> String {
    id.map(|id| format!(" {id}")).unwrap_or_default()
}

impl DevtoolsError {
    /// Стабильный машиночитаемый код ошибки (snake_case).
    pub fn code(&self) -> &'static str {
        match self {
            DevtoolsError::NotRunning => "devtools_not_running",
            DevtoolsError::Io(_) => "devtools_io",
            DevtoolsError::BadArgs(_) => "devtools_bad_args",
            DevtoolsError::ForeignPeer { .. } => "devtools_foreign_peer",
            DevtoolsError::UnsupportedProtocol { .. } => "devtools_protocol_unsupported",
            DevtoolsError::WaitTimeout { .. } => "devtools_wait_timeout",
            DevtoolsError::UnknownWindow { .. } => "devtools_unknown_window",
            DevtoolsError::BadResponse(_) => BAD_RESPONSE_CODE,
        }
    }
}

/// Результат операции клиента.
pub type Result<T> = std::io::Result<T>;

/// Аргументы одной команды `light devtools`.
#[derive(Debug, Clone)]
pub struct DevtoolsRequest {
    /// Имя подкоманды: tree, layout, find, click, type, key, state, shot,
    /// move, move-leave, dblclick, mouse-down, mouse-up, mouse-move, session.
    pub cmd: String,
    /// Строковое тело запроса после имени команды (может быть пустым).
    pub body: Option<String>,
    /// Путь для сохранения скриншота (для `shot --path`).
    pub save_path: Option<std::path::PathBuf>,
    /// Разрешён ли вывод JSON (`--json`).
    pub json: bool,
    /// Окно-цель (`--window`): добавляет префикс `@<id> ` к команде.
    pub window: Option<WindowTarget>,
}

impl DevtoolsRequest {
    /// Строит текст команды для отправки на сервер. Имя команды передаётся в
    /// верхнем регистре (протокол DevTools: TREE, LAYOUT, FIND, CLICK, …),
    /// а тело запроса — как есть (JSON может содержать пробелы). При заданной
    /// цели (`window`) перед командой добавляется префикс `@<id> `.
    pub fn to_wire(&self) -> String {
        let name = self.cmd.to_ascii_uppercase();
        // Специальный случай: CLI-подкоманда `state` → серверная SNAPSHOT.
        let name = match name.as_str() {
            "STATE" => "SNAPSHOT".to_owned(),
            "MOVE-LEAVE" => "MOVE_LEAVE".to_owned(),
            "MOUSE-DOWN" => "MOUSEDOWN".to_owned(),
            "MOUSE-UP" => "MOUSEUP".to_owned(),
            "MOUSE-MOVE" => "MOUSEMOVE".to_owned(),
            // CLI `set-state` → серверная `SET_STATE` (тот же формат тела).
            "SET-STATE" => "SET_STATE".to_owned(),
            _ => name,
        };
        let command = match &self.body {
            Some(b) => format!("{name} {b}"),
            None => name,
        };
        match self.window {
            Some(target) => format!("@{target} {command}"),
            None => command,
        }
    }
}

/// Отправляет запрос и возвращает сырую строку ответа (без завершающего `\n`).
///
/// Перед отправкой команды выполняется handshake DevTools v1 ([`probe_peer`]):
/// если пир не прошёл handshake, команда **не отправляется** и возвращается
/// ошибка (`ForeignPeer`/`UnsupportedProtocol`). При невозможности
/// подключиться — [`DevtoolsError::NotRunning`].
pub fn send_request(
    port: u16,
    req: &DevtoolsRequest,
) -> std::result::Result<String, DevtoolsError> {
    let addr = format!("127.0.0.1:{port}");
    let socket: std::net::SocketAddr = addr.parse().map_err(|_| DevtoolsError::NotRunning)?;
    let stream = TcpStream::connect_timeout(&socket, Duration::from_secs(3))
        .map_err(|_| DevtoolsError::NotRunning)?;
    let (mut stream, _) = negotiate(stream, port)?;
    // То же соединение: после handshake — отправка команды и чтение ответа
    // (read timeout 5 с, как раньше).
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
    let wire = req.to_wire();
    stream.write_all(wire.as_bytes())?;
    stream.write_all(b"\n")?;
    stream.flush()?;
    // Ответ — UTF-8: `read_line` собирает байты и декодирует один раз в конце
    // (не `byte as char`, иначе Latin-1 mojibake).
    Ok(read_line(&mut stream)?)
}

/// Handshake-строка, которую клиент шлёт серверу.
pub fn hello_line() -> String {
    "HELLO\n".to_owned()
}

/// Ожидаемый ответ сервера на `HELLO` для текущей версии протокола.
pub fn expected_hello_response() -> String {
    format!("{HELLO_PREFIX} {PROTOCOL_VERSION}")
}

/// Разбирает ответ на `HELLO`: ровно `LIGHT-DEVTOOLS <u32>` (префикс
/// [`HELLO_PREFIX`] + один пробел + только цифры, без хвоста). Иначе `None`.
pub fn parse_hello(line: &str) -> Option<u32> {
    let line = line.trim();
    let rest = line.strip_prefix(HELLO_PREFIX)?;
    let rest = rest.strip_prefix(' ')?;
    if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    rest.parse::<u32>().ok()
}

/// Подключается к порту и выполняет handshake DevTools ([`negotiate`]);
/// возвращает согласованную версию протокола пира: [`PROTOCOL_VERSION`] для
/// v1-пиров и `0` для legacy-пиров 0.24.x (`unknown command` + `PING` →
/// `PONG`).
pub fn probe_peer(port: u16) -> std::result::Result<u32, DevtoolsError> {
    let addr = format!("127.0.0.1:{port}");
    let socket: std::net::SocketAddr = addr.parse().map_err(|_| DevtoolsError::NotRunning)?;
    let stream = TcpStream::connect_timeout(&socket, Duration::from_secs(3))
        .map_err(|_| DevtoolsError::NotRunning)?;
    let (_stream, version) = negotiate(stream, port)?;
    Ok(version)
}

/// Handshake DevTools v1: шлёт `HELLO\n` и ожидает `LIGHT-DEVTOOLS <version>`.
///
/// Возвращает тот же `TcpStream` (готов к отправке команды) и согласованную
/// версию: [`PROTOCOL_VERSION`] — пир v1, `0` — legacy-пир 0.24.x (ответил
/// `unknown command` на `HELLO` и подтверждён `PING` → `PONG`).
///
/// Любой другой ответ — [`DevtoolsError::ForeignPeer`]: сырой ответ чужого
/// листенера **не** печатается и **не** попадает в текст ошибки.
fn negotiate(
    mut stream: TcpStream,
    port: u16,
) -> std::result::Result<(TcpStream, u32), DevtoolsError> {
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok();
    if stream.write_all(b"HELLO\n").is_err() {
        return Err(DevtoolsError::Io(std::io::Error::other(
            "failed to send HELLO",
        )));
    }
    if stream.flush().is_err() {
        return Err(DevtoolsError::Io(std::io::Error::other(
            "failed to flush HELLO",
        )));
    }
    // Ошибка чтения (таймаут, разрыв, пустой ответ) — пир не Light.
    let line = read_line(&mut stream).map_err(|_| DevtoolsError::ForeignPeer { port })?;
    let line = line.trim();
    if let Some(version) = parse_hello(line) {
        if version == PROTOCOL_VERSION {
            return Ok((stream, version));
        }
        return Err(DevtoolsError::UnsupportedProtocol {
            port,
            peer: version,
            supported: PROTOCOL_VERSION,
        });
    }
    if line == "unknown command" {
        // Legacy-пир 0.24.x (не знает `HELLO`): подтверждаем `PING` → `PONG`.
        stream.set_read_timeout(Some(Duration::from_secs(1))).ok();
        if stream.write_all(b"PING\n").is_err() {
            return Err(DevtoolsError::Io(std::io::Error::other(
                "failed to send PING",
            )));
        }
        if stream.flush().is_err() {
            return Err(DevtoolsError::Io(std::io::Error::other(
                "failed to flush PING",
            )));
        }
        let pong = read_line(&mut stream).map_err(|_| DevtoolsError::ForeignPeer { port })?;
        if pong.trim() == "PONG" {
            return Ok((stream, 0));
        }
        return Err(DevtoolsError::ForeignPeer { port });
    }
    // Чужой листенер (не Light) — ответ не эcho'им и в ошибку не вставляем.
    Err(DevtoolsError::ForeignPeer { port })
}

/// Читает одну строку из потока (до `\n`; `\r` отбрасывается, как в
/// клиенте). Возвращает пустую строку при EOF; IO-ошибка (в т.ч. таймаут) —
/// `Err`.
fn read_line(stream: &mut TcpStream) -> std::io::Result<String> {
    use std::io::Read;
    let mut line: Vec<u8> = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        match stream.read(&mut byte) {
            Ok(0) => break,
            Ok(_) => {
                if byte[0] == b'\n' {
                    break;
                }
                if byte[0] == b'\r' {
                    continue;
                }
                line.push(byte[0]);
            }
            Err(e) => return Err(e),
        }
    }
    Ok(String::from_utf8_lossy(&line).into_owned())
}

/// Путь к целевому PNG: если указан только каталог (существующая директория
/// или имя без расширения), добавляем `<ts>.png`; иначе путь как есть.
fn resolve_png_path(path: &std::path::Path) -> std::path::PathBuf {
    if path.is_dir() {
        let ts = format_unix_now();
        path.join(format!("{ts}.png"))
    } else if path.extension().is_none() {
        // Имя без расширения → считаем каталогом: `<name>_<ts>.png` внутри.
        // Для `.` / `` имя заменяем на `screenshot`.
        let base = path
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty() && *n != ".")
            .map(String::from)
            .unwrap_or_else(|| "screenshot".to_owned());
        path.join(format!("{base}_{}.png", format_unix_now()))
    } else {
        path.to_path_buf()
    }
}

/// Локальная метка времени для имени файла (YYYYMMDD_HHMMSS), без зависимостей.
fn format_unix_now() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86400) as i64;
    let sod = (secs % 86400) as u32;
    let (y, mo, day) = civil_from_days_local(days);
    format!(
        "{y:04}{mo:02}{day:02}_{:02}{:02}{:02}",
        sod / 3600,
        (sod % 3600) / 60,
        sod % 60
    )
}

/// Алгоритм «civil from days» (Howard Hinnant) — копия из session.rs, чтобы
/// не тянуть приватную функцию.
fn civil_from_days_local(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = if mo <= 2 { y + 1 } else { y };
    (y, mo, d)
}

/// Проверка ответа сервера: если он НЕ похож на скриншот (`base64:`), CLI
/// обязан вернуть читаемую ошибку, а не падать с `Invalid symbol` при
/// декодировании (баг 3 ТЗ 0.16.1).
pub fn is_screenshot_response(raw: &str) -> bool {
    raw.starts_with("base64:")
}

/// Сообщение об ошибке, когда сервер не вернул изображение (узнаётся по
/// строкам `unknown command`, `error: …`, `timeout` и т.п.).
pub fn shot_error_message(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed == "unknown command" {
        "Сервер не поддерживает команду SHOT (возможно, устаревшая версия приложения)".to_owned()
    } else if trimmed.starts_with("error:") || trimmed == "timeout" {
        format!("Ошибка от сервера DevTools: {trimmed}")
    } else {
        format!("Ожидался ответ `base64:<png>`, получен: `{trimmed}`")
    }
}

/// Декодирует base64-PNG (ответ `base64:<data>`) и сохраняет его в файл.
/// Возвращает путь к сохранённому файлу.
///
/// Баг 2 (ТЗ 0.16.1): если `--path` указывает на существующий каталог (или
/// имя без расширения), автоматически дописываем `_<ts>.png`. Родительский
/// каталог создаётся, если отсутствует. Ошибка `os error 5` больше не
/// возникает, если папка существует и доступна на запись.
pub fn save_png(
    base64_payload: &str,
    path: &std::path::Path,
) -> std::io::Result<std::path::PathBuf> {
    use base64::Engine;
    if !is_screenshot_response(base64_payload) {
        return Err(std::io::Error::other(shot_error_message(base64_payload)));
    }
    let target = resolve_png_path(path);
    let b64 = base64_payload
        .strip_prefix("base64:")
        .unwrap_or(base64_payload);
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .map_err(|e| std::io::Error::other(format!("base64: {e}")))?;
    if let Some(parent) = target.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&target, &bytes)?;
    Ok(target)
}

/// Разбирает флаг `--attr k=v` в пару (ключ, значение).
pub fn parse_attr(s: &str) -> std::result::Result<(String, String), DevtoolsError> {
    let (k, v) = s
        .split_once('=')
        .ok_or_else(|| DevtoolsError::BadArgs(format!("--attr expects k=v, got `{s}`")))?;
    Ok((k.to_owned(), v.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(cmd: &str, body: Option<&str>) -> DevtoolsRequest {
        DevtoolsRequest {
            cmd: cmd.to_owned(),
            body: body.map(|s| s.to_owned()),
            save_path: None,
            json: false,
            window: None,
        }
    }

    /// ТЗ 0.25.0 S2.3: `--window` → префикс `@<id> ` перед любой командой;
    /// без цели команда не меняется. `WindowTarget` — Value Object с
    /// `Display`/`FromStr`/`parse`.
    #[test]
    fn to_wire_window_target_prefix() {
        let mut click = req("click", Some(".0.1"));
        click.window = Some(WindowTarget::new(2));
        assert_eq!(click.to_wire(), "@2 CLICK .0.1");
        let mut tree = req("tree", None);
        tree.window = Some(WindowTarget::new(7));
        assert_eq!(tree.to_wire(), "@7 TREE");
        let mut select = req("select", Some("city msk"));
        select.window = Some(WindowTarget::new(10));
        assert_eq!(select.to_wire(), "@10 SELECT city msk");
        assert_eq!(req("tree", None).to_wire(), "TREE");
        assert_eq!(WindowTarget::new(5).to_string(), "5");
        assert_eq!("12".parse::<WindowTarget>().expect("parse").id(), 12);
        assert_eq!(WindowTarget::parse(" 3 ").expect("parse").id(), 3);
        assert!(WindowTarget::parse("abc").is_err());
    }

    /// ТЗ 0.25.0 S2.3: паритет CLI ↔ протокол для новых команд.
    #[test]
    fn to_wire_new_protocol_commands() {
        assert_eq!(
            req("set-state", Some("count 3")).to_wire(),
            "SET_STATE count 3"
        );
        assert_eq!(
            req("set_state", Some(r#"count {"a":1}"#)).to_wire(),
            r#"SET_STATE count {"a":1}"#
        );
        assert_eq!(req("select", Some("city msk")).to_wire(), "SELECT city msk");
        assert_eq!(req("windows", None).to_wire(), "WINDOWS");
        assert_eq!(req("focus", Some("2")).to_wire(), "FOCUS 2");
    }

    /// ТЗ 0.25.0 S2.3: коды новых ошибок.
    #[test]
    fn wait_and_window_error_codes() {
        let timeout = DevtoolsError::WaitTimeout { timeout_ms: 300 };
        assert_eq!(timeout.code(), "devtools_wait_timeout");
        assert!(timeout.to_string().contains("300"));
        let unknown = DevtoolsError::UnknownWindow { id: Some(4) };
        assert_eq!(unknown.code(), "devtools_unknown_window");
        assert!(unknown.to_string().contains("unknown window 4"));
        let bad = DevtoolsError::BadResponse("error: not a select".to_owned());
        assert_eq!(bad.code(), "devtools_bad_response");
    }

    /// Простая команда без тела → верхний регистр имени.
    #[test]
    fn to_wire_simple() {
        assert_eq!(req("tree", None).to_wire(), "TREE");
        assert_eq!(req("layout", None).to_wire(), "LAYOUT");
        assert_eq!(req("shot", None).to_wire(), "SHOT");
    }

    /// Тело передаётся как есть (JSON с пробелами не ломается).
    #[test]
    fn to_wire_with_body() {
        assert_eq!(
            req("find", Some(r#"{"tag":"button","text":"+1"}"#)).to_wire(),
            "FIND {\"tag\":\"button\",\"text\":\"+1\"}"
        );
        // TYPE: текст с пробелом сохраняется полностью.
        assert_eq!(
            req("type", Some("0.1 hello world")).to_wire(),
            "TYPE 0.1 hello world"
        );
        assert_eq!(req("key", Some("0.1 Enter")).to_wire(), "KEY 0.1 Enter");
        assert_eq!(req("click", Some("0.0")).to_wire(), "CLICK 0.0");
    }

    /// CLI-подкоманда `state` маппится на серверную SNAPSHOT.
    #[test]
    fn to_wire_state_is_snapshot() {
        assert_eq!(req("state", None).to_wire(), "SNAPSHOT");
    }

    /// `--attr k=v` разбирается; без `=` — ошибка.
    #[test]
    fn parse_attr_roundtrip() {
        assert_eq!(
            parse_attr("class=btn").expect("k=v"),
            ("class".to_owned(), "btn".to_owned())
        );
        assert!(parse_attr("no-equals").is_err());
    }

    /// ТЗ 0.16.1, баг 3: ответ сервера «не скриншот» детектируется.
    #[test]
    fn shot_error_detection() {
        assert!(is_screenshot_response("base64:AAAA"));
        assert!(!is_screenshot_response("unknown command"));
        assert!(!is_screenshot_response("timeout"));
        assert!(!is_screenshot_response("error: no frame"));
        let m = shot_error_message("unknown command");
        assert!(m.contains("SHOT"), "{m}");
        assert!(m.contains("устаревша"), "{m}");
    }

    /// ТЗ 0.16.1, баг 2: путь-каталог получает имя `<ts>.png`.
    #[test]
    fn resolve_png_path_dir_gets_timestamped_name() {
        let base = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
        let dir = base.join(format!("_resolve_dir_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create");
        let p = resolve_png_path(&dir);
        assert!(p.starts_with(&dir), "{}", p.display());
        assert!(
            p.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .ends_with(".png")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ТЗ 0.16.1, баг 2: имя без расширения → `<name>_<ts>.png` внутри.
    #[test]
    fn resolve_png_path_no_extension() {
        let p = resolve_png_path(std::path::Path::new("shots/shots"));
        assert!(
            p.starts_with(std::path::Path::new("shots/shots")),
            "{}",
            p.display()
        );
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        assert!(name.ends_with(".png"), "{name}");
        assert!(name.starts_with("shots_"), "{name}");
    }

    /// ТЗ 0.16.1, баг 2: путь с расширением `.png` возвращается как есть.
    #[test]
    fn resolve_png_path_with_png_ext() {
        let p = resolve_png_path(std::path::Path::new("out/frame.png"));
        assert_eq!(p, std::path::PathBuf::from("out/frame.png"));
    }

    /// ТЗ 0.16.1, баг 2 + 3: `save_png` в каталог создаёт файл и не падает;
    /// неизвестная команда → читаемая ошибка, не `Invalid symbol`.
    #[test]
    fn save_png_writes_file_and_rejects_unknown_command() {
        use base64::Engine;
        // Уникальный каталог рядом с исполняемым файлом — обходим `C:\Temp`
        // (в этой среде на него нет прав записи, os error 5).
        let dir = std::env::current_dir()
            .unwrap_or_else(|_| std::path::PathBuf::from("."))
            .join(format!("_save_png_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create dir");
        // Ложные "PNG" данные (не настоящий PNG) — проверяется только round-trip.
        let png_bytes: Vec<u8> = vec![137, 80, 78, 71, 13, 10, 26, 10, 1, 2, 3, 4];
        let b64 = format!(
            "base64:{}",
            base64::engine::general_purpose::STANDARD.encode(&png_bytes)
        );
        let p = save_png(&b64, &dir).expect("save");
        assert!(p.is_file(), "{} должен существовать", p.display());
        assert_eq!(std::fs::read(&p).unwrap(), png_bytes);
        // Баг 3: неизвестная команда → читаемая ошибка, не Invalid symbol.
        let err = save_png("unknown command", &dir).expect_err("должен быть error");
        assert!(err.to_string().contains("SHOT"), "{}", err);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// D6 (PHASE5-03-FIX2): `send_request` декодирует ответ как UTF-8, а не
    /// Latin-1. Баг с 0.16.0: `byte[0] as char` превращал каждый байт в code
    /// point U+00xx, искажая все многобайтовые символы (кириллица → mojibake).
    /// Loopback-сервер на порту 0: на `HELLO` — `LIGHT-DEVTOOLS 1`, на
    /// `TREE` — кириллица с `\r\n`.
    #[test]
    fn send_request_decodes_utf8_response() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let payload = "ok: Введите текст — Привет\r\n";
        let handle = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().expect("accept");
            let mut req_line = String::new();
            BufReader::new(&mut sock)
                .read_line(&mut req_line)
                .expect("read HELLO");
            assert_eq!(req_line.trim(), "HELLO");
            sock.write_all("LIGHT-DEVTOOLS 1\n".as_bytes())
                .expect("write hello response");
            sock.flush().expect("flush");
            req_line.clear();
            BufReader::new(&mut sock)
                .read_line(&mut req_line)
                .expect("read TREE");
            assert_eq!(req_line.trim(), "TREE");
            sock.write_all(payload.as_bytes()).expect("write response");
            sock.flush().expect("flush");
        });

        let got = send_request(port, &req("tree", None)).expect("response");
        handle.join().expect("join");
        assert_eq!(got, "ok: Введите текст — Привет");
    }

    /// ТЗ 0.25.0 S2.1: строгий разбор `parse_hello`.
    #[test]
    fn parse_hello_valid() {
        assert_eq!(parse_hello("LIGHT-DEVTOOLS 1"), Some(1));
        assert_eq!(parse_hello("LIGHT-DEVTOOLS 999"), Some(999));
        // Trim допустим: ответ может приходить с пробелами.
        assert_eq!(parse_hello("  LIGHT-DEVTOOLS 1  "), Some(1));
    }

    #[test]
    fn parse_hello_invalid() {
        assert_eq!(parse_hello("LIGHT-DEVTOOLS 1 extra"), None);
        assert_eq!(parse_hello("LIGHT-DEVTOOLS"), None);
        assert_eq!(parse_hello("LIGHT-DEVTOOLS x"), None);
        assert_eq!(parse_hello("PONG"), None);
        assert_eq!(parse_hello("HTTP/1.1 400"), None);
        assert_eq!(parse_hello("LIGHT-DEVTOOLS -1"), None);
        assert_eq!(parse_hello("LIGHT-DEVTOOLS 1.0"), None);
        assert_eq!(parse_hello(""), None);
    }

    /// ТЗ 0.25.0 S2.1 (BUG-12): чужой листенер (сырой текст на `HELLO`)
    /// отклоняется; текст ошибки **не содержит** сырой ответ пира, и команда
    /// не отправляется.
    #[test]
    fn send_request_foreign_peer_is_rejected_without_echo() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut line = String::new();
            BufReader::new(&mut stream)
                .read_line(&mut line)
                .expect("read HELLO");
            assert_eq!(line.trim(), "HELLO");
            stream
                .write_all(b"SECRET-FOREIGN-PAYLOAD\n")
                .expect("write response");
            stream.flush().expect("flush");
            // Если клиент всё же отправил команду — увидим строку; иначе EOF
            // (клиент закрыл соединение после неудачного handshake).
            let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
            let mut second = String::new();
            let _ = BufReader::new(&mut stream).read_line(&mut second);
        });

        let err = send_request(port, &req("tree", None)).expect_err("ошибка");
        assert!(
            matches!(err, DevtoolsError::ForeignPeer { port: p } if p == port),
            "ожидался ForeignPeer, получили: {err:?}"
        );
        assert!(
            !err.to_string().contains("SECRET-FOREIGN-PAYLOAD"),
            "чужой ответ не должен попадать в сообщение: {err}"
        );
        handle.join().expect("join");
    }

    /// ТЗ 0.25.0 S2.1 (BUG-12): слушатель, отвечающий `PONG` на любую строку
    /// (старая дыра), теперь — `ForeignPeer`, без эха.
    #[test]
    fn send_request_pong_only_foreign_is_rejected() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut line = String::new();
            BufReader::new(&mut stream)
                .read_line(&mut line)
                .expect("read HELLO");
            stream.write_all(b"PONG\n").expect("write response");
            stream.flush().expect("flush");
        });

        let err = send_request(port, &req("tree", None)).expect_err("ошибка");
        assert!(
            matches!(err, DevtoolsError::ForeignPeer { port: p } if p == port),
            "ожидался ForeignPeer, получили: {err:?}"
        );
        handle.join().expect("join");
    }

    /// ТЗ 0.25.0 S2.1: пир Light с другой версией протокола —
    /// `UnsupportedProtocol` (в сообщении только числа `peer`/`supported`).
    #[test]
    fn send_request_protocol_mismatch() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut line = String::new();
            BufReader::new(&mut stream)
                .read_line(&mut line)
                .expect("read HELLO");
            stream.write_all(b"LIGHT-DEVTOOLS 999\n").expect("write");
            stream.flush().expect("flush");
        });

        let err = send_request(port, &req("tree", None)).expect_err("ошибка");
        assert!(
            matches!(err, DevtoolsError::UnsupportedProtocol { port: p, peer, supported } if p == port && peer == 999 && supported == 1),
            "ожидался UnsupportedProtocol{{peer:999, supported:1}}, получили: {err:?}"
        );
        assert!(
            err.to_string().contains("999") && err.to_string().contains("1"),
            "сообщение должно содержать peer и supported: {err}"
        );
        handle.join().expect("join");
    }

    /// ТЗ 0.25.0 S2.1: legacy-пир 0.24.x (`unknown command` на `HELLO`,
    /// `PONG` на `PING`) проходит handshake с версией 0; команда уходит после
    /// двух шагов handshake.
    #[test]
    fn send_request_legacy_peer_via_unknown_command_and_pong() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut line = String::new();
            BufReader::new(&mut stream)
                .read_line(&mut line)
                .expect("read HELLO");
            assert_eq!(line.trim(), "HELLO");
            stream.write_all(b"unknown command\n").expect("write");
            stream.flush().expect("flush");
            line.clear();
            BufReader::new(&mut stream)
                .read_line(&mut line)
                .expect("read PING");
            assert_eq!(line.trim(), "PING");
            stream.write_all(b"PONG\n").expect("write");
            stream.flush().expect("flush");
            line.clear();
            BufReader::new(&mut stream)
                .read_line(&mut line)
                .expect("read TREE");
            assert_eq!(line.trim(), "TREE");
            stream.write_all(b"{\"ok\":true}\n").expect("write");
            stream.flush().expect("flush");
        });

        let got = send_request(port, &req("tree", None)).expect("response");
        handle.join().expect("join");
        assert_eq!(got, "{\"ok\":true}");
    }

    /// ТЗ 0.25.0 S2.1: никто не слушает → `NotRunning` (существующий текст).
    #[test]
    fn send_request_not_running() {
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        drop(listener);
        let err = send_request(port, &req("tree", None)).expect_err("ошибка");
        assert!(
            matches!(err, DevtoolsError::NotRunning),
            "получили: {err:?}"
        );
        assert_eq!(
            err.to_string(),
            "Приложение не запущено. Запустите light dev"
        );
    }

    /// Drift-guard (как `assets_templates_match_repo_docs`):
    /// `PROTOCOL_COMMANDS` совпадает с командами, реально обрабатываемыми
    /// сервером в `light-gui/src/devtools/server.rs`; константа версии
    /// совпадает; список отсортирован, уникален и содержит `HELLO`.
    ///
    /// В упакованном крейте путь к `light-gui` отсутствует — тест тихо
    /// пропускается.
    #[test]
    fn protocol_commands_drift_guard() {
        use std::path::Path;
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let server_path = manifest_dir.join("../light-gui/src/devtools/server.rs");
        // В workspace-репозитории (рядом `light-gui` или корневой `Cargo.toml`)
        // guard обязан выполниться: тихий skip дал бы «ложно-зелёный» результат.
        let in_workspace = manifest_dir.join("../light-gui/Cargo.toml").is_file()
            || manifest_dir.join("../../Cargo.toml").is_file();
        let text = match std::fs::read_to_string(&server_path) {
            Ok(text) => text,
            Err(e) if in_workspace => panic!(
                "server.rs не найден по пути {} ({}) — drift guard не может прогнаться в \
                 workspace-репозитории",
                server_path.display(),
                e
            ),
            Err(_) => return, // упакованный крейт — light-gui рядом нет
        };
        // 1) Версия протокола на сервере совпадает с клиентской.
        let expected_version = format!("PROTOCOL_VERSION: u32 = {}", PROTOCOL_VERSION);
        assert!(
            text.contains(&expected_version),
            "server.rs PROTOCOL_VERSION differs from client: {expected_version}"
        );
        // 2) Имена команд из ветвей `match name` в `dispatch_command`: извлекаем
        //    только тело функции (до первой строки `}` в колонке 0), чтобы не
        //    ловить ветви `parse_button` (`"" | "left" | "right" | "middle"`).
        //    Строки-ветви начинаются с `"NAME"` и содержат `=>`; `"A" | "B" =>`
        //    даёт оба имени.
        let lines: Vec<&str> = text.lines().collect();
        let start = lines
            .iter()
            .position(|l| l.contains("fn dispatch_command"))
            .expect("dispatch_command не найден в server.rs");
        let end = lines[start + 1..]
            .iter()
            .position(|l| l.starts_with("}"))
            .map(|i| start + 1 + i)
            .expect("конец dispatch_command не найден в server.rs");
        let mut server_commands: Vec<String> = Vec::new();
        for line in &lines[start..end] {
            let trimmed = line.trim();
            if trimmed.starts_with('"') && trimmed.contains("=>") {
                let before = &trimmed[..trimmed.find("=>").unwrap()];
                for (i, part) in before.split('"').enumerate() {
                    if i % 2 == 1 {
                        server_commands.push(part.to_owned());
                    }
                }
            }
        }
        // 3) `QUIT` обрабатывается в `handle_client`, не в match.
        if text.contains("== \"QUIT\"") {
            server_commands.push("QUIT".to_owned());
        }
        // 4) Клиентский список: отсортирован, уникален, содержит HELLO.
        assert!(
            PROTOCOL_COMMANDS.iter().all(|c| !c.is_empty()),
            "PROTOCOL_COMMANDS: пустые имена"
        );
        let mut client_sorted = PROTOCOL_COMMANDS.to_vec();
        client_sorted.sort();
        client_sorted.dedup();
        assert_eq!(
            client_sorted.len(),
            PROTOCOL_COMMANDS.len(),
            "PROTOCOL_COMMANDS должен быть уникален"
        );
        assert_eq!(
            client_sorted,
            PROTOCOL_COMMANDS.to_vec(),
            "PROTOCOL_COMMANDS должен быть отсортирован"
        );
        assert!(
            client_sorted.contains(&"HELLO"),
            "PROTOCOL_COMMANDS должен содержать HELLO"
        );
        // 5) Множества совпадают.
        let mut server_sorted = server_commands;
        server_sorted.sort();
        server_sorted.dedup();
        assert_eq!(
            server_sorted, client_sorted,
            "команды сервера != PROTOCOL_COMMANDS: server={server_sorted:?}, client={client_sorted:?}"
        );
    }
}
