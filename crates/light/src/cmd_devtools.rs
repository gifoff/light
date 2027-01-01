//! ТЗ 0.16.0: подкоманда `light devtools` — агентное управление DevTools по TCP.
//!
//! Каждый подподкоманда отправляет одну команду на `127.0.0.1:<port>` (по
//! умолчанию 9229) и печатает ответ. При активной сессии (`session start`)
//! все команды логируются в `.light/agent-sessions/<id>/actions.jsonl`, а
//! скриншоты сохраняются в `screenshots/`.

use std::path::PathBuf;

use clap::{Args, Subcommand, ValueEnum};
use light_fw_cli_core::devtools::{
    BAD_RESPONSE_CODE, DEFAULT_PORT, DevtoolsError, DevtoolsRequest, NOT_FOUND_CODE, WindowTarget,
    parse_attr, save_png, send_request,
};
use serde_json::Value;

mod help;
mod wait;

use help::HelpArgs;
use wait::WaitArgs;

/// Аргументы подкоманды `devtools`.
#[derive(Args, Debug)]
pub struct DevtoolsArgs {
    /// Окно-цель (`@<id>`): доступно до и после подкоманды; для `session`/
    /// `help` игнорируется.
    #[arg(long, global = true)]
    pub window: Option<u32>,
    #[command(subcommand)]
    pub cmd: DevtoolsCmd,
}

/// Подкоманды `light devtools`.
///
/// Встроенная clap-подкоманда `help` отключена: её место занимает наша
/// `Help` (`light devtools help [--json]`, справка без сети/приложения);
/// `--help`/`-h` при этом работает как обычно.
#[derive(Subcommand, Debug)]
#[command(disable_help_subcommand = true)]
pub enum DevtoolsCmd {
    /// Вывести дерево VDOM (ключи, теги, текст, дети).
    Tree(Shell),
    /// Вывести дерево layout (прямые углы x,y,w,h).
    Layout(Shell),
    /// Найти узел по запросу JSON `{"tag":..,"text":..,"attr":{..}}`.
    Find(FindArgs),
    /// Клик по ключу или координатам.
    Click(ClickArgs),
    /// Ввести текст в поле.
    Type(TypeArgs),
    /// Отправить именованную клавишу (Enter/Tab/Escape/Space/Backspace/Delete/
    /// ArrowUp/ArrowDown/ArrowLeft/ArrowRight/Home/End).
    Key(KeyArgs),
    /// Снимок состояния приложения (JSON).
    State(Shell),
    /// Скриншот (base64 PNG); при `--path` сохраняет файл.
    Shot(ShotArgs),
    /// Симулировать наведение курсора на элемент (Mouseenter).
    Move(MoveArgs),
    /// Симулировать уход курсора с элемента (Mouseleave).
    MoveLeave(MoveArgs),
    /// Двойной клик по ключу.
    Dblclick(MoveArgs),
    /// Нажатие кнопки мыши.
    MouseDown(MouseButtonArgs),
    /// Отпускание кнопки мыши.
    MouseUp(MouseButtonArgs),
    /// Движение курсора над узлом (координаты — центр узла из раскладки).
    MouseMove(MoveArgs),
    /// Симулировать прокрутку колесом мыши/трекпадом узла (Event::Scroll).
    Wheel(WheelArgs),
    /// Список окон приложения: id, active, rect (`WINDOWS`).
    Windows(Shell),
    /// Сделать окно активным по идентификатору (`FOCUS <id>`).
    Focus(FocusArgs),
    /// Выбрать значение `<select>` по ключу (`SELECT <key> <value>`).
    Select(SelectArgs),
    /// Изменить реактивное поле: `<field> <json>` (`SET_STATE`).
    SetState(SetStateArgs),
    /// Ожидать узел/значение состояния (`wait --node/--state`).
    Wait(WaitArgs),
    /// Справка DevTools с примерами команд.
    Help(HelpArgs),
    /// Управление session recorder: start / stop.
    Session(SessionArgs),
}

/// Общий «холщовой» аргумент для команд без параметров.
#[derive(Args, Debug)]
pub struct Shell {
    /// Порт DevTools (по умолчанию 9229).
    #[arg(long, default_value_t = DEFAULT_PORT)]
    port: u16,
    /// Выводить JSON как есть (без форматирования).
    #[arg(long, default_value_t = false)]
    json: bool,
}

#[derive(Args, Debug)]
pub struct FindArgs {
    /// Порт DevTools (по умолчанию 9229).
    #[arg(long, default_value_t = DEFAULT_PORT)]
    port: u16,
    /// Выдавать JSON как есть.
    #[arg(long, default_value_t = false)]
    json: bool,
    /// Фильтр по тегу.
    #[arg(long)]
    tag: Option<String>,
    /// Фильтр по точному тексту.
    #[arg(long)]
    text: Option<String>,
    /// Фильтр по атрибутам `k=v` (повторяемо).
    #[arg(long, num_args(0..))]
    attr: Vec<String>,
    /// Фильтр по роли (`role="..."` или семантическая роль a11y).
    #[arg(long)]
    role: Option<String>,
    /// Точный ключ узла.
    #[arg(long)]
    key: Option<String>,
    /// Ограничить поиск поддеревом узла с ключом (включая сам узел).
    #[arg(long)]
    within: Option<String>,
}

#[derive(Args, Debug)]
pub struct FocusArgs {
    /// Порт DevTools (по умолчанию 9229).
    #[arg(long, default_value_t = DEFAULT_PORT)]
    port: u16,
    /// Выдавать JSON как есть.
    #[arg(long, default_value_t = false)]
    json: bool,
    /// Идентификатор окна (из `devtools windows`).
    id: u32,
}

#[derive(Args, Debug)]
pub struct SelectArgs {
    /// Порт DevTools (по умолчанию 9229).
    #[arg(long, default_value_t = DEFAULT_PORT)]
    port: u16,
    /// Выдавать JSON как есть.
    #[arg(long, default_value_t = false)]
    json: bool,
    /// Ключ узла `<select>`.
    #[arg(long, required = true)]
    key: String,
    /// Значение опции (`SelectOption.value`; может содержать пробелы).
    #[arg(long, required = true)]
    value: String,
}

#[derive(Args, Debug)]
pub struct SetStateArgs {
    /// Порт DevTools (по умолчанию 9229).
    #[arg(long, default_value_t = DEFAULT_PORT)]
    port: u16,
    /// Выдавать JSON как есть.
    #[arg(long, default_value_t = false)]
    json: bool,
    /// Имя поля состояния.
    field: String,
    /// Новое значение JSON (`5`, `"text"`, `true`, `{"a":1}`, `[1,2]`).
    #[arg(value_name = "JSON")]
    raw: String,
}

#[derive(Args, Debug)]
pub struct ClickArgs {
    /// Порт DevTools (по умолчанию 9229).
    #[arg(long, default_value_t = DEFAULT_PORT)]
    port: u16,
    /// Выдавать JSON как есть.
    #[arg(long, default_value_t = false)]
    json: bool,
    /// Ключ узла (стабильный путь от корня VDOM).
    #[arg(long, required = true)]
    key: String,
}

#[derive(Args, Debug)]
pub struct TypeArgs {
    /// Порт DevTools (по умолчанию 9229).
    #[arg(long, default_value_t = DEFAULT_PORT)]
    port: u16,
    /// Выдавать JSON как есть.
    #[arg(long, default_value_t = false)]
    json: bool,
    /// Ключ текстового поля.
    #[arg(long, required = true)]
    key: String,
    /// Текст для ввода.
    #[arg(required = true)]
    text: Vec<String>,
}

#[derive(Args, Debug)]
#[command(group(
    clap::ArgGroup::new("named_key")
        .required(true)
        .multiple(false)
        .args(["named", "named_flag"])
))]
pub struct KeyArgs {
    /// Порт DevTools (по умолчанию 9229).
    #[arg(long, default_value_t = DEFAULT_PORT)]
    port: u16,
    /// Выдавать JSON как есть.
    #[arg(long, default_value_t = false)]
    json: bool,
    /// Ключ фокусного узла.
    #[arg(long, required = true)]
    key: String,
    /// Именованная клавиша (позиционно: `… key --key k Enter`) или флагом
    /// `--named <name>` — оба варианта поддерживаются.
    #[arg(value_enum, ignore_case = true)]
    named: Option<NamedKey>,
    /// Именованная клавиша флагом `--named <name>` (синоним позиционного).
    #[arg(long = "named", value_enum, ignore_case = true)]
    named_flag: Option<NamedKey>,
}

impl KeyArgs {
    /// Выбранное имя клавиши (позиционное или `--named`).
    fn named_key(&self) -> Option<NamedKey> {
        self.named.or(self.named_flag)
    }
}

#[derive(Clone, Copy, ValueEnum, Debug, PartialEq, Eq)]
enum NamedKey {
    Enter,
    Tab,
    Escape,
    Space,
    Backspace,
    Delete,
    #[value(name = "arrow-up", alias = "arrowup")]
    ArrowUp,
    #[value(name = "arrow-down", alias = "arrowdown")]
    ArrowDown,
    #[value(name = "arrow-left", alias = "arrowleft")]
    ArrowLeft,
    #[value(name = "arrow-right", alias = "arrowright")]
    ArrowRight,
    Home,
    End,
}

impl NamedKey {
    /// Точное имя для провода `KEY <key> <Name>`.
    fn as_wire(self) -> &'static str {
        match self {
            Self::Enter => "Enter",
            Self::Tab => "Tab",
            Self::Escape => "Escape",
            Self::Space => "Space",
            Self::Backspace => "Backspace",
            Self::Delete => "Delete",
            Self::ArrowUp => "ArrowUp",
            Self::ArrowDown => "ArrowDown",
            Self::ArrowLeft => "ArrowLeft",
            Self::ArrowRight => "ArrowRight",
            Self::Home => "Home",
            Self::End => "End",
        }
    }
}

#[derive(Args, Debug)]
pub struct ShotArgs {
    /// Порт DevTools (по умолчанию 9229).
    #[arg(long, default_value_t = DEFAULT_PORT)]
    port: u16,
    /// Выдавать JSON как есть.
    #[arg(long, default_value_t = false)]
    json: bool,
    /// Каталог, куда сохранить PNG (иначе — только base64 в stdout).
    #[arg(long)]
    path: Option<PathBuf>,
}

#[derive(Args, Debug)]
pub struct SessionArgs {
    /// Действие: start / stop.
    #[arg(value_enum)]
    action: SessionAction,
}

#[derive(Args, Debug)]
pub struct MoveArgs {
    /// Порт DevTools (по умолчанию 9229).
    #[arg(long, default_value_t = DEFAULT_PORT)]
    port: u16,
    /// Выдавать JSON как есть.
    #[arg(long, default_value_t = false)]
    json: bool,
    /// Ключ узла, к которому применяется событие.
    #[arg(long, required = true)]
    key: String,
}

#[derive(Args, Debug)]
pub struct MouseButtonArgs {
    /// Порт DevTools (по умолчанию 9229).
    #[arg(long, default_value_t = DEFAULT_PORT)]
    port: u16,
    /// Выдавать JSON как есть.
    #[arg(long, default_value_t = false)]
    json: bool,
    /// Ключ узла.
    #[arg(long, required = true)]
    key: String,
    /// Кнопка мыши.
    #[arg(long, value_enum, default_value_t = ButtonArg::Left)]
    button: ButtonArg,
}

#[derive(Args, Debug)]
pub struct WheelArgs {
    /// Порт DevTools (по умолчанию 9229).
    #[arg(long, default_value_t = DEFAULT_PORT)]
    port: u16,
    /// Выдавать JSON как есть.
    #[arg(long, default_value_t = false)]
    json: bool,
    /// Ключ узла, которому отправляется Event::Scroll (или ближайшему
    /// прокручиваемому предку).
    #[arg(long, required = true)]
    key: String,
    /// Горизонтальная дельта в пикселях (по умолчанию 0); положительная — вправо.
    #[arg(long, default_value_t = 0.0_f32)]
    dx: f32,
    /// Вертикальная дельта в пикселях (по умолчанию 0); положительная — вниз.
    #[arg(long, default_value_t = 0.0_f32)]
    dy: f32,
}

#[derive(Clone, Copy, ValueEnum, Debug, PartialEq, Eq)]
enum ButtonArg {
    Left,
    Right,
    Middle,
}

impl ButtonArg {
    /// Строковое имя для протокола DevTools.
    fn as_wire(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Middle => "middle",
        }
    }
}

#[derive(Clone, Copy, ValueEnum, Debug)]
enum SessionAction {
    Start,
    Stop,
}

/// Точка входа подкоманды `light devtools`.
pub fn run(args: DevtoolsArgs) -> anyhow::Result<i32> {
    let cwd = std::env::current_dir()?;
    let window = args.window.map(WindowTarget::new);
    // help не требует сети/приложения и не логируется в session.
    if let DevtoolsCmd::Help(h) = &args.cmd {
        help::print(h.json);
        return Ok(0);
    }
    // wait — цикл опроса через протокол (условие + `--window`).
    if let DevtoolsCmd::Wait(w) = &args.cmd {
        return wait::run(w, window, &cwd);
    }
    if let DevtoolsCmd::Session(s) = &args.cmd {
        // session start/stop не логятся сами (и не требуют запущенного app).
        match s.action {
            SessionAction::Start => {
                let id = light_fw_cli_core::session::start_session(&cwd)?;
                println!("Session started: .light/agent-sessions/{id}");
            }
            SessionAction::Stop => {
                // ТЗ 0.25.0 S1.5 (BUG-11 + BUG-13): останавливаем экземпляр по
                // sidecar (не возвращаем ForeignPort; чужой процесс на 9229 не
                // трогаем). FIX-TZ §1.8: до остановки запоминаем активную
                // сессию (current) **и** `session_id` из sidecar; после
                // остановки (в т.ч. при `Err`) best-effort финализуем все
                // уникальные id и печатаем relative-путь summary с `/`.
                let active_id = light_fw_cli_core::session::active_session_id(&cwd);
                let sidecar_id = light_fw_cli_core::dev::instance::current_sidecar(&cwd)
                    .and_then(|sc| sc.session_id);
                let outcome = light_fw_cli_core::dev::instance::stop(
                    &cwd,
                    light_fw_cli_core::dev::DEVTOOLS_PORT,
                );
                // При ошибке сначала фиксируем её в stderr.
                if let Err(e) = &outcome {
                    eprintln!("light devtools session stop: не удалось остановить instance: {e}");
                }
                // Best-effort финализация всех уникальных id (current + sidecar);
                // `stop` мог уже финализировать sidecar-сессию — финализация
                // идемпотентна.
                let mut ids: Vec<String> = Vec::new();
                if let Some(id) = active_id.clone() {
                    ids.push(id);
                }
                if let Some(id) = sidecar_id.clone()
                    && !ids.contains(&id)
                {
                    ids.push(id);
                }
                for id in &ids {
                    match light_fw_cli_core::session::finalize_session(&cwd, id) {
                        Ok(Some(summary)) => {
                            println!(
                                "Session stopped. Summary: {}",
                                relative_summary_path(&summary, &cwd)
                            );
                        }
                        Ok(None) => {}
                        Err(e) => eprintln!(
                            "light devtools session stop: не удалось финализировать сессию: {e}"
                        ),
                    }
                }
                match outcome {
                    Ok(light_fw_cli_core::dev::StopOutcome::Stopped {
                        supervisor_pid,
                        app_pid,
                    }) => {
                        println!(
                            "light dev instance stopped: supervisor {}, app {}",
                            supervisor_pid
                                .map(|p| p.to_string())
                                .unwrap_or_else(|| "-".to_owned()),
                            app_pid
                                .map(|p| p.to_string())
                                .unwrap_or_else(|| "-".to_owned())
                        );
                    }
                    Ok(light_fw_cli_core::dev::StopOutcome::NoInstance) => {
                        if active_id.is_none() && sidecar_id.is_none() {
                            // Ни сессии, ни экземпляра: прежний контракт.
                            return Err(anyhow::anyhow!("no active session"));
                        }
                    }
                    Err(_) => return Ok(1),
                }
            }
        }
        return Ok(0);
    }

    // Флаг `--json` текущей подкоманды (до `build_request` — на случае
    // `BadArgs` запрос ещё не собран и флаг берём из аргументов).
    let json_flag = json_flag(&args.cmd);
    let (port, json, mut req) = match build_request(&args.cmd) {
        Ok(v) => v,
        Err(e) => {
            if json_flag {
                println!(
                    "{}",
                    light_fw_cli_core::output::error_json(e.code(), &e.to_string())
                );
                return Ok(light_fw_cli_core::output::EXIT_ERROR);
            }
            return Err(anyhow::Error::from(e));
        }
    };
    // `--window <id>` → префикс `@<id> ` в `to_wire` (единый маппинг).
    req.window = window;
    let raw = match send_request(port, &req) {
        Ok(r) => r,
        Err(e) => {
            // Команда пишется в actions.jsonl вместе с ошибкой (например,
            // «Приложение не запущено»), чтобы журнал отражал реальную работу агента.
            log_error(&cwd, &req, &e.to_string())?;
            if json {
                println!(
                    "{}",
                    light_fw_cli_core::output::error_json(e.code(), &e.to_string())
                );
                return Ok(light_fw_cli_core::output::EXIT_ERROR);
            }
            return Err(anyhow::Error::from(e));
        }
    };
    // shot: при --path сохраняем PNG в пользовательский каталог; в активной
    // сессии дополнительно копируем в screenshots/ и логируем в actions.jsonl.
    if req.cmd == "shot" {
        // Баг 3 (ТЗ 0.16.1): проверяем ответ ДО записи в сессию и сохранения
        // PNG. Иначе `session::save_screenshot` упадёт на decode() с «Invalid
        // symbol» (или ошибками вида `SessionError::Decode`) на ответе, который
        // не является изображением (например, `unknown command` устаревшего
        // сервера) — до сообщения ниже просто не дойдёт.
        if !light_fw_cli_core::devtools::is_screenshot_response(&raw) {
            // Логируем фактическую команду (с ошибкой) в actions.jsonl, чтобы
            // журнал отражал реальный ход, и выдаём точное сообщение ТЗ.
            log_action(&cwd, &req, &raw)?;
            if json {
                println!(
                    "{}",
                    light_fw_cli_core::output::error_json(
                        light_fw_cli_core::devtools::BAD_RESPONSE_CODE,
                        &light_fw_cli_core::devtools::shot_error_message(&raw)
                    )
                );
                return Ok(light_fw_cli_core::output::EXIT_ERROR);
            }
            eprintln!("{}", light_fw_cli_core::devtools::shot_error_message(&raw));
            return Ok(1);
        }
        if let Some(rel) = light_fw_cli_core::session::save_screenshot(&cwd, &raw, "shot")? {
            log_shot_with_screenshot(&cwd, &rel, &raw)?;
        } else {
            log_action(&cwd, &req, &raw)?;
        }
        if let Some(path) = &req.save_path {
            // Баг 2 (ТЗ 0.16.1): путь-каталог → автоимя `<ts>.png`;
            // ошибка `os error 5` при существующей папке исключена.
            let p = save_png(&raw, path)?;
            println!("{}", p.display());
        } else {
            // Баг 1 (ТЗ 0.16.1): выводим СЫРОЙ base64 (без префикса
            // `base64:` и без заглушки), чтобы агент мог перенаправить его
            // в файл: `light devtools shot | xargs -I{} base64 -d > out.png`.
            let b64 = raw.strip_prefix("base64:").unwrap_or(&raw);
            print!("{b64}");
            use std::io::Write;
            let _ = std::io::stdout().flush();
        }
        return Ok(0);
    }
    log_action(&cwd, &req, &raw)?;
    match req.cmd.as_str() {
        "windows" => return Ok(finish_windows(&raw, json)),
        "find" => return Ok(finish_find(&raw, json)),
        "focus" => return Ok(finish_focus(&raw, json)),
        "select" => return Ok(finish_select(&raw, json)),
        "set_state" | "set-state" => return Ok(finish_set_state(&raw, json)),
        "click" | "dblclick" | "mouse-down" | "mouse-up" | "move" | "move-leave" | "mouse-move"
        | "key" | "type" | "wheel" => {
            return Ok(finish_action_result(&raw, json));
        }
        _ => {}
    }
    print_result(&raw, json);
    Ok(0)
}

/// Project-relative summary path (same logic as `cmd_dev::relative_summary_path`,
/// duplicated so `devtools` works without the `dev` feature).
fn relative_summary_path(summary: &std::path::Path, project_root: &std::path::Path) -> String {
    let rel = summary.strip_prefix(project_root).unwrap_or(summary);
    let s = rel.to_string_lossy().replace('\\', "/");
    s.strip_prefix("./").unwrap_or(&s).to_string()
}

/// Ошибка команды: JSON в stdout (при `--json`) или текст в stderr; exit 1.
fn emit_error(json: bool, code: &str, message: &str) -> i32 {
    if json {
        println!(
            "{}",
            light_fw_cli_core::output::error_json(code, message.trim())
        );
    } else {
        eprintln!("{}", message.trim());
    }
    light_fw_cli_core::output::EXIT_ERROR
}

/// `windows`: с `--json` — валидный JSON `{"windows":[...]}`; без — читаемые
/// строки `window id=<id> active=<bool> rect=(x, y, WxH)`. Не-JSON ответ
/// сервера (`timeout`/`error`) — ошибка `devtools_bad_response`.
fn finish_windows(raw: &str, json: bool) -> i32 {
    let Ok(value) = serde_json::from_str::<Value>(raw) else {
        return emit_error(json, BAD_RESPONSE_CODE, raw);
    };
    let Some(windows) = value.get("windows").and_then(Value::as_array) else {
        return emit_error(json, BAD_RESPONSE_CODE, raw);
    };
    if json {
        println!("{}", raw.trim());
        return 0;
    }
    if windows.is_empty() {
        println!("no windows");
        return 0;
    }
    for window in windows {
        let id = window.get("id").and_then(Value::as_u64).unwrap_or(0);
        let active = window
            .get("active")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let rect = window.get("rect");
        let num = |key: &str| {
            rect.and_then(|r| r.get(key))
                .and_then(Value::as_f64)
                .unwrap_or(0.0)
        };
        println!(
            "window id={id} active={active} rect=({}, {}, {}x{})",
            num("x"),
            num("y"),
            num("w"),
            num("h")
        );
    }
    0
}

/// `find`: `null`/`not found` → `devtools_not_found`; `unknown window` →
/// `devtools_unknown_window`; valid JSON object → exit 0; anything else
/// (`timeout`, `error: ...`, malformed) → `devtools_bad_response`.
fn finish_find(raw: &str, json: bool) -> i32 {
    let trimmed = raw.trim();
    if trimmed == "null" || trimmed == "not found" {
        return emit_error(json, NOT_FOUND_CODE, "элемент не найден");
    }
    if trimmed.contains("unknown window") {
        return emit_error(json, "devtools_unknown_window", trimmed);
    }
    if let Ok(value) = serde_json::from_str::<Value>(trimmed)
        && value.is_object()
    {
        print_result(raw, json);
        return 0;
    }
    emit_error(json, BAD_RESPONSE_CODE, trimmed)
}

/// `focus <id>`: `ok` → exit 0 (`{"ok":true}` с `--json`); `unknown window`
/// → `devtools_unknown_window`; прочее (`timeout`/`invalid window`) —
/// `devtools_bad_response`.
fn finish_focus(raw: &str, json: bool) -> i32 {
    let trimmed = raw.trim();
    if trimmed == "ok" {
        if json {
            println!("{}", serde_json::json!({ "ok": true }));
        } else {
            println!("ok");
        }
        return 0;
    }
    let code = if trimmed.contains("unknown window") {
        "devtools_unknown_window"
    } else {
        BAD_RESPONSE_CODE
    };
    emit_error(json, code, trimmed)
}

/// `select`: `ok:true` → exit 0; ошибки сервера (`error: ...`, `missing ...`,
/// `timeout`, `unknown window`) → exit 1 `devtools_bad_response`.
fn finish_select(raw: &str, json: bool) -> i32 {
    let trimmed = raw.trim();
    if trimmed == "ok:true" || trimmed == "ok" {
        print_result(raw, json);
        return 0;
    }
    emit_error(json, BAD_RESPONSE_CODE, trimmed)
}

/// `set-state`: `ok:true`/`ok:false` выводятся как есть (exit 0, прежний
/// контракт CLI-ответов); `timeout`/`unknown window`/`error ...` — exit 1.
fn finish_set_state(raw: &str, json: bool) -> i32 {
    let trimmed = raw.trim();
    let is_error =
        trimmed == "timeout" || trimmed.starts_with("error") || trimmed.contains("unknown window");
    if is_error {
        return emit_error(json, BAD_RESPONSE_CODE, trimmed);
    }
    print_result(raw, json);
    0
}

/// Действия по ключу (`click`, `type`, …): `ok:true`/`ok` — exit 0;
/// `ok:false`, `timeout`, `error: …`, `missing …`, `invalid …` — exit 1
/// с кодом `devtools_bad_response` (в `--json` — только машиночитаемая
/// ошибка, без человеческого текста).
fn finish_action_result(raw: &str, json: bool) -> i32 {
    let trimmed = raw.trim();
    if trimmed == "ok:true" || trimmed == "ok" {
        print_result(raw, json);
        return 0;
    }
    let is_failure = trimmed == "ok:false"
        || trimmed == "timeout"
        || trimmed.starts_with("error")
        || trimmed.starts_with("missing")
        || trimmed.starts_with("invalid")
        || trimmed.starts_with("unknown");
    if is_failure {
        return emit_error(json, BAD_RESPONSE_CODE, trimmed);
    }
    print_result(raw, json);
    0
}

/// Флаг `--json` любой подкоманды (для `BadArgs` до сборки запроса).
fn json_flag(cmd: &DevtoolsCmd) -> bool {
    match cmd {
        DevtoolsCmd::Tree(s)
        | DevtoolsCmd::Layout(s)
        | DevtoolsCmd::State(s)
        | DevtoolsCmd::Windows(s) => s.json,
        DevtoolsCmd::Find(f) => f.json,
        DevtoolsCmd::Click(c) => c.json,
        DevtoolsCmd::Type(t) => t.json,
        DevtoolsCmd::Key(k) => k.json,
        DevtoolsCmd::Shot(s) => s.json,
        DevtoolsCmd::Move(m)
        | DevtoolsCmd::MoveLeave(m)
        | DevtoolsCmd::Dblclick(m)
        | DevtoolsCmd::MouseMove(m) => m.json,
        DevtoolsCmd::MouseDown(m) | DevtoolsCmd::MouseUp(m) => m.json,
        DevtoolsCmd::Wheel(w) => w.json,
        DevtoolsCmd::Focus(f) => f.json,
        DevtoolsCmd::Select(s) => s.json,
        DevtoolsCmd::SetState(s) => s.json,
        DevtoolsCmd::Wait(w) => w.json,
        DevtoolsCmd::Help(h) => h.json,
        DevtoolsCmd::Session(_) => false,
    }
}

fn build_request(
    cmd: &DevtoolsCmd,
) -> std::result::Result<(u16, bool, DevtoolsRequest), DevtoolsError> {
    Ok(match cmd {
        DevtoolsCmd::Tree(s) => (s.port, s.json, simple("tree")),
        DevtoolsCmd::Layout(s) => (s.port, s.json, simple("layout")),
        // CLI `state` → серверная команда SNAPSHOT (глобальный снимок JSON).
        DevtoolsCmd::State(s) => (
            s.port,
            s.json,
            DevtoolsRequest {
                cmd: "state".into(),
                body: None,
                save_path: None,
                json: s.json,
                window: None,
            },
        ),
        DevtoolsCmd::Find(f) => {
            let mut obj = serde_json::Map::new();
            if let Some(t) = &f.tag {
                obj.insert("tag".into(), Value::String(t.clone()));
            }
            if let Some(t) = &f.text {
                obj.insert("text".into(), Value::String(t.clone()));
            }
            if !f.attr.is_empty() {
                let mut attrs = serde_json::Map::new();
                for a in &f.attr {
                    let (k, v) = parse_attr(a)?;
                    attrs.insert(k, Value::String(v));
                }
                obj.insert("attr".into(), Value::Object(attrs));
            }
            if let Some(role) = &f.role {
                obj.insert("role".into(), Value::String(role.clone()));
            }
            if let Some(key) = &f.key {
                obj.insert("key".into(), Value::String(key.clone()));
            }
            if let Some(within) = &f.within {
                obj.insert("within".into(), Value::String(within.clone()));
            }
            (
                f.port,
                f.json,
                DevtoolsRequest {
                    cmd: "find".into(),
                    body: Some(Value::Object(obj).to_string()),
                    save_path: None,
                    json: f.json,
                    window: None,
                },
            )
        }
        DevtoolsCmd::Click(c) => (
            c.port,
            c.json,
            DevtoolsRequest {
                cmd: "click".into(),
                // Протокол: `CLICK <key>` — тело содержит только ключ узла
                // (авто-позиционный `.0.1` или явный `key="..."`).
                body: Some(c.key.clone()),
                save_path: None,
                json: c.json,
                window: None,
            },
        ),
        DevtoolsCmd::Type(t) => {
            let text = t.text.join(" ");
            (
                t.port,
                t.json,
                DevtoolsRequest {
                    cmd: "type".into(),
                    body: Some(format!("{} {text}", t.key)),
                    save_path: None,
                    json: t.json,
                    window: None,
                },
            )
        }
        DevtoolsCmd::Key(k) => {
            let named = k
                .named_key()
                .ok_or_else(|| DevtoolsError::BadArgs("missing named key".to_owned()))?;
            let name = named.as_wire();
            (
                k.port,
                k.json,
                DevtoolsRequest {
                    cmd: "key".into(),
                    body: Some(format!("{} {name}", k.key)),
                    save_path: None,
                    json: k.json,
                    window: None,
                },
            )
        }
        DevtoolsCmd::Shot(s) => (
            s.port,
            s.json,
            DevtoolsRequest {
                cmd: "shot".into(),
                body: None,
                save_path: s.path.clone(),
                json: s.json,
                window: None,
            },
        ),
        DevtoolsCmd::Move(m) => (
            m.port,
            m.json,
            DevtoolsRequest {
                cmd: "move".into(),
                body: Some(m.key.clone()),
                save_path: None,
                json: m.json,
                window: None,
            },
        ),
        DevtoolsCmd::MoveLeave(m) => (
            m.port,
            m.json,
            DevtoolsRequest {
                cmd: "move-leave".into(),
                body: Some(m.key.clone()),
                save_path: None,
                json: m.json,
                window: None,
            },
        ),
        DevtoolsCmd::Dblclick(m) => (
            m.port,
            m.json,
            DevtoolsRequest {
                cmd: "dblclick".into(),
                body: Some(m.key.clone()),
                save_path: None,
                json: m.json,
                window: None,
            },
        ),
        DevtoolsCmd::MouseDown(m) => (
            m.port,
            m.json,
            DevtoolsRequest {
                cmd: "mouse-down".into(),
                body: Some(format!("{} {}", m.key, m.button.as_wire())),
                save_path: None,
                json: m.json,
                window: None,
            },
        ),
        DevtoolsCmd::MouseUp(m) => (
            m.port,
            m.json,
            DevtoolsRequest {
                cmd: "mouse-up".into(),
                body: Some(format!("{} {}", m.key, m.button.as_wire())),
                save_path: None,
                json: m.json,
                window: None,
            },
        ),
        DevtoolsCmd::MouseMove(m) => (
            m.port,
            m.json,
            DevtoolsRequest {
                cmd: "mouse-move".into(),
                body: Some(m.key.clone()),
                save_path: None,
                json: m.json,
                window: None,
            },
        ),
        DevtoolsCmd::Wheel(w) => (
            w.port,
            w.json,
            DevtoolsRequest {
                cmd: "wheel".into(),
                // Протокол: `WHEEL <key> <dx> <dy>` — тело содержит ключ узла
                // и дельты в пикселях (dx — горизонтально, dy — вертикально;
                // положительные дельты скроллит вправо/вниз).
                body: Some(format!("{} {} {}", w.key, w.dx, w.dy)),
                save_path: None,
                json: w.json,
                window: None,
            },
        ),
        DevtoolsCmd::Windows(s) => (s.port, s.json, simple("windows")),
        DevtoolsCmd::Focus(f) => (
            f.port,
            f.json,
            DevtoolsRequest {
                cmd: "focus".into(),
                body: Some(f.id.to_string()),
                save_path: None,
                json: f.json,
                window: None,
            },
        ),
        DevtoolsCmd::Select(s) => (
            s.port,
            s.json,
            DevtoolsRequest {
                cmd: "select".into(),
                // Протокол: `SELECT <key> <value>` — значение может содержать
                // пробелы (сервер делит по первому пробелу).
                body: Some(format!("{} {}", s.key, s.value)),
                save_path: None,
                json: s.json,
                window: None,
            },
        ),
        DevtoolsCmd::SetState(s) => {
            let raw = s.raw.trim();
            // Невалидный JSON — ошибка аргументов до сетевого подключения.
            serde_json::from_str::<Value>(raw)
                .map_err(|e| DevtoolsError::BadArgs(format!("invalid json for set-state: {e}")))?;
            (
                s.port,
                s.json,
                DevtoolsRequest {
                    cmd: "set-state".into(),
                    body: Some(format!("{} {raw}", s.field)),
                    save_path: None,
                    json: s.json,
                    window: None,
                },
            )
        }
        DevtoolsCmd::Wait(_) | DevtoolsCmd::Help(_) => unreachable!("handled earlier"),
        DevtoolsCmd::Session(_) => unreachable!("handled earlier"),
    })
}

fn simple(cmd: &str) -> DevtoolsRequest {
    DevtoolsRequest {
        cmd: cmd.to_owned(),
        body: None,
        save_path: None,
        json: false,
        window: None,
    }
}

fn print_result(raw: &str, json: bool) {
    if json {
        println!("{raw}");
        return;
    }
    // Понятный вывод для человека.
    match raw {
        "ok" | "null" | "timeout" => println!("{raw}"),
        s if s.starts_with("error") => eprintln!("{s}"),
        s => {
            // Пытаемся красиво отформатировать JSON.
            if let Ok(v) = serde_json::from_str::<Value>(s) {
                match serde_json::to_string_pretty(&v) {
                    Ok(p) => println!("{p}"),
                    Err(_) => println!("{s}"),
                }
            } else {
                println!("{s}");
            }
        }
    }
}

pub(super) fn log_action(
    cwd: &std::path::Path,
    req: &DevtoolsRequest,
    raw: &str,
) -> anyhow::Result<()> {
    use light_fw_cli_core::session;
    let Some(_id) = session::active_session_id(cwd) else {
        return Ok(());
    };
    // args: ре-парсим из body (лучшие усилия).
    let args_val = match req.body.as_deref() {
        None => Value::Null,
        Some(b) if req.cmd == "find" => {
            serde_json::from_str::<Value>(b).unwrap_or(Value::String(b.to_owned()))
        }
        Some(b) => Value::String(b.to_owned()),
    };
    // result: для JSON-ответов парсим, иначе строка.
    let result_val = if raw.starts_with("base64:") {
        Value::String("<png>".into())
    } else {
        serde_json::from_str::<Value>(raw).unwrap_or(Value::String(raw.to_owned()))
    };
    session::record_action(cwd, &req.cmd, &args_val, &result_val, None)?;
    Ok(())
}

/// Логгирует `shot`, уже сохранивший PNG в `screenshots/` активной сессии,
/// ссылаясь на относительный путь `rel`.
fn log_shot_with_screenshot(cwd: &std::path::Path, rel: &str, raw: &str) -> anyhow::Result<()> {
    use light_fw_cli_core::session;
    let result_val = Value::String("<png>".into());
    session::record_action(cwd, "shot", &Value::Null, &result_val, Some(rel))?;
    let _ = raw;
    Ok(())
}

/// Логгирует команду с ошибкой (без активного соединения) — журнал отражает
/// и неудачные действия агента. Результат записывается как строка с ошибкой.
fn log_error(cwd: &std::path::Path, req: &DevtoolsRequest, err: &str) -> anyhow::Result<()> {
    use light_fw_cli_core::session;
    let args_val = match req.body.as_deref() {
        None => Value::Null,
        Some(b) if req.cmd == "find" => {
            serde_json::from_str::<Value>(b).unwrap_or(Value::String(b.to_owned()))
        }
        Some(b) => Value::String(b.to_owned()),
    };
    let result_val = Value::String(format!("error: {err}"));
    session::record_action(cwd, &req.cmd, &args_val, &result_val, None)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    /// D5 (PHASE5-03-FIX2): именованные клавиши `key` принимаются в любом
    /// регистре (`Enter`/`enter`, `Tab`/`tab`, `Escape`/`escape`) — как
    /// указано в доках и AGENTS.md.
    #[test]
    fn named_key_is_case_insensitive() {
        for (s, want) in [
            ("Enter", NamedKey::Enter),
            ("enter", NamedKey::Enter),
            ("Escape", NamedKey::Escape),
            ("escape", NamedKey::Escape),
            ("Tab", NamedKey::Tab),
            ("tab", NamedKey::Tab),
            ("space", NamedKey::Space),
            ("Backspace", NamedKey::Backspace),
            ("delete", NamedKey::Delete),
            ("arrow-up", NamedKey::ArrowUp),
            ("ArrowUp", NamedKey::ArrowUp),
            ("arrowdown", NamedKey::ArrowDown),
            ("arrow-left", NamedKey::ArrowLeft),
            ("arrowright", NamedKey::ArrowRight),
            ("home", NamedKey::Home),
            ("end", NamedKey::End),
        ] {
            let cli = crate::Cli::try_parse_from(["light", "devtools", "key", "--key", ".0.1", s])
                .expect(s);
            match cli.command {
                crate::Command::Devtools(a) => match a.cmd {
                    DevtoolsCmd::Key(k) => assert_eq!(k.named_key(), Some(want), "{s}"),
                    _ => panic!("не Key"),
                },
                _ => panic!("не Devtools"),
            }
        }
    }

    /// ТЗ 0.25.0 S2.2: `--named <name>` — эквивалентная флаговая форма,
    /// позиционная (`key --key k Enter`) сохранена для обратной совместимости.
    #[test]
    fn named_key_flag_and_positional_forms_parse() {
        for (args, want) in [
            (
                vec!["light", "devtools", "key", "--key", "k", "--named", "space"],
                NamedKey::Space,
            ),
            (
                vec!["light", "devtools", "key", "--key", "k", "space"],
                NamedKey::Space,
            ),
            (
                vec![
                    "light", "devtools", "key", "--key", "k", "--named", "ArrowUp",
                ],
                NamedKey::ArrowUp,
            ),
        ] {
            let cli = crate::Cli::try_parse_from(&args).expect("parse");
            match cli.command {
                crate::Command::Devtools(a) => match a.cmd {
                    DevtoolsCmd::Key(k) => assert_eq!(k.named_key(), Some(want)),
                    _ => panic!("не Key"),
                },
                _ => panic!("не Devtools"),
            }
        }
        // Без имени клавиши — ошибка clap (exit 2).
        assert!(
            crate::Cli::try_parse_from(["light", "devtools", "key", "--key", "k"]).is_err(),
            "missing named key must fail"
        );
    }

    /// ТЗ 0.25.0 S2.2: имени клавиши на проводе — точное `Name` протокола
    /// (`KEY <key> Space`/`ArrowUp`/…), независимо от spelling в CLI.
    #[test]
    fn named_key_wire_body_uses_protocol_names() {
        for (s, wire) in [
            ("space", "Space"),
            ("arrow-up", "ArrowUp"),
            ("ArrowUp", "ArrowUp"),
            ("arrowdown", "ArrowDown"),
            ("arrowleft", "ArrowLeft"),
            ("arrow-right", "ArrowRight"),
            ("home", "Home"),
            ("end", "End"),
            ("backspace", "Backspace"),
            ("delete", "Delete"),
        ] {
            let cli =
                crate::Cli::try_parse_from(["light", "devtools", "key", "--key", "k", s]).expect(s);
            match cli.command {
                crate::Command::Devtools(a) => {
                    let (_, _, req) = build_request(&a.cmd).expect("build_request");
                    assert_eq!(req.cmd, "key");
                    let expected = format!("k {wire}");
                    assert_eq!(req.body.as_deref(), Some(expected.as_str()));
                }
                _ => panic!("не Devtools"),
            }
        }
    }

    /// ТЗ 0.23.0: `devtools wheel` — тело протокола `WHEEL <key> <dx> <dy>`;
    /// положительные дельты скроллит вправо/вниз.
    #[test]
    fn wheel_request_body_contains_key_and_deltas() {
        let cli = crate::Cli::try_parse_from([
            "light",
            "devtools",
            "wheel",
            "--key",
            "scroll-pane",
            "--dx",
            "80",
            "--dy",
            "240",
        ])
        .expect("wheel cli parse");
        match cli.command {
            crate::Command::Devtools(a) => match a.cmd {
                DevtoolsCmd::Wheel(ref w) => {
                    assert_eq!(w.key, "scroll-pane");
                    assert_eq!(w.dx, 80.0);
                    assert_eq!(w.dy, 240.0);
                    let (port, json, req) = build_request(&a.cmd).expect("build_request");
                    assert_eq!(port, DEFAULT_PORT);
                    assert!(!json);
                    assert_eq!(req.cmd, "wheel");
                    assert_eq!(req.body.as_deref(), Some("scroll-pane 80 240"));
                }
                _ => panic!("не Wheel"),
            },
            _ => panic!("не Devtools"),
        }
    }

    /// ТЗ 0.25.0 S2.3: `--window <id>` принимается до и после подкоманды и
    /// даёт префикс `@<id> ` в проводе (единый `to_wire`).
    #[test]
    fn window_flag_before_and_after_subcommand() {
        for args in [
            vec!["light", "devtools", "--window", "2", "tree"],
            vec!["light", "devtools", "tree", "--window", "2"],
        ] {
            let cli = crate::Cli::try_parse_from(&args).expect("parse");
            match cli.command {
                crate::Command::Devtools(a) => {
                    assert_eq!(a.window, Some(2), "{args:?}");
                    let (_, _, mut req) = build_request(&a.cmd).expect("build_request");
                    req.window = a.window.map(WindowTarget::new);
                    assert_eq!(req.to_wire(), "@2 TREE");
                }
                _ => panic!("не Devtools"),
            }
        }
        // Нечисловой id — clap exit 2 (ошибка разбора).
        assert!(
            crate::Cli::try_parse_from(["light", "devtools", "tree", "--window", "abc"]).is_err()
        );
    }

    /// ТЗ 0.25.0 S2.3: `windows`/`focus`/`select`/`set-state` — паритет
    /// CLI ↔ протокол (`to_wire`).
    #[test]
    fn new_commands_build_requests_and_wire() {
        let cli =
            crate::Cli::try_parse_from(["light", "devtools", "windows", "--json"]).expect("parse");
        match cli.command {
            crate::Command::Devtools(a) => {
                let (_, json, req) = build_request(&a.cmd).expect("windows");
                assert!(json);
                assert_eq!(req.to_wire(), "WINDOWS");
            }
            _ => panic!("не Devtools"),
        }

        let cli = crate::Cli::try_parse_from([
            "light", "devtools", "focus", "4", "--port", "19229", "--json",
        ])
        .expect("parse focus");
        match cli.command {
            crate::Command::Devtools(a) => {
                let (port, json, req) = build_request(&a.cmd).expect("focus");
                assert_eq!(port, 19229);
                assert!(json);
                assert_eq!(req.to_wire(), "FOCUS 4");
            }
            _ => panic!("не Devtools"),
        }
        // Нечисловой id фокуса — clap ошибка (exit 2).
        assert!(crate::Cli::try_parse_from(["light", "devtools", "focus", "abc"]).is_err());

        // select: значение с пробелами сохраняется.
        let cli = crate::Cli::try_parse_from([
            "light", "devtools", "select", "--key", "city", "--value", "new york",
        ])
        .expect("parse select");
        match cli.command {
            crate::Command::Devtools(a) => {
                let (_, _, mut req) = build_request(&a.cmd).expect("select");
                assert_eq!(req.cmd, "select");
                assert_eq!(req.body.as_deref(), Some("city new york"));
                req.window = Some(WindowTarget::new(3));
                assert_eq!(req.to_wire(), "@3 SELECT city new york");
            }
            _ => panic!("не Devtools"),
        }

        // set-state: валидные JSON-значения и пробелы в объекте.
        for raw in ["5", "\"text\"", "true", r#"{"a": 1}"#, "[1, 2]"] {
            let cli = crate::Cli::try_parse_from([
                "light",
                "devtools",
                "set-state",
                "--json",
                "count",
                raw,
            ])
            .expect("parse set-state");
            match cli.command {
                crate::Command::Devtools(a) => {
                    let (_, json, req) = build_request(&a.cmd).expect("set-state");
                    assert!(json);
                    assert_eq!(req.cmd, "set-state");
                    assert_eq!(req.body.as_deref(), Some(format!("count {raw}").as_str()));
                    assert_eq!(req.to_wire(), format!("SET_STATE count {raw}"));
                }
                _ => panic!("не Devtools"),
            }
        }

        // Невалидный JSON — `devtools_bad_args` (до сети).
        let cli =
            crate::Cli::try_parse_from(["light", "devtools", "set-state", "count", "{not json}"])
                .expect("parse set-state bad");
        match cli.command {
            crate::Command::Devtools(a) => {
                let err = build_request(&a.cmd).expect_err("invalid json");
                assert_eq!(err.code(), "devtools_bad_args");
            }
            _ => panic!("не Devtools"),
        }
    }

    /// Действия по ключу: `ok:false`/timeout/error → exit 1, `ok:true` → 0.
    #[test]
    fn action_results_exit_one_on_failure() {
        assert_eq!(finish_action_result("ok:true", false), 0);
        assert_eq!(finish_action_result("ok:false", false), 1);
        assert_eq!(finish_action_result("ok:false", true), 1);
        assert_eq!(finish_action_result("timeout", true), 1);
        assert_eq!(
            finish_action_result("error: key not found or not a text field", true),
            1
        );
        assert_eq!(finish_action_result("missing key", false), 1);
        assert_eq!(finish_action_result("ok", false), 0);
    }

    /// RC2 BUG-2: `finish_find` — `null`/`not found`/серверные ошибки → exit 1,
    /// валидный JSON-объект → 0.
    #[test]
    fn finish_find_exit_codes() {
        assert_eq!(finish_find("null", true), 1);
        assert_eq!(finish_find("not found", false), 1);
        assert_eq!(finish_find(r#"{"key":"root.0","tag":"button"}"#, true), 0);
        assert_eq!(finish_find("timeout", true), 1);
        assert_eq!(finish_find("error: unknown window 2", true), 1);
    }

    /// ТЗ 0.25.0 S2.3: `find` собирает JSON только из заданных полей,
    /// включая `role`/`key`/`within`.
    #[test]
    fn find_request_includes_role_key_within() {
        let cli = crate::Cli::try_parse_from([
            "light", "devtools", "find", "--role", "button", "--key", ".0.1", "--within", "root",
            "--tag", "button", "--json",
        ])
        .expect("parse find");
        match cli.command {
            crate::Command::Devtools(a) => {
                let (_, _, mut req) = build_request(&a.cmd).expect("find");
                let body: Value =
                    serde_json::from_str(req.body.as_deref().expect("body")).expect("json body");
                assert_eq!(body["role"], "button");
                assert_eq!(body["key"], ".0.1");
                assert_eq!(body["within"], "root");
                assert_eq!(body["tag"], "button");
                assert!(body.get("text").is_none(), "незаданные поля не шлются");
                assert!(body.get("attr").is_none());
                req.window = Some(WindowTarget::new(2));
                assert_eq!(
                    req.to_wire(),
                    r#"@2 FIND {"key":".0.1","role":"button","tag":"button","within":"root"}"#
                );
            }
            _ => panic!("не Devtools"),
        }
    }

    /// ТЗ 0.25.0 S2.3: справка/help не требует сети; `--json` — валидный JSON.
    #[test]
    fn help_args_parse_json_and_window_flag() {
        let cli = crate::Cli::try_parse_from(["light", "devtools", "help", "--json"])
            .expect("parse help");
        match cli.command {
            crate::Command::Devtools(a) => match a.cmd {
                DevtoolsCmd::Help(h) => assert!(h.json),
                _ => panic!("не Help"),
            },
            _ => panic!("не Devtools"),
        }
        // Глобальный --window принимается и для help (игнорируется).
        assert!(crate::Cli::try_parse_from(["light", "devtools", "help", "--window", "2"]).is_ok());
    }
}
