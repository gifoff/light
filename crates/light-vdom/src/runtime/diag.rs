//! Однократные диагностики runtime-шаблонов.
//!
//! Неподдерживаемая директива (`v-for`, неизвестный `v-*`/`@*`) или
//! «осиротевший» `v-else-if`/`v-else` откатывают runtime-рендер на статическое
//! дерево. Сообщение об этом выводится **один раз на директиву/шаблон**, а не
//! каждый кадр: иначе перерисовка засоряет stderr.

use std::collections::HashSet;
use std::sync::{LazyLock, Mutex, MutexGuard};

struct DiagState {
    /// Уже выведенные ключи (директива/вид диагностики).
    seen: HashSet<String>,
    /// Тексты выведенных сообщений (для тестов; в release не используется).
    messages: Vec<String>,
}

static STATE: LazyLock<Mutex<DiagState>> = LazyLock::new(|| {
    Mutex::new(DiagState {
        seen: HashSet::new(),
        messages: Vec::new(),
    })
});

fn lock() -> MutexGuard<'static, DiagState> {
    STATE.lock().unwrap_or_else(|guard| guard.into_inner())
}

/// Выводит `message` в stderr не чаще одного раза на `key`.
pub(crate) fn info_once(key: &str, message: &str) {
    let emit = {
        let mut state = lock();
        if state.seen.insert(key.to_owned()) {
            state.messages.push(message.to_owned());
            true
        } else {
            false
        }
    };
    if emit {
        eprintln!("{message}");
    }
}

/// Debug-диагностика ошибки разбора — один раз на ключ (без спама по кадрам).
#[cfg(debug_assertions)]
pub(crate) fn debug_once(key: &str, message: &str) {
    info_once(key, message);
}

/// Сообщение о неподдерживаемой директиве/обработчике (один раз на атрибут).
pub(crate) fn unsupported_directive_once(attr_name: &str) {
    let key = format!("unsupported:{attr_name}");
    let kind = if attr_name.starts_with('@') {
        "handler"
    } else {
        "directive"
    };
    let message = format!(
        "light: runtime template: {kind} {attr_name} is not supported — using static fallback"
    );
    info_once(&key, &message);
}

/// Сообщение об `v-else-if`/`v-else` без предшествующего `v-if`.
pub(crate) fn orphan_else_once() {
    info_once(
        "orphan:v-else",
        "light: runtime template: v-else-if/v-else without preceding v-if — using static fallback",
    );
}

/// Очищает реестр диагностик (только тесты).
#[cfg(test)]
pub(crate) fn clear_diagnostics() {
    let mut state = lock();
    state.seen.clear();
    state.messages.clear();
}

/// Забирает накопленные сообщения, не сбрасывая отметки «уже выведено»
/// (только тесты).
#[cfg(test)]
pub(crate) fn take_diagnostics() -> Vec<String> {
    let mut state = lock();
    std::mem::take(&mut state.messages)
}
