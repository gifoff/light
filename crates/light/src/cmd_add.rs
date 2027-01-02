use std::io::{IsTerminal, Write};
use std::path::PathBuf;

use light_fw_cli_core::add::{AddOptions, apply_add, confirm_policy, plan_add};
use light_fw_cli_core::error::Error;
use light_fw_cli_core::process::SystemRunner;

/// Аргументы команды `light add`.
#[derive(Clone, clap::Args)]
pub struct AddArgs {
    /// Имя компонента (например, `light-fw-element-form`).
    pub component: String,

    /// Каталог проекта (содержит `Cargo.toml`).
    #[arg(default_value = ".")]
    pub path: PathBuf,

    /// Явная версия компонента.
    #[arg(long)]
    pub version: Option<String>,

    /// Не задавать вопросов.
    #[arg(long, short)]
    pub yes: bool,

    /// Показать план и не менять проект.
    #[arg(long)]
    pub dry_run: bool,

    /// Не обращаться к сети.
    #[arg(long)]
    pub offline: bool,

    /// Обращаться к сети (переопределяет --offline/LIGHT_OFFLINE).
    #[arg(long)]
    pub online: bool,

    /// Фича, к которой привязать зависимость (по умолчанию — имя без `light-`).
    #[arg(long)]
    pub feature: Option<String>,

    /// Фичи самого добавляемого крейта (через запятую или несколько раз).
    #[arg(long, value_delimiter = ',')]
    pub features: Vec<String>,

    /// Не запускать `cargo check` после установки.
    #[arg(long)]
    pub no_verify: bool,

    /// Разрешить «вытеснение» уже установленного компонента при конфликте по
    /// тегам элемента (`provides.elements`). Приоритет фиксируется в секции
    /// `[plugins]` файла `light.lock`.
    #[arg(long)]
    pub force: bool,

    /// Разрешить автоматический выбор pre-release версии (по умолчанию stable).
    #[arg(long)]
    pub pre: bool,
}

/// Устанавливает компонент в проект.
///
/// Этап 2 Plugin API: при конфликте по тегам элементной разметки CLI
/// предлагает интерактивно выбрать (1/2) или сразу `--force`/`--yes`.
/// Повторный вызов [`try_add`] с `force=true` — наш путь.
pub fn run(args: AddArgs) -> anyhow::Result<i32> {
    let err = match try_add(&args) {
        Ok(code) => return Ok(code),
        Err(e) => e,
    };
    if let Some(Error::Conflict {
        tag,
        existing_crate,
        new_crate,
    }) = err.downcast_ref::<Error>()
    {
        resolve_conflict_interactively(&args, tag, existing_crate, new_crate)
    } else {
        Err(err)
    }
}

/// Основной поток работы `light add`. Отдельно от [`run`] для повторяемости
/// при повторе с `--force` (см. [`resolve_conflict_interactively`]).
fn try_add(args: &AddArgs) -> anyhow::Result<i32> {
    let opts = AddOptions {
        version: args.version.clone(),
        yes: args.yes,
        dry_run: args.dry_run,
        offline: light_fw_cli_core::fetch::resolve_offline(
            args.offline,
            args.online,
            light_fw_cli_core::fetch::env_offline(),
        )
        .map_err(|e| anyhow::anyhow!(e.to_string()))?,
        feature: args.feature.clone(),
        features: args.features.clone(),
        no_verify: args.no_verify,
        force: args.force,
        // Явная `--version` имеет приоритет над `--pre`: `include_pre` влияет
        // только на автоматический выбор из реестра (см. `plan_add_with_catalog`).
        include_pre: args.pre,
        // ТЗ 0.17.2: ручной `light add` никогда не отключает дефолтные фичи
        // `light-fw`; прописываем явно, чтобы опция была видимой в месте вызова.
        default_features: true,
    };

    // Конфликт `--offline` + `--online` уже проверен в `resolve_offline`
    // выше (порядок сохранён); политика подтверждения — до `plan_add` (resolve).
    #[cfg(feature = "tui")]
    let can_prompt = std::io::stdin().is_terminal()
        && !light_fw_cli_core::check::env_noninteractive(
            std::env::var("LIGHT_NONINTERACTIVE").ok().as_deref(),
        );
    #[cfg(not(feature = "tui"))]
    let can_prompt = false;
    confirm_policy(&opts, can_prompt)?;

    let plan = plan_add(&args.path, &args.component, &opts)?;
    print!("{}", plan.to_text());

    if plan.already_installed {
        println!(
            "Компонент {} уже установлен (версия {}).",
            plan.component.name, plan.component.version
        );
        // Если фич и provides не нужно добавлять — ничего не меняем (идемпотентность).
        if plan.crate_features.is_empty() && plan.provides_elements.is_empty() {
            return Ok(0);
        }
    }

    if opts.dry_run {
        println!("(dry-run: изменения не применены)");
        return Ok(0);
    }

    if !opts.yes && !opts.force {
        #[cfg(not(feature = "tui"))]
        return Err(anyhow::anyhow!(
            "interactive prompt requires the `tui` feature; use --yes or --force (non-interactive)"
        ));
        #[cfg(feature = "tui")]
        let prompt = if plan.already_installed && plan.crate_features.is_empty() {
            format!(
                "Синхронизировать provides {} для {}?",
                plan.provides_elements.join(", "),
                plan.component.name
            )
        } else if plan.already_installed {
            format!(
                "Добавить фичи `{}`{} к {}?",
                plan.crate_features.join(", "),
                if !plan.provides_elements.is_empty() {
                    format!(" и provides {}", plan.provides_elements.join(", "))
                } else {
                    String::new()
                },
                plan.component.name
            )
        } else {
            format!(
                "Добавить {} в фичу `{}`?",
                plan.component.name, plan.feature
            )
        };
        #[cfg(feature = "tui")]
        let confirmed = crate::prompt::confirm(prompt, true, "--yes или --force")?;
        #[cfg(feature = "tui")]
        if !confirmed {
            println!("Отменено.");
            return Ok(0);
        }
    }

    let outcome = apply_add(&args.path, &SystemRunner, &plan, &opts)?;
    if plan.already_installed && plan.crate_features.is_empty() {
        println!(
            "✓ provides синхронизированы для {}{}",
            plan.component.name,
            if outcome.verified {
                ", сборка проверена"
            } else {
                " (без проверки сборки)"
            }
        );
    } else if plan.already_installed {
        println!(
            "✓ Фичи {} добавлены к {}{}",
            plan.crate_features.join(", "),
            plan.component.name,
            if outcome.verified {
                ", сборка проверена"
            } else {
                " (без проверки сборки)"
            }
        );
    } else {
        println!(
            "✓ {} добавлен (фича `{}`){}",
            outcome.component.name,
            outcome.feature,
            if outcome.verified {
                ", сборка проверена"
            } else {
                " (без проверки сборки)"
            }
        );
    }
    if !outcome.provides_added.is_empty() {
        println!("  provides: {}", outcome.provides_added.join(", "));
    }
    for extra in &outcome.added_components {
        println!("  также добавлен {extra}");
    }
    // Этап 2 Plugin API: сообщаем о применении приоритетов из [plugins].
    for (tag, winner) in &plan.plugin_priorities {
        println!("  приоритет: {tag} → {winner} (зафиксировано в light.lock)");
    }
    Ok(0)
}

/// Этап 2 Plugin API: обработка [`Error::Conflict`] при конфликте по тегам.
///
/// - **TTY**: интерактивный выбор 1/2 — «Оставить» / «Использовать новый».
///   «Оставить» → exit 0 без изменений; «Использовать новый» → повтор с
///   `force: true` (приоритет пишется в `[plugins]` `light.lock`).
/// - **Не-TTY** (CI, пайп, скрипты): ошибка с инструкцией (добавить `--force`
///   или запустить интерактивно) → exit 1.
///
/// Если `existing_crate == new_crate` (конфликт по версии повторного `add`) —
/// возвращаем ошибку с тем же текстом из `tag` (это не элементный конфликт).
fn resolve_conflict_interactively(
    args: &AddArgs,
    tag: &str,
    existing_crate: &str,
    new_crate: &str,
) -> anyhow::Result<i32> {
    // Повторный `add` с неверной версией: диагностика уже в `tag`.
    if existing_crate == new_crate {
        eprintln!("⚠️ {tag}");
        eprintln!(
            "   Запустите `light add {component} --version <версия>` с текущей \
             версией или без `--version`.",
            component = args.component
        );
        return Err(anyhow::anyhow!("{tag}"));
    }
    eprintln!("⚠️ Конфликт: тег `{tag}` уже предоставлен компонентом `{existing_crate}`.");
    eprintln!("   Новый компонент `{new_crate}` тоже предоставляет `{tag}`.");
    // Быстрый выход: уже указали --force или --yes — повтор сразу с force.
    if args.force || args.yes {
        eprintln!("   Продолжаю с --force (приоритет будет записан в light.lock).");
        let mut retry = args.clone();
        retry.force = true;
        return try_add(&retry);
    }
    if !std::io::stdin().is_terminal() {
        eprintln!(
            "   В неинтерактивном режиме добавьте `--force`, если хотите \
             использовать `{new_crate}` вместо `{existing_crate}`."
        );
        return Err(anyhow::anyhow!(
            "конфликт по тегу `{tag}`: выберите --force (использовать новый) \
             или запустите интерактивно"
        ));
    }
    eprintln!("   Какой использовать? [1/2]:");
    eprintln!("     1. Оставить текущий (отменить установку)");
    eprintln!("     2. Использовать новый ({new_crate}) -- записать приоритет в light.lock");
    loop {
        print!("   Ваш выбор: ");
        std::io::stdout().flush()?;
        let mut line = String::new();
        std::io::stdin().read_line(&mut line)?;
        match line.trim() {
            "1" => {
                println!("Отменено. Проект не изменён.");
                return Ok(0);
            }
            "2" => {
                let mut retry = args.clone();
                retry.force = true;
                return try_add(&retry);
            }
            other => eprintln!("   Неверный ввод `{other}`, попробуйте снова (1 или 2)."),
        }
    }
}
