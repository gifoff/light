use std::collections::VecDeque;
use std::sync::{Arc, Mutex, OnceLock};
#[cfg(all(feature = "async-runtime", feature = "window"))]
use winit::event_loop::EventLoopProxy;

use super::{DevToolsCommand, DevToolsMetrics};
use light_vdom::component::Component;

mod builder;
pub use builder::SnapshotBuilder;

/// Глобальное хранение последнего JSON-снимка: обновляется из UI-потока при
/// каждой перерисовке, читается TCP-сервером на отдельном потоке.
static LATEST_SNAPSHOT: OnceLock<Arc<Mutex<Option<String>>>> = OnceLock::new();

/// Возвращает (и при необходимости создаёт) глобальное хранилище снимка.
fn latest_snapshot_slot() -> &'static Arc<Mutex<Option<String>>> {
    LATEST_SNAPSHOT.get_or_init(|| Arc::new(Mutex::new(None)))
}

/// Сохраняет последнюю JSON-строку снимка.
///
/// Вызывается из UI-потока (обработчик перерисовки) после каждого кадра.
/// Если `LATEST_SNAPSHOT` ещё не было создано, создаётся автоматически.
pub fn update_latest_snapshot(json: String) {
    let slot = latest_snapshot_slot();
    if let Ok(mut guard) = slot.lock() {
        *guard = Some(json);
    }
}

/// Читает последний JSON-снимок для TCP-сервера.
///
/// Возвращает клон строки или `None`, если снимок ещё не был захвачен.
/// Безопасно вызывать из любого потока.
#[doc(hidden)]
pub(crate) fn read_latest_snapshot() -> Option<String> {
    let slot = latest_snapshot_slot();
    slot.lock().ok()?.clone()
}

/// Только для тестов: сбрасывает глобальный снимок, имитируя состояние «приложение
/// ещё не отрисовало кадр».
#[cfg(test)]
pub(crate) fn clear_latest_snapshot_for_test() {
    let slot = latest_snapshot_slot();
    if let Ok(mut guard) = slot.lock() {
        *guard = None;
    }
}

// ─── Канал управления: TCP → UI ──────────────────────────────────────────────

/// Глобальная очередь команд управления DevTools. TCP-сервер пушит команды,
/// UI-поток дренирует их при перерисовке. `Mutex` защищает от гонок;
/// критическая секция короткая (push/try_pop), contention не проблема для
/// dev-инструмента.
static COMMAND_QUEUE: OnceLock<Arc<Mutex<VecDeque<DevToolsCommand>>>> = OnceLock::new();

/// Возвращает (и при необходимости создаёт) глобальную очередь команд.
fn command_queue() -> &'static Arc<Mutex<VecDeque<DevToolsCommand>>> {
    COMMAND_QUEUE.get_or_init(|| Arc::new(Mutex::new(VecDeque::new())))
}

/// Отправляет команду управления в очередь для UI-потока.
///
/// Вызывается из TCP-сервера. Если прокси цикла событий уже установлен
/// (`async-runtime` + `window`), команда доставляется напрямую через
/// [`EventLoopProxy`] — это будит спящий цикл, и клик обрабатывается сразу,
/// не дожидаясь перерисовки. В противном случае (прокси нет, например в
/// тестах) команда кладётся в глобальную очередь [`COMMAND_QUEUE`].
#[doc(hidden)]
pub(crate) fn send_command(cmd: DevToolsCommand) {
    #[cfg(all(feature = "async-runtime", feature = "window"))]
    if let Some(proxy) = super::DEVTOOLS_PROXY.get() {
        let _ = proxy.send_event(crate::async_runtime::UserEvent::DevTools(cmd));
        return;
    }
    let queue = command_queue();
    if let Ok(mut guard) = queue.lock() {
        guard.push_back(cmd);
    }
}

/// Устанавливает прокси цикла событий для доставки команд DevTools.
///
/// Вызывается один раз в [`crate::window::run_with_backend`]; повторные установки
/// игнорируются (вторая установка просто не выполняется). Нужен, чтобы клики
/// от инспектора обрабатывались сразу, а не при следующей перерисовке окна.
#[doc(hidden)]
#[cfg(all(feature = "async-runtime", feature = "window"))]
pub(crate) fn install_proxy(proxy: &EventLoopProxy<crate::async_runtime::UserEvent>) {
    let _ = super::DEVTOOLS_PROXY.set(proxy.clone());
}

/// Извлекает все накопленные команды из очереди.
///
/// Вызывается из UI-потока при перерисовке. Команды обрабатываются
/// синхронно, до отрисовки следующего кадра.
///
/// `dead_code` допускается: с прокси цикла событий (`async-runtime` +
/// `window`) команды доставляются сразу и не накапливаются в очереди, но
/// без прокси (например, в тестах TCP-сервера) `send_command` кладёт их сюда —
/// это единственное место, где очередь вообще читается.
#[doc(hidden)]
#[allow(dead_code)]
pub(crate) fn drain_commands() -> Vec<DevToolsCommand> {
    let queue = command_queue();
    let mut cmds = Vec::new();
    if let Ok(mut guard) = queue.lock() {
        while let Some(cmd) = guard.pop_front() {
            cmds.push(cmd);
        }
    }
    cmds
}

/// Версия схемы снимка DevTools (0.25.0 S2.2).
pub const SNAPSHOT_SCHEMA_VERSION: u32 = 1;

/// Прямоугольник в физических пикселях (как layout-ректы).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RectJson {
    /// Левый край.
    pub x: f32,
    /// Верхний край.
    pub y: f32,
    /// Ширина.
    pub w: f32,
    /// Высота.
    pub h: f32,
}

/// Описание окна приложения для снимка DevTools.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WindowInfo {
    /// Токен окна (`WindowToken` как `u32`).
    pub id: u32,
    /// Является ли окно активным (`active_window()`).
    pub active: bool,
    /// Клиентская область окна в физических пикселях (`x=0, y=0`).
    pub rect: RectJson,
}

/// Состояние доступности для снимка DevTools.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct A11ySnapshot {
    /// Текущий ключ фокуса окна (`a11y_focus.or(focused)`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focused: Option<String>,
    /// Журнал последних объявлений (кольцо, до 32).
    #[serde(default)]
    pub announcements: Vec<crate::a11y::AnnouncementEntry>,
    /// Журнал последних смен фокуса (кольцо, до 32).
    #[serde(default)]
    pub focus_log: Vec<crate::a11y::FocusEntry>,
}

impl A11ySnapshot {
    /// Собирает журнал объявлений/фокуса и текущий фокус окна.
    pub fn from_journals(focused: Option<String>) -> Self {
        Self {
            focused,
            announcements: crate::a11y::announcements_journal(),
            focus_log: crate::a11y::focus_log_journal(),
        }
    }
}

/// Эффективное значение `<progress>`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ProgressValue {
    /// Ключ узла `Custom("progress")`.
    pub key: String,
    /// Ширина заполнения в процентах (`0..=100`).
    pub percent: f32,
}

/// Эффективное значение `<tooltip>`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TooltipValue {
    /// Ключ узла `Custom("tooltip")`.
    pub key: String,
    /// Текст дочернего узла `tooltip-text`.
    pub text: String,
}

/// Эффективное значение toast в `<toast-container>`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ToastValue {
    /// Ключ дочернего узла toast (`"toast"`).
    pub key: String,
    /// Текст toast.
    pub text: String,
}

/// Эффективные значения виджетов из отрендеренного и пропатченного дерева.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WidgetsSnapshot {
    /// Полосы прогресса.
    #[serde(default)]
    pub progress: Vec<ProgressValue>,
    /// Тултипы.
    #[serde(default)]
    pub tooltips: Vec<TooltipValue>,
    /// Toast'ы в порядке сверху вниз.
    #[serde(default)]
    pub toasts: Vec<ToastValue>,
}

impl WidgetsSnapshot {
    /// Сканирует дерево и собирает эффективные значения `progress`/`tooltip`/`toast`.
    pub fn from_tree(tree: &light_vdom::VElement) -> Self {
        use light_vdom::{NodeKind, Size};
        let mut widgets = Self::default();
        for el in tree.descendants() {
            let NodeKind::Custom(tag) = &el.kind else {
                continue;
            };
            match *tag {
                "progress" => {
                    let percent = el
                        .children
                        .iter()
                        .find(|child| child.key == "progress-fill")
                        .and_then(|child| match child.style.width {
                            Size::Percent(p) => Some(p),
                            _ => None,
                        })
                        .unwrap_or(0.0)
                        .clamp(0.0, 100.0);
                    widgets.progress.push(ProgressValue {
                        key: el.key.to_owned(),
                        percent,
                    });
                }
                "tooltip" => {
                    let text = el
                        .children
                        .iter()
                        .find(|child| child.key == "tooltip-text")
                        .and_then(|child| child.content())
                        .unwrap_or_default()
                        .to_owned();
                    widgets.tooltips.push(TooltipValue {
                        key: el.key.to_owned(),
                        text,
                    });
                }
                "toast-container" => {
                    for child in &el.children {
                        if child.key == "toast"
                            && let NodeKind::Text { content } = &child.kind
                        {
                            widgets.toasts.push(ToastValue {
                                key: child.key.to_owned(),
                                text: content.clone(),
                            });
                        }
                    }
                }
                _ => {}
            }
        }
        widgets
    }
}

/// Снимок состояния интерфейса в формате JSON.
///
/// Передаётся инструментам разработки по WebSocket (задача 0.13-B) или
/// читается из памяти: содержит виртуальное дерево отрисовки, значения
/// реактивных свойств компонента и (опционально) раскладку.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DevToolsSnapshot {
    /// Токен окна, которому принадлежит снимок.
    pub window_token: u32,
    /// Виртуальное дерево ([`light_vdom::VElement`]) в JSON-представлении.
    pub vdom: serde_json::Value,
    /// Значения реактивных свойств компонента (результат [`Component::inspect_state`]).
    pub state: serde_json::Value,
    /// Данные раскладки, если они доступны.
    pub layout: Option<serde_json::Value>,
    /// Метрики производительности (FPS, frame, diff, layout, click) —
    /// [`Option`]: при сериализации отсутствует, пока метрики не записаны;
    /// при разборе старых снимков (0.22.x, без поля) — `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metrics: Option<DevToolsMetrics>,
    /// Версия схемы снимка; старые JSON без поля разбираются как `0`.
    #[serde(default)]
    pub schema_version: u32,
    /// Все окна приложения; при сборке без окна — пуст (не сериализуется).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub windows: Vec<WindowInfo>,
    /// Состояние доступности (фокус + журналы).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub a11y: Option<A11ySnapshot>,
    /// Эффективные значения виджетов.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub widgets: Option<WidgetsSnapshot>,
}

/// Компонент, состояние которого можно инспектировать в DevTools.
///
/// Реализуется автоматически для любого [`Component`] (через blanket impl);
/// конкретные значения реактивных свойств предоставляет реализация
/// [`Component::inspect_state`], генерируемая макросом `#[template]` (фича
/// `devtools`): каждое поле появляется под своим именем со значением геттера.
/// Поля с неподдерживаемым типом отображаются как `null`.
pub trait DevToolsInspect: Component {
    /// Снимок реактивных свойств компонента в формате JSON.
    fn inspect_state(&self) -> serde_json::Value;
}

// Blanket impl: любое `Component` уже имеет `inspect_state` (дефолтный
// возвращает `null`; `#[template]` его переопределяет при включённой фиче).
impl<T: Component + ?Sized> DevToolsInspect for T {
    fn inspect_state(&self) -> serde_json::Value {
        <Self as Component>::inspect_state(self)
    }
}

/// Сериализует одно реактивное свойство для снимка состояния.
///
/// Присутствующие поля сериализуются в соответствующее JSON-значение,
/// отсутствующие (`Option::None`) — как `null`. Используется сгенерированным
/// макросом `#[template]` для каждого поля через геттер; требует
/// `serde::Serialize` у типа значения. Поля, чей тип не сериализуем, не
/// попадают сюда — для них макрос сразу пишет `null` (см. `template.rs`).
pub fn inspect_field<T: serde::Serialize + ?Sized>(value: &T) -> serde_json::Value {
    serde_json::to_value(value).unwrap_or(serde_json::Value::Null)
}

/// Снимает текущее состояние компонента: VDOM и реактивные свойства.
///
/// `token` — идентификатор окна, которому принадлежит снимок
/// (используется в DevTools для адресации). Раскладка пока не включается
/// (`layout = None`); метрики (`metrics = None`) подмешиваются в JSON
/// при ответе на команду `SNAPSHOT` ([`snapshot_json_with_metrics`]).
pub fn capture_snapshot(token: u32, component: &dyn Component) -> DevToolsSnapshot {
    SnapshotBuilder::from_component(token, component).build()
}

/// Подмешивает метрики производительности в JSON-снимок.
///
/// Разбирает `raw` в [`DevToolsSnapshot`], заполняет поле `metrics` и
/// сериализует обратно. Если `raw` — `null`, невалидный JSON или serde не
/// смог разобрать его (например, старый снимок без обязательных полей) —
/// возвращает исходную строку как есть (passthrough), чтобы ответ сервера
/// не ломался.
#[doc(hidden)]
pub(crate) fn snapshot_json_with_metrics(raw: &str, metrics: DevToolsMetrics) -> String {
    let mut snapshot: DevToolsSnapshot = match serde_json::from_str(raw) {
        Ok(snapshot) => snapshot,
        Err(_) => return raw.to_owned(),
    };
    snapshot.metrics = Some(metrics);
    serde_json::to_string(&snapshot).unwrap_or_else(|_| raw.to_owned())
}

/// Путь файла состояния относительно рабочей директории приложения.
///
/// Приложение (запущенное `light dev` или `cargo run`) работает из корня
/// проекта, поэтому относительный путь `.light/state.json` указывает на каталог
/// проекта; при необходимости можно переопределить переменной окружения
/// `LIGHT_STATE_FILE` (например, в тестах — на временный файл).
pub const STATE_FILE: &str = ".light/state.json";

/// Возвращает фактический путь файла состояния.
///
/// Если переменная окружения `LIGHT_STATE_FILE` задана и непуста — её значение,
/// иначе [`STATE_FILE`] (относительно текущей рабочей директории).
pub fn state_file_path() -> std::path::PathBuf {
    std::env::var_os("LIGHT_STATE_FILE")
        .map(std::path::PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::PathBuf::from(STATE_FILE))
}

/// Сохраняет JSON-объект состояния компонента в файл [`state_file_path`].
///
/// Создаёт родительский каталог (`.light/`), если его ещё нет. Ошибки записи
/// не являются критическими для UI: они логируются в stderr, а функция
/// возвращает `Result`, чтобы вызывающая сторона могла отреагировать
/// (например, сообщить инспектору через `SET_STATE`/`SAVE_STATE`).
///
/// Вызывается из UI-потока: при закрытии окна и по команде `SAVE_STATE`
/// из DevTools.
pub fn save_state_file(state: &serde_json::Value) -> std::io::Result<()> {
    let path = state_file_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(state).map_err(std::io::Error::other)?;
    std::fs::write(&path, json)?;
    Ok(())
}

/// Читает ранее сохранённое состояние компонента из [`state_file_path`].
///
/// Возвращает `Ok(Some(value))`, если файл существует и успешно разобран в
/// JSON-объект; `Ok(None)` — если файла нет (нормальный первый запуск);
/// `Err(..)` — при ошибке чтения или разбора (файл повреждён). Повреждённый
/// файл не блокирует запуск: вызывающая сторона логирует ошибку и продолжает
/// с чистым состоянием.
pub fn load_state_file() -> Result<Option<serde_json::Value>, std::io::Error> {
    let path = state_file_path();
    if !path.exists() {
        return Ok(None);
    }
    let raw = std::fs::read_to_string(&path)?;
    let value: serde_json::Value = serde_json::from_str(&raw).map_err(|e| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("не удалось разобрать {}: {e}", path.display()),
        )
    })?;
    Ok(Some(value))
}

// ─── ТЗ 0.16.0: агентовые инструменты (TREE / LAYOUT / FIND / SHOT) ─────────

/// ТЗ 0.16.0: сериализует RGBA8-буфер в PNG и кодирует его в base64.
///
/// Возвращает строку `base64:<data>` (без `\n` — сервер добавит сам).
/// Используется командой `SHOT\n`.
#[cfg(feature = "devtools")]
pub fn encode_screenshot(buf: &[u8], width: u32, height: u32) -> String {
    use base64::Engine;
    let mut png_data = Vec::new();
    let mut encoder = png::Encoder::new(&mut png_data, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .expect("png header")
        .write_image_data(buf)
        .expect("png write");
    let b64 = base64::engine::general_purpose::STANDARD.encode(&png_data);
    format!("base64:{b64}")
}

#[cfg(test)]
mod tests;
