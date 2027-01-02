//! Политика подтверждения `light add` до resolve.
//!
//! Чистая функция: не читает TTY/окружение — вызывающий CLI слой вычисляет
//! `can_prompt` и передаёт его сюда. Проверка идёт до `plan_add`, чтобы в
//! неинтерактивном режиме (CI/пайп) пользователь видел подсказку про
//! `--yes`/`--force`, а не ошибку resolve (`Offline`/`ComponentNotFound`).

use super::types::AddOptions;
use crate::error::{Error, Result};

/// Проверяет, что подтверждение добавления возможно до resolve.
///
/// Подтверждение требуется, если не заданы `--yes`, `--force` и `--dry-run`.
/// Если оно требуется и `can_prompt` равен `false`, возвращается
/// [`Error::NonInteractive`] с указанием `--yes` (или `--force`) и, для
/// `--offline`, локальной доступности компонента (`workspace`/`vendor/`) или
/// `--online`. Если `can_prompt` равен `true`, интерактивный промпт остаётся
/// в CLI после `plan_add`.
pub fn confirm_policy(opts: &AddOptions, can_prompt: bool) -> Result<()> {
    if opts.yes || opts.force || opts.dry_run || can_prompt {
        return Ok(());
    }
    let message = if opts.offline {
        "неинтерактивный режим: подтверждение добавления требует --yes (или --force) \
         до resolve; для --offline компонент должен уже быть доступен локально \
         (workspace/vendor/) или используйте --online; пример: \
         `light add <компонент> --yes --offline` или `light add <компонент> --yes --online`"
            .to_string()
    } else {
        "неинтерактивный режим: подтверждение добавления требует --yes (или --force) \
         до resolve; пример: `light add <компонент> --yes`"
            .to_string()
    };
    Err(Error::NonInteractive(message))
}
