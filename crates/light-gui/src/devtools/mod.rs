//! Инспекция состояния приложения: JSON-снимок дерева, реактивных свойств
//! и (в перспективе) раскладки для инструментов разработки (DevTools).
//!
//! При включённой фиче `devtools`:
//! * [`capture_snapshot`] строит снимок текущего состояния компонента;
//! * [`update_latest_snapshot`] / [`read_latest_snapshot`] передают последний
//!   снимок (как JSON-строку) из UI-потока в TCP-сервер;
//! * [`send_command`] / [`drain_commands`] — канал управления: TCP-сервер
//!   отправляет команды (`Click`, `SetState`) в UI-поток, где они
//!   применяются к компоненту;
//! * модуль [`server`] — TCP-сервер на `127.0.0.1`, который отдаёт
//!   последний снимок по команде `SNAPSHOT\n` и принимает управляющие
//!   команды (`CLICK`, `SET_STATE`, `PING`).

use std::sync::OnceLock;
#[cfg(all(feature = "async-runtime", feature = "window"))]
use winit::event_loop::EventLoopProxy;

/// Прокси цикла событий для доставки команд DevTools в UI-поток.
///
/// Устанавливается один раз в [`crate::window::run_with_backend`] (при включённых
/// `async-runtime` и `window`). Пока он не установлен — команды уходят в
/// глобальную очередь [`COMMAND_QUEUE`], которую UI дренирует при перерисовке
/// (режим «без прокси» нужен для тестов TCP-сервера без запущенного цикла).
#[cfg(all(feature = "async-runtime", feature = "window"))]
static DEVTOOLS_PROXY: OnceLock<EventLoopProxy<crate::async_runtime::UserEvent>> = OnceLock::new();

/// Идентификатор окна-цели DevTools (Value Object, ТЗ 0.25.0 S2.3).
///
/// Соответствует префиксу `@<id> ` в протоколе и флагу `--window <id>` в CLI.
/// В `App::tokens` конвертируется в [`light_vdom::window_backend::WindowToken`]
/// в одном месте ([`WindowTarget::token`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowTarget(pub u32);

impl WindowTarget {
    /// Токен окна (`WindowToken`) для резолва через `App::tokens`.
    pub(crate) fn token(self) -> light_vdom::window_backend::WindowToken {
        self.0 as light_vdom::window_backend::WindowToken
    }
}

/// Команда управления, отправляемая из TCP-сервера в UI-поток.
#[derive(Debug)]
pub enum DevToolsCommand {
    /// Обёртка адресации окна (Decorator, ТЗ 0.25.0 S2.3): `@<id> <inner>`
    /// выполняется в окне с токеном `target` без fallback на активное окно.
    Targeted {
        /// Окно-цель из префикса `@<id>`.
        target: WindowTarget,
        /// Исходная команда.
        inner: Box<DevToolsCommand>,
    },
    /// ТЗ 0.25.0 S2.3: список окон приложения (`WINDOWS`) в формате снимка:
    /// `{"windows":[{"id","active","rect"}]}`.
    Windows {
        /// Канал возврата: JSON-строка.
        response_tx: std::sync::mpsc::Sender<Option<String>>,
    },
    /// ТЗ 0.25.0 S2.3: сделать окно с токеном `target` активным (`FOCUS`).
    Focus {
        /// Окно-цель (должно существовать в `App::tokens`).
        target: WindowTarget,
        /// Канал возврата: `true` — окно найдено и активировано.
        response_tx: std::sync::mpsc::Sender<bool>,
    },
    /// ТЗ 0.25.0 S2.3: выбрать значение `<select>` по ключу (`SELECT`).
    Select {
        /// Ключ узла `<select>`.
        key: String,
        /// Значение опции (`SelectOption.value`).
        value: String,
        /// Канал возврата: `Some("ok:true")` / `Some("error: ...")`.
        response_tx: std::sync::mpsc::Sender<Option<String>>,
    },
    /// Симулировать клик по элементу с ключом `key`
    /// (вызывает [`Component::dispatch`] с [`Event::Click`](light_vdom::Event::Click)).
    ///
    /// Результат обработки (`true` — обработано, `false` — нет) возвращается
    /// в TCP-сервер по каналу `response_tx`; сервер на его основе отвечает
    /// клиенту `ok:true` / `ok:false`.
    Click {
        /// Ключ узла (атрибут `key="..."` в шаблоне).
        key: String,
        /// Канал возврата результата обработки клика.
        response_tx: std::sync::mpsc::Sender<bool>,
    },
    /// Изменить значение реактивного поля `field` на `value`.
    ///
    /// Применяется к компоненту активного окна через
    /// [`Component::inject_state`](light_vdom::component::Component::inject_state);
    /// результат обработки (`true` — окно найдено и перерисовано,
    /// `false` — активного окна нет) возвращается TCP-серверу по каналу
    /// `response_tx`; сервер на его основе отвечает клиенту
    /// `ok:true` / `ok:false`.
    SetState {
        /// Имя поля.
        field: String,
        /// Новое значение (JSON).
        value: serde_json::Value,
        /// Канал возврата результата применения состояния.
        response_tx: std::sync::mpsc::Sender<bool>,
    },
    /// Сохранить текущее состояние компонента активного окна в файл
    /// `.light/state.json` (относительно рабочей директории приложения).
    ///
    /// Команда выполняется асинхронно: UI-поток сам пишет файл при обработке
    /// команды; TCP-сервер отвечает клиенту `ok\n` сразу после отправки
    /// (без ожидания завершения записи). Файл читается при следующем запуске
    /// (`#[cfg(feature = "devtools")]`) для восстановления состояния.
    SaveState,
    /// Перечитать HTML-шаблон с диска и перерисовать все окна без пересборки.
    ///
    /// Используется в режиме `light dev` (runtime-templates): наблюдатель
    /// отправляет `RELOAD_TEMPLATE\n` по TCP, приложение сбрасывает кэш
    /// шаблонов, перечитывает HTML и перерисовывает UI. Команда выполняется
    /// асинхронно; TCP-сервер отвечает клиенту `ok\n` сразу после отправки.
    ReloadTemplate,
    /// ТЗ 0.15.1-fix3: «бережливое» сохранение перед swap-kill. Supervisor
    /// отправляет `SAVE_ALL\n` по TCP **до** TerminateProcess; UI-поток
    /// синхронно сохраняет `state.json` + принудительно пишет `window.json`
    /// (без дебаунса) и возвращает `ok` по каналу `response_tx`. После
    /// ответа supervisor убивает процесс — файл гарантированно актуален.
    SaveAll {
        /// Канал подтверждения: UI-поток отправляет `true` (файлы записаны)
        /// или `false` (ошибка), TCP-сервер ждёт до 1 с и отвечает клиенту.
        response_tx: std::sync::mpsc::Sender<bool>,
    },
    /// ТЗ 0.16.0: ввести текст в текстовое поле с ключом `key`.
    ///
    /// Фокусирует поле, заменяет его содержимое на `text` и применяет
    /// изменение через `commit_text`. Результат (`"ok"` или
    /// `"error: <msg>"`) возвращается TCP-серверу по каналу `response_tx`.
    Type {
        /// Ключ узла текстового поля.
        key: String,
        /// Текст, который нужно ввести (заменяет текущее содержимое).
        text: String,
        /// Канал возврата: `Some("ok")` / `Some("error: ...")`.
        response_tx: std::sync::mpsc::Sender<Option<String>>,
    },
    /// ТЗ 0.16.0: отправить системный ключ (Enter / Tab / Escape) в активное
    /// окно, адресованный элементу с ключом `key`.
    ///
    /// Имитирует нажатие+отпускание ключа без построения `winit::KeyEvent`
    /// (в 0.30 у него приватные поля): диспатчит `Keydown`/`KeyUp` в
    /// компонент и обрабатывает семантику Enter (submit), Escape (закрыть
    /// select). Результат возвращается по `response_tx`.
    Key {
        /// Ключ узла, которому адресован ключ.
        key: String,
        /// Имя ключа: "Enter" | "Tab" | "Escape".
        keyname: String,
        /// Канал возврата: `Some("ok")` / `Some("error: ...")`.
        response_tx: std::sync::mpsc::Sender<Option<String>>,
    },
    /// ТЗ 0.16.0: вернуть VDOM-дерево активного окна в ТЗ-формате
    /// (`{"key","tag","text","children"}`).
    ///
    /// Обрабатывается в UI-потоке (нужен живой [`light_vdom::VElement`],
    /// JSON-снимок не содержит текста). Результат — JSON-строка или `null`.
    Tree {
        /// Канал возврата: `Some(json)` / `Some("null")`.
        response_tx: std::sync::mpsc::Sender<Option<String>>,
    },
    /// ТЗ 0.16.0: вернуть дерево раскладки активного окна
    /// (`{"key","tag","x","y","w","h","children"}`).
    LayoutCmd {
        /// Канал возврата: `Some(json)` / `Some("null")`.
        response_tx: std::sync::mpsc::Sender<Option<String>>,
    },
    /// ТЗ 0.16.0: найти элемент по JSON-запросу и вернуть его key/tag/rect.
    Find {
        /// JSON-запрос: `{"tag":..,"text":..,"attr":{k:v}}`.
        query: String,
        /// Канал возврата: `Some(json)` / `Some("null")`.
        response_tx: std::sync::mpsc::Sender<Option<String>>,
    },
    /// ТЗ 0.16.0: захватить кадр активного окна (PNG → base64).
    Shot {
        /// Канал возврата: `Some("base64:...")` / `Some("error: ...")`.
        response_tx: std::sync::mpsc::Sender<Option<String>>,
    },
    /// Симулировать наведение курсора на элемент с ключом `key`
    /// (отправляет `Event::Mouseenter` через `Component::dispatch`).
    MoveEnter {
        /// Ключ узла.
        key: String,
        /// Канал возврата: `true` — обработано, `false` — нет.
        response_tx: std::sync::mpsc::Sender<bool>,
    },
    /// Симулировать уход курсора с элемента с ключом `key`
    /// (отправляет `Event::Mouseleave` через `Component::dispatch`).
    MoveLeave {
        /// Ключ узла.
        key: String,
        /// Канал возврата: `true` — обработано, `false` — нет.
        response_tx: std::sync::mpsc::Sender<bool>,
    },
    /// Симулировать двойной клик по элементу с ключом `key`
    /// (отправляет [`Event::Dblclick`](light_vdom::Event::Dblclick)).
    ///
    /// Результат обработки (`true` — обработано) возвращается TCP-серверу по
    /// каналу `response_tx`; сервер отвечает `ok:true` / `ok:false`.
    Dblclick {
        /// Ключ узла (атрибут `key="..."` или runtime-ключ).
        key: String,
        /// Канал возврата результата обработки.
        response_tx: std::sync::mpsc::Sender<bool>,
    },
    /// Симулировать нажатие кнопки мыши на элементе с ключом `key`
    /// (отправляет [`Event::Mousedown`](light_vdom::Event::Mousedown) с `button`).
    Mousedown {
        /// Ключ узла.
        key: String,
        /// Какая кнопка нажата.
        button: light_vdom::vdom::MouseButton,
        /// Канал возврата результата обработки.
        response_tx: std::sync::mpsc::Sender<bool>,
    },
    /// Симулировать отпускание кнопки мыши на элементе с ключом `key`
    /// (отправляет [`Event::Mouseup`](light_vdom::Event::Mouseup) с `button`).
    Mouseup {
        /// Ключ узла.
        key: String,
        /// Какая кнопка отпущена.
        button: light_vdom::vdom::MouseButton,
        /// Канал возврата результата обработки.
        response_tx: std::sync::mpsc::Sender<bool>,
    },
    /// Симулировать движение курсора над элементом с ключом `key`
    /// (отправляет [`Event::Mousemove`](light_vdom::Event::Mousemove)).
    ///
    /// Координаты вычисляются в UI-потоке из раскладки: центр прямоугольника узла.
    Mousemove {
        /// Ключ узла.
        key: String,
        /// Канал возврата результата обработки.
        response_tx: std::sync::mpsc::Sender<bool>,
    },
    /// Симулировать прокрутку колесом мыши/трекпадом узла с ключом `key`
    /// (отправляет [`Event::Scroll`](light_vdom::Event::Scroll) узлу и всем
    /// его предкам; прокручивается сам узел или ближайший прокручиваемый
    /// предок).
    ///
    /// Результат возвращается TCP-серверу по каналу `response_tx` строкой:
    /// `ok` — прокручено, `unknown key` — узел не найден в раскладке,
    /// `not scrollable` — под ключом нет прокручиваемого узла.
    Wheel {
        /// Ключ узла (атрибут `key="..."` или runtime-ключ).
        key: String,
        /// Горизонтальная дельта в пикселях (положительная — вправо).
        dx: f32,
        /// Вертикальная дельта в пикселях (положительная — вниз).
        dy: f32,
        /// Канал возврата: строковый ответ.
        response_tx: std::sync::mpsc::Sender<Option<String>>,
    },
    /// ТЗ PHASE3-04: завершить приложение — UI-поток завершает event loop.
    ///
    /// Используется `light dev --stop` и `light devtools session stop`:
    /// supervisor отправляет `SHUTDOWN\n` по TCP (до/вместо убийства
    /// процесса), приложение gracefully завершается, а supervisor получает
    /// подтверждение закрытия порта. Команда выполняется асинхронно;
    /// TCP-сервер отвечает клиенту `ok\n` сразу после отправки.
    Shutdown,
}

impl DevToolsCommand {
    /// Нужен ли перерисовочный проход после команды.
    ///
    /// Read-only команды (`Tree`, `LayoutCmd`, `Find`, `SaveState`, `SaveAll`)
    /// не меняют состояние ни одного окна, а `Shutdown` завершает event loop —
    /// обе группы не требуют перерисовки. `Shot` сам вызывает `invalidate()` +
    /// redraw; остальные команды делают это в своих обработчиках.
    ///
    /// Ключевой эффект: Web-UI поллер шлёт `TREE` каждые 500 мс; без этого
    /// guard он держит приложение в постоянном redraw-цикле (≈2 fps в простое)
    /// и искажает метрики Phase C.
    pub(crate) fn needs_redraw(&self) -> bool {
        match self {
            Self::Targeted { inner, .. } => inner.needs_redraw(),
            Self::Tree { .. }
            | Self::LayoutCmd { .. }
            | Self::Find { .. }
            | Self::Windows { .. }
            | Self::SaveState
            | Self::SaveAll { .. }
            | Self::Shutdown => false,
            _ => true,
        }
    }
}

/// Метрики производительности (FPS, frame, diff, layout, click),
/// ТЗ 0.23.0 (Phase C).
pub mod metrics;
/// Чистая проверка выбора `<select>` (ТЗ 0.25.0 S2.3).
pub mod select;
/// Сериализация дерева и раскладки для DevTools.
pub mod serialize;
/// TCP-сервер для DevTools: отдаёт последний JSON-снимок по построчному
/// протоколу (`SNAPSHOT\n` → JSON, `QUIT\n` → закрыть соединение).
pub mod server;
/// Снимок состояния: дерево, состояние и (опционально) раскладка.
pub mod snapshot;

pub use metrics::{DevToolsMetrics, DurationStats};
pub use select::{SelectError, validate_select};
pub use serialize::*;
pub use snapshot::*;

#[cfg(test)]
mod tests;
