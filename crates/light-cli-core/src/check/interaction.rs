//! Явная политика автоустановки недостающих компонентов (C2, 0.25.0).
//!
//! Ядро решения: политика — неизменяемое значение [`InteractionPolicy`],
//! решение — чистая функция [`decide_interaction`] по таблице. TTY,
//! `LIGHT_NONINTERACTIVE` и флаги `--yes`/`--no` лишь заполняют значение.
//!
//! Это делает поведение предсказуемым и полностью тестируемым без TTY,
//! сети и реального stdin:
//!
//! * **неинтерактивный режим** (не-TTY, `LIGHT_NONINTERACTIVE` или `--agent`)
//!   без явного `--yes` → ничего **не** устанавливается, stdin не читается,
//!   функция возвращает `false` (вызывающий код выходит с кодом 1);
//! * **интерактивный** (TTY) → спрашивает пользователя (`prompt_fn`) с тайм-аутом;
//! * `--yes` → установка сразу; `--no` → только список и инструкции.
//!
//! Само чтение stdin и печать вопроса живут в бинарном слое (адаптер),
//! поэтому `light-cli-core` остаётся без TTY и пригоден для headless/тестов.

use std::io::{self, Write};
use std::path::Path;
use std::time::Duration;

use crate::project::analyze_project;

/// Режим автоустановки, явно заданный пользователем флагами `--yes`/`--no`.
///
/// `Ask` — флаг не указан; поведение определяет [`decide_interaction`]
/// (TTY / `LIGHT_NONINTERACTIVE` / `--agent`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoInstallMode {
    /// Установить недостающие компоненты автоматически, не спрашивая.
    Yes,
    /// Ничего не устанавливать: показать список и инструкции `light add`.
    No,
    /// Не задан явно: решать по таблице [`decide_interaction`].
    Ask,
}

/// Полная политика взаимодействия (value object).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InteractionPolicy {
    /// Явный режим из CLI-флагов (`--yes`, `--no` или не задан → `Ask`).
    pub mode: AutoInstallMode,
    /// STDIN — терминал (интерактивный пользователь).
    pub stdin_is_tty: bool,
    /// Переменная окружения `LIGHT_NONINTERACTIVE` задана как «истинное» значение.
    pub env_noninteractive: bool,
    /// Флаг `--agent` (режим агента/пайплайна).
    pub agent: bool,
    /// Максимальное время ожидания ответа на промпт.
    pub prompt_timeout: Duration,
}

impl Default for InteractionPolicy {
    fn default() -> Self {
        Self {
            mode: AutoInstallMode::Ask,
            stdin_is_tty: false,
            env_noninteractive: false,
            agent: false,
            prompt_timeout: Duration::from_secs(30),
        }
    }
}

/// Решение, что делать с недостающими компонентами.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InteractionDecision {
    /// Установить все недостающие компоненты сейчас.
    InstallNow,
    /// Спросить пользователя (`prompt_fn`) с тайм-аутом.
    Prompt {
        /// Максимальное время ожидания ответа.
        timeout: Duration,
    },
    /// Ничего не устанавливать: показать список и инструкции.
    ///
    /// `explicit_no: true` — пользователь явно сказал `--no`;
    /// `false` — неинтерактивный режим (не-TTY / env / `--agent`).
    ManualOnly {
        /// `true`, если отказ явный (`--no`); `false` — неинтерактивный режим.
        explicit_no: bool,
    },
}

/// Разбирает значение переменной окружения `LIGHT_NONINTERACTIVE`.
///
/// «Истинным» считаются `1` и `true` (без учёта регистра); всё остальное
/// (`0`, `false`, пустая строка, `None`) → `false`.
pub fn env_noninteractive(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_lowercase().as_str(), "1" | "true"))
}

/// Ядро решения о том, что делать с недостающими компонентами.
///
/// Таблица:
///
/// | `mode` | TTY | env | agent | решение                              |
/// |--------|-----|-----|-------|--------------------------------------|
/// | `No`   | —   | —   | —     | `ManualOnly { explicit_no: true }`   |
/// | `Yes`  | —   | —   | —     | `InstallNow`                         |
/// | `Ask`  | ✔   | ✘   | ✘     | `Prompt { timeout }`                 |
/// | `Ask`  | ✘   | —   | —     | `ManualOnly { explicit_no: false }`  |
/// | `Ask`  | —   | ✔   | —     | `ManualOnly { explicit_no: false }`  |
/// | `Ask`  | —   | —   | ✔     | `ManualOnly { explicit_no: false }`  |
pub fn decide_interaction(policy: &InteractionPolicy) -> InteractionDecision {
    match policy.mode {
        AutoInstallMode::No => InteractionDecision::ManualOnly { explicit_no: true },
        AutoInstallMode::Yes => InteractionDecision::InstallNow,
        AutoInstallMode::Ask => {
            if policy.stdin_is_tty && !policy.env_noninteractive && !policy.agent {
                InteractionDecision::Prompt {
                    timeout: policy.prompt_timeout,
                }
            } else {
                InteractionDecision::ManualOnly { explicit_no: false }
            }
        }
    }
}

/// Ответ пользователя на промпт.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptAnswer {
    /// «y» / «yes» / пустая строка (по умолчанию «да»).
    Yes,
    /// «n» / «no» или что-то другое.
    No,
    /// Ответ не получен за отведённое время (тайм-аут).
    Timeout,
    /// STDIN закрылся до ответа (EOF).
    Eof,
}

/// Проверяет наличие компонентов с явной политикой автоустановки (C2, 0.25.0).
///
/// Аналог [`super::run::ensure_components_present`], но решение о действии —
/// через чистую [`decide_interaction`]. В неинтерактивных режимах (не-TTY,
/// `LIGHT_NONINTERACTIVE`, `--agent`) без явного `--yes` ничего **не**
/// устанавливается, stdin **не** читается и функция возвращает `false`
/// (вызывающий код завершается с кодом 1, выдав список и подсказки).
///
/// # Аргументы
/// * `project_root` — корневой каталог проекта (где лежит `Cargo.toml`).
/// * `install_fn` — колбэк для установки компонента (имя → `Result<()>`).
/// * `policy` — [`InteractionPolicy`].
/// * `prompt_fn` — колбэк для промпта: `(имена, timeout) -> PromptAnswer`.
///   Реализация (печать вопроса + чтение stdin с тайм-аутом) — в бинарном
///   слое; ядро лишь запрашивает ответ.
pub fn ensure_components_present_with_policy(
    project_root: &Path,
    install_fn: &mut dyn FnMut(&str) -> crate::Result<()>,
    policy: &InteractionPolicy,
    prompt_fn: &mut dyn FnMut(&[String], Duration) -> PromptAnswer,
) -> crate::Result<bool> {
    ensure_components_present_with_policy_quiet(project_root, install_fn, policy, prompt_fn, false)
}

/// То же, что [`ensure_components_present_with_policy`], но `quiet = true`
/// подавляет человекочитаемый блок/прогресс в stdout (`--quiet`/`--json`);
/// ошибки/инструкции в stderr остаются.
pub fn ensure_components_present_with_policy_quiet(
    project_root: &Path,
    install_fn: &mut dyn FnMut(&str) -> crate::Result<()>,
    policy: &InteractionPolicy,
    prompt_fn: &mut dyn FnMut(&[String], Duration) -> PromptAnswer,
    quiet: bool,
) -> crate::Result<bool> {
    let report = analyze_project(project_root)?;
    if report.missing.is_empty() {
        return Ok(true);
    }

    if !quiet {
        let block = super::run::format_missing_block(&report);
        print!("{block}");
        io::stdout().flush()?;
    }

    let decision = decide_interaction(policy);
    let install = match decision {
        InteractionDecision::InstallNow => true,
        InteractionDecision::Prompt { timeout } => {
            let names: Vec<String> = report.missing.iter().map(|m| m.name.clone()).collect();
            let answer = (prompt_fn)(&names, timeout);
            match answer {
                PromptAnswer::Yes => true,
                // Отказ, тайм-аут или EOF: не устанавливаем.
                PromptAnswer::No | PromptAnswer::Timeout | PromptAnswer::Eof => false,
            }
        }
        InteractionDecision::ManualOnly { explicit_no } => {
            if explicit_no {
                eprintln!(
                    "Автоматическая установка отключена (--no): \
                     установите компоненты вручную."
                );
            } else {
                eprintln!(
                    "Неинтерактивный режим: недостающие компоненты не устанавливаются \
                     автоматически."
                );
            }
            for name in &report.missing {
                eprintln!("  light add {}", name.name);
            }
            eprintln!("Для автоматической установки добавьте флаг --yes (или установите вручную).");
            return Ok(false);
        }
    };

    if !install {
        // Пользователь отказался — показываем ручные инструкции.
        for name in &report.missing {
            eprintln!("  light add {}", name.name);
        }
        return Ok(false);
    }

    // Устанавливаем каждый недостающий компонент.
    for name in &report.missing {
        if !quiet {
            eprintln!("⏳ Установка {}…", name.name);
            eprintln!("  → cargo check…");
        }
        install_fn(&name.name)?;
        if !quiet {
            eprintln!("  ✅ Компонент установлен.");
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn policy(mode: AutoInstallMode, tty: bool, env: bool, agent: bool) -> InteractionPolicy {
        InteractionPolicy {
            mode,
            stdin_is_tty: tty,
            env_noninteractive: env,
            agent,
            prompt_timeout: Duration::from_secs(30),
        }
    }

    static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

    /// Временный проект с `<checkbox>` — `missing = [light-fw-element-form]`,
    /// так что решение действительно выполняется (не ранний `Ok(true)`).
    /// Каталог уникален, чтобы параллельные тесты не пересекались.
    fn project_with_missing() -> PathBuf {
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("light_c2_{}_{}", std::process::id(), n));
        let _ = std::fs::create_dir_all(dir.join("templates"));
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"x\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        )
        .ok();
        std::fs::write(dir.join("templates").join("form.html"), "<checkbox />\n").ok();
        dir
    }

    // ─────────────────────── decide_interaction: таблица ───────────────────────

    #[test]
    fn decide_no_is_manual_only_explicit() {
        assert_eq!(
            decide_interaction(&policy(AutoInstallMode::No, true, false, false)),
            InteractionDecision::ManualOnly { explicit_no: true }
        );
    }

    #[test]
    fn decide_yes_is_install_now() {
        assert_eq!(
            decide_interaction(&policy(AutoInstallMode::Yes, false, true, true)),
            InteractionDecision::InstallNow
        );
    }

    #[test]
    fn decide_ask_tty_is_prompt() {
        assert_eq!(
            decide_interaction(&policy(AutoInstallMode::Ask, true, false, false)),
            InteractionDecision::Prompt {
                timeout: Duration::from_secs(30)
            }
        );
    }

    #[test]
    fn decide_ask_non_tty_is_manual_only() {
        assert_eq!(
            decide_interaction(&policy(AutoInstallMode::Ask, false, false, false)),
            InteractionDecision::ManualOnly { explicit_no: false }
        );
    }

    #[test]
    fn decide_ask_env_noninteractive_is_manual_only() {
        assert_eq!(
            decide_interaction(&policy(AutoInstallMode::Ask, true, true, false)),
            InteractionDecision::ManualOnly { explicit_no: false }
        );
    }

    #[test]
    fn decide_ask_agent_is_manual_only() {
        assert_eq!(
            decide_interaction(&policy(AutoInstallMode::Ask, true, false, true)),
            InteractionDecision::ManualOnly { explicit_no: false }
        );
    }

    // ─────────────────────────── env_noninteractive ──────────────────────────────

    #[test]
    fn env_noninteractive_truthy() {
        assert!(env_noninteractive(Some("1")));
        assert!(env_noninteractive(Some("true")));
        assert!(env_noninteractive(Some("TRUE")));
        assert!(env_noninteractive(Some(" True ")));
    }

    #[test]
    fn env_noninteractive_falsy() {
        assert!(!env_noninteractive(Some("0")));
        assert!(!env_noninteractive(Some("false")));
        assert!(!env_noninteractive(Some("")));
        assert!(!env_noninteractive(None));
    }

    // ─────────────────────────── install_fn вызовы ─────────────────────────────

    #[test]
    fn no_install_on_manual_only() {
        // Неинтерактивный Ask: install_fn не должен вызываться.
        let dir = project_with_missing();
        let mut calls = Vec::new();
        let mut install_fn = |name: &str| -> crate::Result<()> {
            calls.push(name.to_string());
            Ok(())
        };
        let mut prompt = |_names: &[String], _t: Duration| -> PromptAnswer {
            panic!("prompt не должен вызываться в ManualOnly");
        };
        let policy = policy(AutoInstallMode::Ask, false, false, false);
        let ready =
            ensure_components_present_with_policy(&dir, &mut install_fn, &policy, &mut prompt)
                .unwrap();
        assert!(!ready, "неинтерактивный Ask должен вернуть false");
        assert!(calls.is_empty(), "install_fn не должен быть вызван");
    }

    #[test]
    fn no_install_on_explicit_no() {
        let dir = project_with_missing();
        let mut calls = Vec::new();
        let mut install_fn = |name: &str| -> crate::Result<()> {
            calls.push(name.to_string());
            Ok(())
        };
        let mut prompt = |_names: &[String], _t: Duration| -> PromptAnswer {
            panic!("prompt не должен вызываться в ManualOnly");
        };
        let policy = policy(AutoInstallMode::No, true, false, false);
        let ready =
            ensure_components_present_with_policy(&dir, &mut install_fn, &policy, &mut prompt)
                .unwrap();
        assert!(!ready);
        assert!(
            calls.is_empty(),
            "install_fn не должен быть вызван при --no"
        );
    }

    #[test]
    fn install_fn_called_for_each_missing_on_install_now() {
        let dir = project_with_missing();
        let mut calls = Vec::new();
        let mut install_fn = |name: &str| -> crate::Result<()> {
            calls.push(name.to_string());
            Ok(())
        };
        let mut prompt = |_names: &[String], _t: Duration| -> PromptAnswer {
            panic!("prompt не должен вызываться в InstallNow");
        };
        let policy = policy(AutoInstallMode::Yes, false, false, false);
        let ready =
            ensure_components_present_with_policy(&dir, &mut install_fn, &policy, &mut prompt)
                .unwrap();
        assert!(ready);
        assert_eq!(calls, vec!["light-fw-element-form".to_string()]);
    }

    #[test]
    fn install_fn_called_on_prompt_yes() {
        let dir = project_with_missing();
        let mut calls = Vec::new();
        let mut install_fn = |name: &str| -> crate::Result<()> {
            calls.push(name.to_string());
            Ok(())
        };
        let mut prompt = |names: &[String], _t: Duration| -> PromptAnswer {
            assert!(!names.is_empty());
            PromptAnswer::Yes
        };
        let policy = policy(AutoInstallMode::Ask, true, false, false);
        let ready =
            ensure_components_present_with_policy(&dir, &mut install_fn, &policy, &mut prompt)
                .unwrap();
        assert!(ready);
        assert_eq!(calls, vec!["light-fw-element-form".to_string()]);
    }

    #[test]
    fn no_install_on_prompt_timeout() {
        let dir = project_with_missing();
        let mut calls = Vec::new();
        let mut install_fn = |name: &str| -> crate::Result<()> {
            calls.push(name.to_string());
            Ok(())
        };
        let mut prompt =
            |_names: &[String], _t: Duration| -> PromptAnswer { PromptAnswer::Timeout };
        let policy = policy(AutoInstallMode::Ask, true, false, false);
        let ready =
            ensure_components_present_with_policy(&dir, &mut install_fn, &policy, &mut prompt)
                .unwrap();
        assert!(!ready);
        assert!(
            calls.is_empty(),
            "install_fn не должен быть вызван при тайм-ауте"
        );
    }

    #[test]
    fn ready_when_nothing_missing() {
        let dir = std::env::temp_dir().join(format!("light_c2_empty_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"x\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        )
        .ok();
        let mut calls = Vec::new();
        let mut install_fn = |name: &str| -> crate::Result<()> {
            calls.push(name.to_string());
            Ok(())
        };
        let mut prompt = |_names: &[String], _t: Duration| -> PromptAnswer {
            panic!("prompt не должен вызываться");
        };
        let policy = policy(AutoInstallMode::Ask, false, false, false);
        let ready =
            ensure_components_present_with_policy(&dir, &mut install_fn, &policy, &mut prompt)
                .unwrap();
        assert!(ready, "если нет недостающих — проект готов");
        assert!(calls.is_empty());
    }
}
