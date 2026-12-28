//! TCP-сервер для DevTools: построчный протокол, передающий JSON-снимок
//! состояния UI внешним инструментам (IDE / standalone inspector).
//!
//! Версия протокола — [`PROTOCOL_VERSION`]; клиент подтверждает версию на
//! handshake: шлёт `HELLO\n`, сервер отвечает `LIGHT-DEVTOOLS <версия>\n`
//! (см. п. 1.2 ТЗ 0.25.0 S2.1, BUG-12). Старые клиенты (0.24.x), не знающие
//! `HELLO`, получают `unknown command` и продолжают работать по
//! `PING`/`PONG`-совместимости.
//!
//! Протокол (newline-delimited):
//! * Клиент шлёт `HELLO\n` — сервер отвечает `LIGHT-DEVTOOLS <version>\n`.
//! * Клиент шлёт `SNAPSHOT\n` — сервер отвечает одной строкой JSON + `\n`
//!   (или `null\n`, если снимка ещё нет).
//! * Клиент шлёт `PING\n` — сервер отвечает `PONG\n`.
//! * Клиент шлёт `CLICK <key>\n` — сервер отправляет команду клика в
//!   UI-поток (имитация нажатия элемента с ключом `key`) и ждёт результата:
//!   `ok:true\n`, если клик обработан, `ok:false\n`, если нет, либо
//!   `timeout\n`, если UI не ответил в течение секунды.
//! * Клиент шлёт `DBLCLICK <key>\n` — сервер отправляет команду двойного
//!   клика в UI-поток и ждёт результата: `ok:true\n` / `ok:false\n` /
//!   `timeout\n` (как для `CLICK`).
//! * Клиент шлёт `MOUSEDOWN <key> [left|right|middle]\n` или
//!   `MOUSEUP <key> [left|right|middle]\n` — нажатие/отпускание кнопки мыши
//!   (кнопка по умолчанию — `left`): сервер отправляет команду в UI-поток и
//!   ждёт результата: `ok:true\n` / `ok:false\n` / `timeout\n`. Пустой ключ —
//!   `missing key`, неверное имя кнопки — `invalid button: <x>`.
//! * Клиент шлёт `MOUSEMOVE <key>\n` — сервер отправляет команду движения
//!   курсора в UI-поток (координаты — центр узла из раскладки) и ждёт
//!   результата: `ok:true\n` / `ok:false\n` / `timeout\n`.
//! * Клиент шлёт `WHEEL <key> <dx> <dy>\n` — сервер отправляет команду
//!   прокрутки колесом в UI-поток (узел с ключом `key` или ближайший
//!   прокручиваемый предок; доставка `Event::Scroll` узлу и предкам) и ждёт
//!   результата: `ok\n` / `unknown key\n` / `not scrollable\n` /
//!   `timeout\n`. Пустой ключ — `missing key`, неверная дельта —
//!   `invalid delta`.
//! * Клиент шлёт `SET_STATE <field> <json>\n` — сервер отправляет команду
//!   изменения реактивного поля в UI-поток (применяет значение к активному
//!   окну) и ждёт результата: `ok:true\n`, если состояние применено,
//!   `ok:false\n`, если активного окна нет, либо `timeout\n`.
//! * Клиент шлёт `SAVE_STATE\n` — сервер просит UI-поток сохранить текущее
//!   состояние компонента в `.light/state.json` и сразу отвечает `ok\n`
//!   (запись асинхронна; результат видно при следующем запуске).
//! * Клиент шлёт `SAVE_ALL\n` — сервер просит UI-поток **синхронно**
//!   сохранить и `.light/state.json`, и принудительно написать
//!   `.light/window.json` (без дебаунса); отвечает `ok\n` только после
//!   подтверждения от UI (ТЗ 0.15.1-fix3, graceful save перед swap-kill).
//! * Клиент шлёт `QUIT\n` — сервер закрывает соединение.
//! * Неизвестная команда — сервер отвечает `unknown command\n` и продолжает
//!   обслуживание.
//!
//! Сервер слушает только на `127.0.0.1` (безопасность). Работа ведётся в
//! отдельном `[std::thread]`, не блокируя UI-поток. Клиенты обрабатываются
//! последательно (head-of-line blocking) — приемлемо для dev-инструмента.

use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::Duration;

/// Версия построчного протокола DevTools (handshake `HELLO`).
///
/// Клиент (`light-cli-core::devtools::PROTOCOL_VERSION`) дублирует эту
/// константу — крейты не могут импортировать друг друга; расхождение
/// ловит drift-guard-тест в клиенте (`protocol_commands_drift_guard`).
pub const PROTOCOL_VERSION: u32 = 1;

/// Количество попыток bind при занятом порту (включая первую).
const BIND_ATTEMPTS: u32 = 3;

/// Пауза между повторными попытками bind (секунды).
const BIND_RETRY_DELAY: Duration = Duration::from_secs(1);

/// Запускает TCP-сервер на `127.0.0.1:port`.
///
/// Возвращает фактический порт (полезно при `port = 0`, когда ОС выбирает
/// свободный порт сама). Сервер обрабатывает клиентов в отдельном потоке;
/// сам вызов возвращает немедленно.
///
/// Если порт занят (`ErrorKind::AddrInUse`, на Windows — `os error 10048`)
/// — повторные попытки с интервалом [`BIND_RETRY_DELAY`], всего
/// [`BIND_ATTEMPTS`] раз: освобождающий процесс (прошлый `light dev`)
/// обычно успевает закрыть сокет между запусками. Ошибки выводятся в лог
/// без предупреждений; ошибка возвращается только после исчерпания
/// попыток.
///
/// # Ошибки
///
/// Возвращает ошибку, если `TcpListener::bind` не удался ни при одной
/// попытке (например, порт стабильно занят).
pub fn start(port: u16) -> std::io::Result<u16> {
    let mut last_err: Option<std::io::Error> = None;
    for attempt in 1..=BIND_ATTEMPTS {
        match TcpListener::bind(("127.0.0.1", port)) {
            Ok(listener) => {
                let addr = listener.local_addr()?;
                thread::spawn(move || {
                    for stream in listener.incoming().flatten() {
                        handle_client(stream);
                    }
                });
                return Ok(addr.port());
            }
            Err(err) if err.kind() == ErrorKind::AddrInUse && attempt < BIND_ATTEMPTS => {
                eprintln!(
                    "light: devtools-порт {} занят (освобождается?), \
                     повторная попытка {attempt}/{BIND_ATTEMPTS} через 1 c",
                    port
                );
                last_err = Some(err);
                thread::sleep(BIND_RETRY_DELAY);
            }
            Err(err) => {
                return Err(err);
            }
        }
    }
    // Цикл завершился только в ветке AddrInUse на последней попытке
    // (остальные варианты возвращают из тела цикла).
    Err(last_err.unwrap_or_else(|| std::io::Error::other("не удалось занять devtools-порт")))
}

/// Читает одну строку (до `\n` или EOF) из TCP-потока.
fn read_line(stream: &mut TcpStream) -> std::io::Result<String> {
    let mut buf = Vec::new();
    // Читаем байт за байтом до `\n` или EOF. Для коротких команд (десятки
    // байт) накладные расходы пренебрежимо малы.
    let mut byte = [0u8; 1];
    loop {
        match stream.read(&mut byte)? {
            0 => return Ok(String::from_utf8_lossy(&buf).into_owned()),
            _ => {
                if byte[0] == b'\n' {
                    return Ok(String::from_utf8_lossy(&buf).into_owned());
                }
                buf.push(byte[0]);
            }
        }
    }
}

/// Обрабатывает одного клиента до закрытия соединения или команды `QUIT`.
fn handle_client(mut stream: TcpStream) {
    while let Some(command) = read_command(&mut stream) {
        if command.is_empty() {
            continue;
        }
        // QUIT не шлёт ответа — просто закрывает соединение (клиент видит EOF).
        if command == "QUIT" {
            break;
        }
        let response = dispatch_command(&command);
        if write_response(&mut stream, &response).is_none() {
            break;
        }
    }
}

/// Отправляет управляющую команду и ждёт булев результат (1 с).
/// Используется новыми командами; существующие (`CLICK`, `MOVE`, …) не трогаем.
fn wait_bool(send: impl FnOnce(std::sync::mpsc::Sender<bool>)) -> String {
    let (tx, rx) = std::sync::mpsc::channel();
    send(tx);
    match rx.recv_timeout(std::time::Duration::from_secs(1)) {
        Ok(true) => "ok:true".to_owned(),
        Ok(false) => "ok:false".to_owned(),
        _ => "timeout".to_owned(),
    }
}

/// Разбирает кнопку мыши: `""`/`left` → Left, `right` → Right, `middle` → Middle.
fn parse_button(raw: &str) -> Option<light_vdom::vdom::MouseButton> {
    match raw.trim() {
        "" | "left" => Some(light_vdom::vdom::MouseButton::Left),
        "right" => Some(light_vdom::vdom::MouseButton::Right),
        "middle" => Some(light_vdom::vdom::MouseButton::Middle),
        _ => None,
    }
}

/// Разбирает префикс адресации окна `@<id> ` (ТЗ 0.25.0 S2.3): возвращает
/// цель (если префикс есть) и остаток — обычную команду. Нечисловой id —
/// `invalid window` без отправки команды в UI-поток.
fn split_window_target(command: &str) -> Result<(Option<super::WindowTarget>, &str), &'static str> {
    let Some(after_at) = command.strip_prefix('@') else {
        return Ok((None, command));
    };
    let (raw_id, rest) = match after_at.split_once(' ') {
        Some((id, rest)) => (id, rest.trim_start()),
        None => (after_at, ""),
    };
    let id = raw_id.parse::<u32>().map_err(|_| "invalid window")?;
    Ok((Some(super::WindowTarget(id)), rest))
}

/// Оборачивает команду адресацией окна `Targeted` (без цели — как есть,
/// обратная совместимость со старыми клиентами).
fn targeted(
    target: Option<super::WindowTarget>,
    inner: super::DevToolsCommand,
) -> super::DevToolsCommand {
    match target {
        Some(target) => super::DevToolsCommand::Targeted {
            target,
            inner: Box::new(inner),
        },
        None => inner,
    }
}

/// Выполняет одну команду протокола и возвращает строку-ответ.
fn dispatch_command(command: &str) -> String {
    // Префикс окна `@<id> ` разбирается до имени команды (ТЗ 0.25.0 S2.3).
    let (target, command) = match split_window_target(command) {
        Ok(parsed) => parsed,
        Err(message) => return message.to_owned(),
    };
    // Разбираем команду: первое слово — имя, остальное — аргументы.
    // Для FIND аргумент — JSON (может содержать пробелы), поэтому берём
    // весь остаток строки как единый `rest`.
    let (name, rest) = command.split_once(' ').unwrap_or((command, ""));

    match name {
        // ТЗ 0.25.0 S2.3: список окон приложения (`{"windows":[...]}`).
        "WINDOWS" => {
            let (tx, rx) = std::sync::mpsc::channel();
            super::send_command(targeted(
                target,
                super::DevToolsCommand::Windows { response_tx: tx },
            ));
            match rx.recv_timeout(std::time::Duration::from_secs(2)) {
                Ok(Some(s)) => s,
                Ok(None) | Err(_) => "timeout".to_owned(),
            }
        }
        // ТЗ 0.25.0 S2.3: сделать окно `<id>` активным.
        "FOCUS" => {
            let raw = rest.trim();
            let Ok(id) = raw.parse::<u32>() else {
                return "invalid window".to_owned();
            };
            let (tx, rx) = std::sync::mpsc::channel();
            super::send_command(super::DevToolsCommand::Focus {
                target: super::WindowTarget(id),
                response_tx: tx,
            });
            match rx.recv_timeout(std::time::Duration::from_secs(1)) {
                Ok(true) => "ok".to_owned(),
                Ok(false) => "unknown window".to_owned(),
                _ => "timeout".to_owned(),
            }
        }
        // ТЗ 0.25.0 S2.3: выбрать значение `<select>` (только elements-select;
        // при выключенной фиче UI отвечает `error: select not supported`).
        "SELECT" => {
            let mut sp = rest.splitn(2, ' ');
            let key = sp.next().unwrap_or("").trim();
            let value = sp.next().unwrap_or("");
            if key.is_empty() {
                return "missing key".to_owned();
            }
            if value.is_empty() {
                return "missing value".to_owned();
            }
            let (tx, rx) = std::sync::mpsc::channel();
            super::send_command(targeted(
                target,
                super::DevToolsCommand::Select {
                    key: key.to_owned(),
                    value: value.to_owned(),
                    response_tx: tx,
                },
            ));
            match rx.recv_timeout(std::time::Duration::from_secs(1)) {
                Ok(Some(s)) => s,
                Ok(None) | Err(_) => "timeout".to_owned(),
            }
        }
        "SNAPSHOT" => {
            let raw = super::read_latest_snapshot().unwrap_or_else(|| "null".to_owned());
            super::snapshot_json_with_metrics(&raw, super::metrics::snapshot())
        }
        // ТЗ 0.25.0 S2.1 (BUG-12): handshake — клиент подтверждает версию
        // протокола, сервер отвечает `LIGHT-DEVTOOLS <version>`.
        "HELLO" => format!("LIGHT-DEVTOOLS {PROTOCOL_VERSION}"),
        "PING" => "PONG".to_owned(),
        "CLICK" => {
            let key = rest.trim();
            if !key.is_empty() {
                // Ожидаем результат обработки клика из UI-потока (1 с —
                // достаточно, чтобы UI успел проснуться и обработать команду;
                // если окно не запущено/зависло — ответим `timeout`).
                let (tx, rx) = std::sync::mpsc::channel();
                super::send_command(targeted(
                    target,
                    super::DevToolsCommand::Click {
                        key: key.to_owned(),
                        response_tx: tx,
                    },
                ));
                match rx.recv_timeout(std::time::Duration::from_secs(1)) {
                    Ok(true) => "ok:true".to_owned(),
                    Ok(false) => "ok:false".to_owned(),
                    _ => "timeout".to_owned(),
                }
            } else {
                "missing key".to_owned()
            }
        }
        "DBLCLICK" => {
            let key = rest.trim();
            if key.is_empty() {
                return "missing key".to_owned();
            }
            wait_bool(|response_tx| {
                super::send_command(targeted(
                    target,
                    super::DevToolsCommand::Dblclick {
                        key: key.to_owned(),
                        response_tx,
                    },
                ));
            })
        }
        "MOUSEDOWN" | "MOUSEUP" => {
            // `rest` = `<key> [button]`.
            let mut sp = rest.splitn(2, ' ');
            let key = sp.next().unwrap_or("").trim();
            let raw_button = sp.next().unwrap_or("").trim();
            if key.is_empty() {
                return "missing key".to_owned();
            }
            let Some(button) = parse_button(raw_button) else {
                return format!("invalid button: {raw_button}");
            };
            let is_down = name == "MOUSEDOWN";
            wait_bool(|response_tx| {
                let cmd = if is_down {
                    super::DevToolsCommand::Mousedown {
                        key: key.to_owned(),
                        button,
                        response_tx,
                    }
                } else {
                    super::DevToolsCommand::Mouseup {
                        key: key.to_owned(),
                        button,
                        response_tx,
                    }
                };
                super::send_command(targeted(target, cmd));
            })
        }
        "MOUSEMOVE" => {
            let key = rest.trim();
            if key.is_empty() {
                return "missing key".to_owned();
            }
            wait_bool(|response_tx| {
                super::send_command(targeted(
                    target,
                    super::DevToolsCommand::Mousemove {
                        key: key.to_owned(),
                        response_tx,
                    },
                ));
            })
        }
        "SET_STATE" => {
            // `rest` = `<field> <json>` (JSON может содержать пробелы).
            let mut sp = rest.splitn(2, ' ');
            let field = sp.next().unwrap_or("");
            let raw_value = sp.next().unwrap_or("");
            if field.is_empty() {
                return "missing field".to_owned();
            }
            // `raw_value` — JSON-значение поля; при его отсутствии или ошибке
            // разбора отвечаем сразу, не отправляя команду в UI-поток.
            let value = match serde_json::from_str::<serde_json::Value>(raw_value) {
                Ok(value) => value,
                Err(_) => return "invalid json".to_owned(),
            };
            // Как и для CLICK: ожидаем применения состояния из UI-потока
            // (1 с достаточно; если окна нет или оно зависло — `ok:false` /
            // `timeout`).
            let (tx, rx) = std::sync::mpsc::channel();
            super::send_command(targeted(
                target,
                super::DevToolsCommand::SetState {
                    field: field.to_owned(),
                    value,
                    response_tx: tx,
                },
            ));
            match rx.recv_timeout(std::time::Duration::from_secs(1)) {
                Ok(true) => "ok:true".to_owned(),
                Ok(false) => "ok:false".to_owned(),
                _ => "timeout".to_owned(),
            }
        }
        "SAVE_STATE" => {
            // Сохранение состояния выполняется асинхронно в UI-потоке (см.
            // `window/mod.rs`); сервер отвечает сразу, не ожидая записи.
            super::send_command(targeted(target, super::DevToolsCommand::SaveState));
            "ok".to_owned()
        }
        "RELOAD_TEMPLATE" => {
            // Перечтение HTML-шаблона выполняется асинхронно в UI-потоке;
            // сервер отвечает сразу, не ожидая перерисовки.
            super::send_command(targeted(target, super::DevToolsCommand::ReloadTemplate));
            "ok".to_owned()
        }
        "SAVE_ALL" => {
            // ТЗ 0.15.1-fix3: supervisor шлёт SAVE_ALL перед kill. Ожидаем
            // подтверждения из UI-потока (до 1 с), что state.json + window.json
            // записаны, и отвечаем `ok` / `timeout`.
            let (tx, rx) = std::sync::mpsc::channel();
            super::send_command(targeted(
                target,
                super::DevToolsCommand::SaveAll { response_tx: tx },
            ));
            match rx.recv_timeout(std::time::Duration::from_secs(1)) {
                Ok(true) => "ok".to_owned(),
                Ok(false) => "error".to_owned(),
                _ => "timeout".to_owned(),
            }
        }
        // ─── ТЗ 0.16.0: агентовые команды ──────────────────────────────────
        // TREE / LAYOUT / FIND / SHOT требуют доступа к живому VDOM-дереву,
        // раскладке и буферу кадра — поэтому доставляются в UI-поток как
        // команды с каналом возврата (как TYPE/KEY). Результат — JSON-строка
        // или `base64:...`, либо `null` / `error: ...`.
        "TREE" => {
            let (tx, rx) = std::sync::mpsc::channel();
            super::send_command(targeted(
                target,
                super::DevToolsCommand::Tree { response_tx: tx },
            ));
            match rx.recv_timeout(std::time::Duration::from_secs(2)) {
                Ok(Some(s)) => s,
                Ok(None) | Err(_) => "timeout".to_owned(),
            }
        }
        "LAYOUT" => {
            let (tx, rx) = std::sync::mpsc::channel();
            super::send_command(targeted(
                target,
                super::DevToolsCommand::LayoutCmd { response_tx: tx },
            ));
            match rx.recv_timeout(std::time::Duration::from_secs(2)) {
                Ok(Some(s)) => s,
                Ok(None) | Err(_) => "timeout".to_owned(),
            }
        }
        "FIND" => {
            let query = rest.trim();
            if query.is_empty() {
                return "missing query".to_owned();
            }
            let (tx, rx) = std::sync::mpsc::channel();
            super::send_command(targeted(
                target,
                super::DevToolsCommand::Find {
                    query: query.to_owned(),
                    response_tx: tx,
                },
            ));
            match rx.recv_timeout(std::time::Duration::from_secs(2)) {
                Ok(Some(s)) => s,
                Ok(None) | Err(_) => "timeout".to_owned(),
            }
        }
        "TYPE" => {
            // `rest` = `<key> <text>` (текст может содержать пробелы).
            let mut sp = rest.splitn(2, ' ');
            let key = sp.next().unwrap_or("").trim();
            let text = sp.next().unwrap_or("");
            if key.is_empty() {
                return "missing key".to_owned();
            }
            let (tx, rx) = std::sync::mpsc::channel();
            super::send_command(targeted(
                target,
                super::DevToolsCommand::Type {
                    key: key.to_owned(),
                    text: text.to_owned(),
                    response_tx: tx,
                },
            ));
            match rx.recv_timeout(std::time::Duration::from_secs(1)) {
                Ok(Some(s)) => s,
                Ok(None) | Err(_) => "timeout".to_owned(),
            }
        }
        "KEY" => {
            // `rest` = `<key> <KeyName>`.
            let mut sp = rest.splitn(2, ' ');
            let key = sp.next().unwrap_or("").trim();
            let keyname = sp.next().unwrap_or("").trim();
            if key.is_empty() || keyname.is_empty() {
                return "missing key or keyname".to_owned();
            }
            let (tx, rx) = std::sync::mpsc::channel();
            super::send_command(targeted(
                target,
                super::DevToolsCommand::Key {
                    key: key.to_owned(),
                    keyname: keyname.to_owned(),
                    response_tx: tx,
                },
            ));
            match rx.recv_timeout(std::time::Duration::from_secs(1)) {
                Ok(Some(s)) => s,
                Ok(None) | Err(_) => "timeout".to_owned(),
            }
        }
        "WHEEL" => {
            // `rest` = `<key> <dx> <dy>`.
            let mut sp = rest.splitn(3, ' ');
            let key = sp.next().unwrap_or("").trim();
            let raw_dx = sp.next().unwrap_or("").trim();
            let raw_dy = sp.next().unwrap_or("").trim();
            if key.is_empty() {
                return "missing key".to_owned();
            }
            let (dx, dy) = match (raw_dx.parse::<f32>(), raw_dy.parse::<f32>()) {
                (Ok(dx), Ok(dy)) => (dx, dy),
                _ => return "invalid delta".to_owned(),
            };
            let (tx, rx) = std::sync::mpsc::channel();
            super::send_command(targeted(
                target,
                super::DevToolsCommand::Wheel {
                    key: key.to_owned(),
                    dx,
                    dy,
                    response_tx: tx,
                },
            ));
            match rx.recv_timeout(std::time::Duration::from_secs(1)) {
                Ok(Some(s)) => s,
                Ok(None) | Err(_) => "timeout".to_owned(),
            }
        }
        "SHOT" => {
            // Захват кадра требует доступа к буферу рендера — доставляем
            // команду в UI-поток через вариант Shot { response_tx }; ответ —
            // `base64:<png>` либо `error: ...` / `timeout`.
            let (tx, rx) = std::sync::mpsc::channel();
            super::send_command(targeted(
                target,
                super::DevToolsCommand::Shot { response_tx: tx },
            ));
            match rx.recv_timeout(std::time::Duration::from_secs(2)) {
                Ok(Some(s)) => s,
                Ok(None) | Err(_) => "timeout".to_owned(),
            }
        }
        "MOVE" => {
            let key = rest.trim();
            if !key.is_empty() {
                let (tx, rx) = std::sync::mpsc::channel();
                super::send_command(targeted(
                    target,
                    super::DevToolsCommand::MoveEnter {
                        key: key.to_owned(),
                        response_tx: tx,
                    },
                ));
                match rx.recv_timeout(std::time::Duration::from_secs(1)) {
                    Ok(true) => "ok:true".to_owned(),
                    Ok(false) => "ok:false".to_owned(),
                    _ => "timeout".to_owned(),
                }
            } else {
                "missing key".to_owned()
            }
        }
        "MOVE_LEAVE" => {
            let key = rest.trim();
            if !key.is_empty() {
                let (tx, rx) = std::sync::mpsc::channel();
                super::send_command(targeted(
                    target,
                    super::DevToolsCommand::MoveLeave {
                        key: key.to_owned(),
                        response_tx: tx,
                    },
                ));
                match rx.recv_timeout(std::time::Duration::from_secs(1)) {
                    Ok(true) => "ok:true".to_owned(),
                    Ok(false) => "ok:false".to_owned(),
                    _ => "timeout".to_owned(),
                }
            } else {
                "missing key".to_owned()
            }
        }
        "SHUTDOWN" => {
            // ТЗ PHASE3-04: graceful-завершение приложения. Выполняется
            // асинхронно в UI-потоке (завершает event loop); сервер отвечает
            // сразу, не ожидая закрытия.
            super::send_command(super::DevToolsCommand::Shutdown);
            "ok".to_owned()
        }
        _ => "unknown command".to_owned(),
    }
}

/// Читает следующую команду от клиента; `None` при EOF или ошибке.
fn read_command(stream: &mut TcpStream) -> Option<String> {
    let line = read_line(stream).ok()?;
    if line.is_empty() {
        None
    } else {
        Some(line.trim().to_owned())
    }
}

/// Отправляет строку-ответ клиенту; `None` если соединение обрвано.
fn write_response(stream: &mut TcpStream, text: &str) -> Option<()> {
    writeln!(stream, "{}", text).ok()?;
    stream.flush().ok()?;
    Some(())
}

#[cfg(test)]
mod tests {
    use super::dispatch_command;
    use crate::devtools::{DevToolsCommand, drain_commands};

    /// ТЗ 0.25.0 S2.1 (BUG-12): `HELLO` — handshake, сервер отвечает
    /// `LIGHT-DEVTOOLS <PROTOCOL_VERSION>`.
    #[test]
    fn dispatch_hello_returns_protocol_version() {
        assert_eq!(
            dispatch_command("HELLO"),
            format!("LIGHT-DEVTOOLS {}", super::PROTOCOL_VERSION),
            "HELLO должен отвечать версией протокола"
        );
        assert_eq!(dispatch_command("HELLO"), "LIGHT-DEVTOOLS 1");
    }

    /// ТЗ 0.25.0 S2.1 (BUG-12): `PING` → `PONG` и неизвестная команда →
    /// `unknown command` не сломаны handshake-командой.
    #[test]
    fn dispatch_ping_and_unknown_unchanged() {
        assert_eq!(dispatch_command("PING"), "PONG");
        assert_eq!(dispatch_command("SOME_UNKNOWN_COMMAND"), "unknown command");
    }

    /// ТЗ PHASE3-04: `SHUTDOWN` — сервер отвечает `ok` сразу после отправки
    /// команды в UI-поток (завершение асинхронно).
    ///
    /// `send_command(Shutdown)` кладёт команду в глобальную `COMMAND_QUEUE`;
    /// без drain она мусорит очередь для WHEEL-тестов, которые проверяют
    /// точное содержимое между двумя `drain_commands` (гонка: 1-с окно
    /// `recv_timeout`). Забираем лок и дренируем очередь.
    #[test]
    fn dispatch_shutdown_returns_ok() {
        let _lock = WHEEL_TEST_LOCK.lock().unwrap();
        let response = dispatch_command("SHUTDOWN");
        drain_commands();
        assert_eq!(response, "ok");
    }

    /// Очередь команд DevTools — глобальный мьютекс-канал: тесты, которые
    /// читают её через `drain_commands`, должны выполняться по очереди.
    static WHEEL_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// ТЗ 0.23.0: `WHEEL <key> <dx> <dy>` — сервер кладёт команду в очередь
    /// UI-потока с ключом и дельтами; без запущенного приложения отвечает
    /// `timeout`.
    #[test]
    fn dispatch_wheel_queues_command_with_key_and_deltas() {
        let _lock = WHEEL_TEST_LOCK.lock().unwrap();
        drain_commands();
        // Без приложения канал возврата не закрывается — сервер ждёт 1 с.
        assert_eq!(dispatch_command("WHEEL scroll-pane 80 240"), "timeout");
        let cmds = drain_commands();
        assert_eq!(cmds.len(), 1, "должен быть ровно один Wheel-команд");
        match &cmds[0] {
            DevToolsCommand::Wheel { key, dx, dy, .. } => {
                assert_eq!(key, "scroll-pane");
                assert_eq!(*dx, 80.0);
                assert_eq!(*dy, 240.0);
            }
            other => panic!("ожидалась Wheel-команда, получил: {other:?}"),
        }
    }

    /// ТЗ 0.23.0: `WHEEL` — проверка формата до отправки команды: без ключа
    /// и при некорректных дельтах команда не уходит в очередь.
    #[test]
    fn dispatch_wheel_validates_args() {
        let _lock = WHEEL_TEST_LOCK.lock().unwrap();
        assert_eq!(dispatch_command("WHEEL"), "missing key");
        assert_eq!(dispatch_command("WHEEL scroll-pane"), "invalid delta");
        assert_eq!(
            dispatch_command("WHEEL scroll-pane abc def"),
            "invalid delta"
        );
        assert!(
            drain_commands().is_empty(),
            "невалидные дельты не отправляются"
        );
    }

    /// ТЗ 0.25.0 S2.2: `KEY <key> <Name>` с расширенными именованными
    /// клавишами (`Space`, `ArrowUp`, …) кладёт команду в очередь UI-потока.
    #[test]
    fn dispatch_key_forwards_extended_named_key() {
        let _lock = WHEEL_TEST_LOCK.lock().unwrap();
        drain_commands();
        // Без приложения канал возврата не закрывается — ждём таймаут.
        assert_eq!(dispatch_command("KEY .0.1 Space"), "timeout");
        let cmds = drain_commands();
        assert_eq!(cmds.len(), 1, "должен быть ровно один Key-команд");
        match &cmds[0] {
            DevToolsCommand::Key { key, keyname, .. } => {
                assert_eq!(key, ".0.1");
                assert_eq!(keyname, "Space");
            }
            other => panic!("ожидалась Key-команда, получил: {other:?}"),
        }
    }

    /// ТЗ 0.25.0 S2.3: префикс `@<id> ` разбирается до имени команды;
    /// нечисловой id → `invalid window` без отправки в UI-поток.
    #[test]
    fn split_window_target_parses_prefix() {
        assert_eq!(super::split_window_target("TREE"), Ok((None, "TREE")));
        let (target, rest) = super::split_window_target("@2 TREE").expect("prefix");
        assert_eq!(target.map(|t| t.0), Some(2));
        assert_eq!(rest, "TREE");
        let (target, rest) =
            super::split_window_target("@10 SELECT city multi word").expect("prefix select");
        assert_eq!(target.map(|t| t.0), Some(10));
        assert_eq!(rest, "SELECT city multi word");
        assert_eq!(
            super::dispatch_command("@abc TREE"),
            "invalid window",
            "нечисловой id не уходит в UI-поток"
        );
        assert_eq!(super::dispatch_command("@ TREE"), "invalid window");
    }

    /// ТЗ 0.25.0 S2.3: `@2 CLICK` кладёт в очередь `Targeted` с целью 2;
    /// команда без префикса остаётся прежней (обратная совместимость).
    #[test]
    fn dispatch_targeted_click_wraps_command() {
        let _lock = WHEEL_TEST_LOCK.lock().unwrap();
        drain_commands();
        assert_eq!(dispatch_command("@2 CLICK .0.1"), "timeout");
        let cmds = drain_commands();
        assert_eq!(cmds.len(), 1);
        match &cmds[0] {
            DevToolsCommand::Targeted { target, inner } => {
                assert_eq!(target.0, 2);
                assert!(
                    matches!(inner.as_ref(), DevToolsCommand::Click { key, .. } if key == ".0.1"),
                    "ожидался Click, получил: {inner:?}"
                );
            }
            other => panic!("ожидался Targeted{{target:2}}, получил: {other:?}"),
        }
    }

    /// ТЗ 0.25.0 S2.3: `SELECT <key> <value>` — пробелы в value сохраняются,
    /// пустые аргументы отсекаются до очереди; `@id` оборачивает команду.
    #[test]
    fn dispatch_select_validates_and_queues_targeted() {
        let _lock = WHEEL_TEST_LOCK.lock().unwrap();
        drain_commands();
        assert_eq!(dispatch_command("SELECT"), "missing key");
        assert_eq!(dispatch_command("SELECT city"), "missing value");
        assert!(drain_commands().is_empty(), "невалидные args не в очередь");
        assert_eq!(dispatch_command("@3 SELECT city multi word"), "timeout");
        let cmds = drain_commands();
        assert_eq!(cmds.len(), 1);
        match &cmds[0] {
            DevToolsCommand::Targeted { target, inner } => {
                assert_eq!(target.0, 3);
                match inner.as_ref() {
                    DevToolsCommand::Select { key, value, .. } => {
                        assert_eq!(key, "city");
                        assert_eq!(value, "multi word");
                    }
                    other => panic!("ожидался Select, получил: {other:?}"),
                }
            }
            other => panic!("ожидался Targeted, получил: {other:?}"),
        }
    }

    /// ТЗ 0.25.0 S2.3: `FOCUS <id>` — нечисловой id → `invalid window` сразу;
    /// числовой без приложения — в очередь UI-потока и `timeout`.
    #[test]
    fn dispatch_focus_validates_id_and_queues() {
        let _lock = WHEEL_TEST_LOCK.lock().unwrap();
        drain_commands();
        assert_eq!(dispatch_command("FOCUS abc"), "invalid window");
        assert!(drain_commands().is_empty(), "invalid window не в очередь");
        assert_eq!(dispatch_command("FOCUS 7"), "timeout");
        let cmds = drain_commands();
        assert_eq!(cmds.len(), 1);
        match &cmds[0] {
            DevToolsCommand::Focus { target, .. } => assert_eq!(target.0, 7),
            other => panic!("ожидался Focus, получил: {other:?}"),
        }
    }

    /// ТЗ 0.25.0 S2.3: `WINDOWS` уходит в UI-поток (без приложения — `timeout`).
    #[test]
    fn dispatch_windows_queues_command() {
        let _lock = WHEEL_TEST_LOCK.lock().unwrap();
        drain_commands();
        assert_eq!(dispatch_command("WINDOWS"), "timeout");
        let cmds = drain_commands();
        assert_eq!(cmds.len(), 1);
        assert!(
            matches!(&cmds[0], DevToolsCommand::Windows { .. }),
            "ожидался Windows, получил: {:?}",
            cmds[0]
        );
    }

    /// ТЗ 0.23.0 (Phase C): без запущенного приложения снимок пуст — сервер
    /// отвечает `null`, metrics-passthrough не ломает ответ.
    #[test]
    fn dispatch_snapshot_without_window_returns_null() {
        let _lock = WHEEL_TEST_LOCK.lock().unwrap();
        crate::devtools::snapshot::clear_latest_snapshot_for_test();
        assert_eq!(dispatch_command("SNAPSHOT"), "null");
    }

    /// ТЗ 0.23.0 (Phase C): ответ на `SNAPSHOT` содержит метрики
    /// производительности, подмешанные в сохранённый снимок.
    #[test]
    fn dispatch_snapshot_includes_metrics() {
        let _lock = WHEEL_TEST_LOCK.lock().unwrap();
        crate::devtools::update_latest_snapshot(
            r#"{"window_token":1,"vdom":{"tag":"div"},"state":{},"layout":null}"#.to_owned(),
        );
        let response = dispatch_command("SNAPSHOT");
        let value: serde_json::Value = serde_json::from_str(&response).unwrap();
        assert_eq!(value["window_token"], 1);
        assert!(
            value["metrics"].is_object(),
            "нет метрик в ответе: {response}"
        );
        for field in [
            "fps",
            "idle_ms",
            "frame_ms",
            "diff_ms",
            "layout_ms",
            "click_ms",
            "click_to_frame_ms",
            "count",
        ] {
            assert!(
                value["metrics"].get(field).is_some(),
                "не хватает метрики {field}: {response}"
            );
        }
    }
}
