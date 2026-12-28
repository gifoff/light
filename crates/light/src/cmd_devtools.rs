//! ТЗ 0.16.0: подкоманда `light devtools` — агентное управление DevTools по TCP.
//!
//! Каждый подподкоманда отправляет одну команду на `127.0.0.1:<port>` (по
//! умолчанию 9229) и печатает ответ. При активной сессии (`session start`)
//! все команды логируются в `.light/agent-sessions/<id>/actions.jsonl`, а
//! скриншоты сохраняются в `screenshots/`.

use std::path::PathBuf;

use clap::{Args, Subcommand, ValueEnum};
use light_fw_cli_core::devtools::{
    DEFAULT_PORT, DevtoolsError, DevtoolsRequest, parse_attr, save_png, send_request,
};
use serde_json::Value;

/// Аргументы подкоманды `devtools`.
#[derive(Args, Debug)]
pub struct DevtoolsArgs {
    #[command(subcommand)]
    pub cmd: DevtoolsCmd,
}

/// Подкоманды `light devtools`.
#[derive(Subcommand, Debug)]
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
                                crate::cmd_dev::relative_summary_path(&summary, &cwd)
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
    let json_flag = matches!(&args.cmd, DevtoolsCmd::Find(f) if f.json);
    let (port, json, req) = match build_request(&args.cmd) {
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
    print_result(&raw, json);
    Ok(0)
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
            (
                f.port,
                f.json,
                DevtoolsRequest {
                    cmd: "find".into(),
                    body: Some(Value::Object(obj).to_string()),
                    save_path: None,
                    json: f.json,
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
            },
        ),
        DevtoolsCmd::Session(_) => unreachable!("handled earlier"),
    })
}

fn simple(cmd: &str) -> DevtoolsRequest {
    DevtoolsRequest {
        cmd: cmd.to_owned(),
        body: None,
        save_path: None,
        json: false,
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

fn log_action(cwd: &std::path::Path, req: &DevtoolsRequest, raw: &str) -> anyhow::Result<()> {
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
}
