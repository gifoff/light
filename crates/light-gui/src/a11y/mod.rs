//! Доступность интерфейса (Accessibility / a11y).
//!
//! Модуль описывает, как виртуальное дерево [`light_vdom::vdom::VElement`]
//! превращается в дерево доступности [AccessKit](https://accesskit.dev/),
//! которое читают экранные дикторы (NVDA, Narrator, VoiceOver, Orca).
//!
//! ## Состав
//!
//! * [`roles`] — сопоставление HTML-подобных тегов Light и атрибута
//!   `role="…"` с [`AriaRole`](accesskit::Role);
//! * [`mod@focus`] — фокусируемые узлы и порядок обхода клавишей `Tab`;
//! * [`tree`] — построение [`accesskit::TreeUpdate`] из дерева узлов;
//! * [`actions`] — преобразование запросов AccessKit (`click`, `focus`,
//!   `set-value`) в события Light;
//! * [`keyboard`] — встроенные клавиатурные сокращения (Tab, Enter, Space,
//!   Escape, стрелки).
//!
//! ## Отключение
//!
//! Встроенную поддержку можно выключить во время исполнения переменной
//! окружения `LIGHT_A11Y=0` или программно — [`set_enabled`]. При сборке без
//! фичи `a11y` все функции-аксессоры возвращают `None`, а атрибуты шаблонов
//! просто игнорируются.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;

#[cfg(feature = "a11y")]
pub use accesskit::Role as AriaRole;

/// Обратная совместимость: без фичи `a11y` роль — минимальная заглушка.
#[cfg(not(feature = "a11y"))]
pub use fallback::AriaRole;

#[cfg(feature = "a11y")]
pub use accesskit::NodeId;

#[cfg(not(feature = "a11y"))]
pub use fallback::NodeId;

#[cfg(feature = "a11y")]
pub mod actions;
#[cfg(feature = "a11y")]
pub mod focus;
#[cfg(all(feature = "a11y", feature = "a11y-keyboard"))]
pub mod keyboard;
#[cfg(feature = "a11y")]
pub mod roles;
#[cfg(feature = "a11y")]
pub mod tree;

/// Заглушки публичного API, доступные при выключенной фиче `a11y`.
#[cfg(not(feature = "a11y"))]
pub mod fallback {
    /// Непрозрачный идентификатор узла дерева доступности.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct NodeId(pub u64);

    /// Минимальная заглушка роли — фича `a11y` выключена.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    #[non_exhaustive]
    pub enum AriaRole {
        /// Роль не определена.
        #[default]
        Unknown,
    }
}

/// Разбирает булев атрибут (`true`/`false`; пустое значение — `true`).
pub fn parse_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "" | "true" | "1" | "yes" => Some(true),
        "false" | "0" | "no" => Some(false),
        _ => None,
    }
}

/// Отключён ли узел для взаимодействия (`disabled` / `aria-disabled`).
///
/// Единый источник истины для блокировки кликов, клавиатурной активации и
/// курсора. Атрибут `aria-disabled` имеет приоритет; иначе смотрится
/// встроенный флаг `disabled` у интерактивных узлов. Доступна независимо от
/// фичи `a11y`, поэтому проверку можно использовать в оконной логике.
pub fn is_disabled(element: &light_vdom::vdom::VElement) -> bool {
    use light_vdom::vdom::NodeKind;
    if element.attr("aria-disabled").and_then(parse_bool) == Some(true) {
        return true;
    }
    match &element.kind {
        NodeKind::Button { disabled, .. } | NodeKind::TextField { disabled, .. } => *disabled,
        #[cfg(feature = "elements-checkbox")]
        NodeKind::Checkbox { disabled, .. } => *disabled,
        #[cfg(feature = "elements-radio")]
        NodeKind::Radio { disabled, .. } => *disabled,
        #[cfg(feature = "elements-select")]
        NodeKind::Select { disabled, .. } => *disabled,
        _ => false,
    }
}

/// Срочность объявления изменений live-региона (`aria-live`).
#[cfg(feature = "a11y-live")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Politeness {
    /// Не объявлять (`off`).
    Off,
    /// Объявлять, дождавшись паузы в работе диктора (`polite`, по умолчанию).
    #[default]
    Polite,
    /// Объявлять немедленно, прерывая диктора (`assertive`).
    Assertive,
}

#[cfg(all(feature = "a11y", feature = "a11y-live"))]
impl Politeness {
    /// Преобразует срочность в тип [`accesskit::Live`].
    pub fn to_live(self) -> accesskit::Live {
        match self {
            Politeness::Off => accesskit::Live::Off,
            Politeness::Polite => accesskit::Live::Polite,
            Politeness::Assertive => accesskit::Live::Assertive,
        }
    }

    /// Разбирает значение атрибута `aria-live`.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "off" => Some(Politeness::Off),
            "polite" => Some(Politeness::Polite),
            "assertive" => Some(Politeness::Assertive),
            _ => None,
        }
    }
}

/// Очередная просьба диктору что-то объявить.
#[cfg(feature = "a11y-live")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Announcement {
    /// Текст объявления.
    pub message: String,
    /// Срочность объявления.
    pub politeness: Politeness,
}

/// Размер кольцевых журналов DevTools (`announcements`/`focus_log`).
pub const JOURNAL_CAPACITY: usize = 32;

/// Запись журнала объявлений для DevTools-снимка.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AnnouncementEntry {
    /// Текст объявления.
    pub message: String,
    /// Срочность строкой: `"polite"` | `"assertive"` | `"off"`.
    pub politeness: String,
}

/// Запись журнала смен фокуса для DevTools-снимка.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FocusEntry {
    /// Ключ узла, получившего фокус.
    pub key: String,
}

thread_local! {
    /// Включена ли поддержка доступности в текущем потоке.
    static ENABLED: Cell<bool> = Cell::new(env_default());
    /// Узел, находящийся в фокусе (идентификатор AccessKit).
    static FOCUSED: Cell<Option<NodeId>> = const { Cell::new(None) };
    /// Кольцевой журнал последних объявлений (не очищается `take_announcements`).
    static ANNOUNCEMENT_JOURNAL: RefCell<VecDeque<AnnouncementEntry>> =
        const { RefCell::new(VecDeque::new()) };
    /// Кольцевой журнал последних смен фокуса.
    static FOCUS_LOG: RefCell<VecDeque<FocusEntry>> = const { RefCell::new(VecDeque::new()) };
    /// Последний зафиксированный ключ фокуса (защита от дублей).
    static LAST_FOCUS: RefCell<Option<String>> = const { RefCell::new(None) };
}

#[cfg(feature = "a11y-live")]
thread_local! {
    /// Очередь объявлений, которые ещё не забрал оконный бэкенд.
    static ANNOUNCEMENTS: RefCell<Vec<Announcement>> = const { RefCell::new(Vec::new()) };
}

/// Добавляет запись в кольцевой буфер, вытесняя самые старые.
fn push_ring<T>(ring: &mut VecDeque<T>, item: T) {
    if ring.len() >= JOURNAL_CAPACITY {
        ring.pop_front();
    }
    ring.push_back(item);
}

/// Значение по умолчанию для [`is_enabled`]: учитывает `LIGHT_A11Y=0`.
fn env_default() -> bool {
    std::env::var("LIGHT_A11Y")
        .map(|value| value.trim() != "0")
        .unwrap_or(true)
}

/// Включает или выключает встроенную поддержку AccessKit.
///
/// Удобно для тестов и отладки. Не влияет на разбор атрибутов шаблонов —
/// при выключенной поддержке они лишь игнорируются.
pub fn set_enabled(enabled: bool) {
    ENABLED.with(|flag| flag.set(enabled));
}

/// Включена ли поддержка доступности в текущем потоке.
///
/// Возвращает `false`, если задана переменная окружения `LIGHT_A11Y=0`.
pub fn is_enabled() -> bool {
    ENABLED.with(Cell::get)
}

/// Уведомляет диктора об изменении live-региона.
///
/// Объявление ставится в очередь и будет отправлено оконным бэкендом при
/// следующей перерисовке. Если поддержка выключена, вызов ничего не делает.
#[cfg(feature = "a11y-live")]
pub fn announce(message: impl Into<String>, politeness: Politeness) {
    if !is_enabled() {
        return;
    }
    let message = message.into();
    let politeness_str = match politeness {
        Politeness::Off => "off",
        Politeness::Polite => "polite",
        Politeness::Assertive => "assertive",
    };
    ANNOUNCEMENT_JOURNAL.with(|ring| {
        push_ring(
            &mut ring.borrow_mut(),
            AnnouncementEntry {
                message: message.clone(),
                politeness: politeness_str.to_owned(),
            },
        );
    });
    let announcement = Announcement {
        message,
        politeness,
    };
    ANNOUNCEMENTS.with(|queue| queue.borrow_mut().push(announcement));
}

/// Забирает все накопленные объявления (вызывает оконный бэкенд).
///
/// Журнал [`announcements_journal`] при этом не очищается: это отдельный
/// кольцевой буфер для DevTools-снимка.
#[cfg(feature = "a11y-live")]
pub fn take_announcements() -> Vec<Announcement> {
    ANNOUNCEMENTS.with(|queue| std::mem::take(&mut *queue.borrow_mut()))
}

/// Журнал последних объявлений (ограничен [`JOURNAL_CAPACITY`]).
///
/// Без фичи `a11y-live` объявлений нет — журнал всегда пуст.
pub fn announcements_journal() -> Vec<AnnouncementEntry> {
    ANNOUNCEMENT_JOURNAL.with(|ring| ring.borrow().iter().cloned().collect())
}

/// Журнал последних смен фокуса (ограничен [`JOURNAL_CAPACITY`]).
pub fn focus_log_journal() -> Vec<FocusEntry> {
    FOCUS_LOG.with(|ring| ring.borrow().iter().cloned().collect())
}

/// Фиксирует смену фокуса в журнале (ключ `None` — сброс фокуса).
///
/// Повторная запись того же ключа игнорируется (дубли не накапливаются).
/// Вызывается из единой точки смены фокуса окна.
pub fn record_focus_change(key: Option<&str>) {
    let next = key.filter(|k| !k.is_empty()).map(str::to_owned);
    LAST_FOCUS.with(|last| {
        let mut last = last.borrow_mut();
        if *last == next {
            return;
        }
        if let Some(key) = &next {
            FOCUS_LOG.with(|ring| {
                push_ring(&mut ring.borrow_mut(), FocusEntry { key: key.clone() });
            });
        }
        *last = next;
    });
}

/// Только для тестов: очищает журнал объявлений.
#[cfg(test)]
#[allow(dead_code)]
pub(crate) fn clear_journal_for_test() {
    ANNOUNCEMENT_JOURNAL.with(|ring| ring.borrow_mut().clear());
}

/// Только для тестов: очищает журнал фокуса и последний ключ.
#[cfg(test)]
#[allow(dead_code)]
pub(crate) fn clear_focus_log_for_test() {
    FOCUS_LOG.with(|ring| ring.borrow_mut().clear());
    LAST_FOCUS.with(|last| *last.borrow_mut() = None);
}

/// Идентификатор узла, находящегося сейчас в фокусе.
pub fn focused_node() -> Option<NodeId> {
    FOCUSED.with(Cell::get)
}

/// Запоминает узел, получивший фокус (вызывает оконный бэкенд).
pub fn set_focused_node(node: Option<NodeId>) {
    FOCUSED.with(|cell| cell.set(node));
}

/// Программно переводит фокус на указанный узел.
///
/// Сама установка фокуса выполняется оконным бэкендом при следующей
/// перерисовке; здесь лишь фиксируется намерение.
pub fn focus(node_id: NodeId) {
    set_focused_node(Some(node_id));
}

/// Снимает фокус с активного узла.
pub fn blur() {
    set_focused_node(None);
}

/// Непрозрачная ссылка на активное (текущее) окно.
///
/// Позволяет управлять фокусом окна из прикладного кода. При выключенной
/// поддержке доступности [`active_window`] вернёт `None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowHandle {
    token: light_vdom::window_backend::WindowToken,
}

impl WindowHandle {
    /// Токен окна, принятый в [`light_vdom::window_backend`].
    pub fn token(self) -> light_vdom::window_backend::WindowToken {
        self.token
    }

    /// Переводит фокус на узел этого окна.
    pub fn focus(self, node_id: NodeId) {
        focus(node_id);
    }
}

/// Активное окно, доступное для управления фокусом.
///
/// Возвращает `None`, если поддержка доступности выключена.
pub fn active_window() -> Option<WindowHandle> {
    if !is_enabled() {
        return None;
    }
    Some(WindowHandle {
        token: light_vdom::window_backend::active_window(),
    })
}

#[cfg(all(test, feature = "a11y"))]
mod tests {
    use super::*;

    #[cfg(feature = "a11y-live")]
    #[test]
    fn announcements_are_queued_and_drained() {
        set_enabled(true);
        let _ = take_announcements();
        announce("saved", Politeness::Assertive);
        announce("updated", Politeness::Polite);
        let drained = take_announcements();
        assert_eq!(drained.len(), 2);
        assert_eq!(drained[0].message, "saved");
        assert_eq!(drained[0].politeness, Politeness::Assertive);
        assert_eq!(drained[1].politeness, Politeness::Polite);
        assert!(take_announcements().is_empty());
    }

    #[cfg(feature = "a11y-live")]
    #[test]
    fn disabling_suppresses_announcements_and_window() {
        set_enabled(false);
        announce("ignored", Politeness::Polite);
        assert!(take_announcements().is_empty());
        assert_eq!(active_window(), None);
        set_enabled(true);
    }

    #[test]
    fn focus_roundtrip() {
        set_enabled(true);
        focus(NodeId(42));
        assert_eq!(focused_node(), Some(NodeId(42)));
        blur();
        assert_eq!(focused_node(), None);
    }

    #[cfg(feature = "a11y-live")]
    #[test]
    fn politeness_parses_case_insensitively() {
        assert_eq!(Politeness::parse("POLITE"), Some(Politeness::Polite));
        assert_eq!(
            Politeness::parse(" assertive "),
            Some(Politeness::Assertive)
        );
        assert_eq!(Politeness::parse("off"), Some(Politeness::Off));
        assert_eq!(Politeness::parse("loud"), None);
    }

    /// ТЗ 0.25.0 S2.2: журнал объявлений — кольцо 32, не очищается
    /// `take_announcements` (очередь AccessKit живёт отдельно).
    #[cfg(feature = "a11y-live")]
    #[test]
    fn announcements_journal_ring_and_take_isolation() {
        clear_journal_for_test();
        set_enabled(true);
        let _ = take_announcements();
        for i in 0..40 {
            let politeness = if i % 2 == 0 {
                Politeness::Polite
            } else {
                Politeness::Assertive
            };
            announce(format!("msg-{i}"), politeness);
        }
        let journal = announcements_journal();
        assert_eq!(journal.len(), JOURNAL_CAPACITY);
        assert_eq!(journal[0].message, "msg-8");
        assert_eq!(journal[0].politeness, "polite");
        assert_eq!(journal[31].message, "msg-39");
        assert_eq!(journal[31].politeness, "assertive");
        // Очередь AccessKit забрана, журнал — нет.
        assert_eq!(take_announcements().len(), 40);
        assert_eq!(announcements_journal().len(), JOURNAL_CAPACITY);
        clear_journal_for_test();
        assert!(announcements_journal().is_empty());
    }

    /// ТЗ 0.25.0 S2.2: журнал фокуса пишет только смены ключа (без дублей)
    /// и ограничен кольцом 32.
    #[test]
    fn focus_log_records_changes_without_duplicates_and_rings() {
        clear_focus_log_for_test();
        record_focus_change(None);
        record_focus_change(Some(""));
        record_focus_change(Some("a"));
        record_focus_change(Some("a"));
        record_focus_change(Some("b"));
        record_focus_change(None);
        record_focus_change(Some("a"));
        let log: Vec<String> = focus_log_journal().into_iter().map(|e| e.key).collect();
        assert_eq!(log, ["a", "b", "a"]);
        clear_focus_log_for_test();
        for i in 0..40 {
            record_focus_change(Some(&format!("f{i}")));
        }
        let ring = focus_log_journal();
        assert_eq!(ring.len(), JOURNAL_CAPACITY);
        assert_eq!(ring[0].key, "f8");
        assert_eq!(ring[31].key, "f39");
        clear_focus_log_for_test();
    }
}
