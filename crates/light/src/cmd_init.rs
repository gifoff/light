use std::path::PathBuf;

use light_fw_cli_core::init::{InitComponent, InitOptions, InitTemplate, apply, update_agents};
use light_fw_cli_core::process::SystemRunner;

fn parse_component(value: &str) -> Result<InitComponent, String> {
    InitComponent::parse(value).map_err(|error| error.to_string())
}

fn parse_template(value: &str) -> Result<InitTemplate, String> {
    InitTemplate::parse(value).map_err(|error| error.to_string())
}

/// Аргументы команды `light init`.
#[derive(clap::Args)]
pub struct InitArgs {
    /// Имя нового проекта (оно же имя крейта).
    #[arg(required_unless_present = "update_agents")]
    pub name: Option<String>,

    /// Каталог проекта (по умолчанию — `./<имя>`).
    #[arg(long, value_name = "PATH")]
    pub path: Option<PathBuf>,

    /// Не создавать `.gitignore` и `light.lock`; остальной скелет создаётся
    /// как обычно (`Cargo.toml`, `src/main.rs`, `.cargo/config.toml`,
    /// `light.config.json`, `AGENTS.md`, `templates/...`). Для `--headless`
    /// набор свой (без GUI-файлов).
    #[arg(long)]
    pub minimal: bool,

    /// Подключить компонент (`form`, `validation`). Можно указывать несколько раз.
    #[arg(long = "with", value_name = "COMPONENT", value_parser = parse_component)]
    pub with: Vec<InitComponent>,

    /// Готовый пример: `counter`, `todo` или `calculator`.
    #[arg(long, value_name = "TEMPLATE", value_parser = parse_template)]
    pub template: Option<InitTemplate>,

    /// ТЗ 0.21.0: headless-проект (для AI-агентов и serverless-скриптов):
    /// проект зависит только от `light-fw-core` (default-features = false) —
    /// без winit/window; `main.rs` содержит пример с `Property` + `watch`;
    /// не создаются `templates/` и `light.config.json`.
    #[arg(long, default_value_t = false)]
    pub headless: bool,

    /// Не обращаться к сети.
    #[arg(long)]
    pub offline: bool,

    /// Обращаться к сети (переопределяет --offline/LIGHT_OFFLINE).
    #[arg(long)]
    pub online: bool,

    /// Обновить `AGENTS.md` в существующем проекте по текущим шаблонам CLI;
    /// проект определяется `--path`, иначе позиционным `ИМЯ` как каталог,
    /// иначе текущий каталог.
    #[arg(long)]
    pub update_agents: bool,
}

/// Создаёт скелет нового проекта Light.
pub fn run(args: InitArgs) -> anyhow::Result<i32> {
    let _offline = light_fw_cli_core::fetch::resolve_offline(
        args.offline,
        args.online,
        light_fw_cli_core::fetch::env_offline(),
    )
    .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    if _offline {
        eprintln!("light: --offline: init uses local templates; chain applies via add/build/dev");
    }
    if args.update_agents {
        if args.template.is_some() || !args.with.is_empty() || args.minimal || args.headless {
            eprintln!(
                "light init: --update-agents несовместим с --template, --with, --minimal и --headless"
            );
            return Ok(1);
        }
        let root = match args.path {
            Some(path) => path,
            None => match args.name {
                Some(name) => PathBuf::from(name),
                None => std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            },
        };
        match update_agents(&root) {
            Ok(report) => {
                if report.updated {
                    println!("AGENTS.md обновлён: {}", report.path.display());
                } else {
                    println!("AGENTS.md актуален: {}", report.path.display());
                }
                Ok(0)
            }
            Err(error) => {
                eprintln!("light init: {error}");
                Ok(1)
            }
        }
    } else {
        let name = args.name.clone().unwrap_or_default();
        if args.headless && args.template.is_some() {
            eprintln!("light init: --headless и --template несовместимы (headless-проект без GUI)");
            return Ok(1);
        }
        let options = InitOptions {
            name,
            path: args.path,
            minimal: args.minimal,
            components: args.with,
            template: args.template,
            headless: args.headless,
        };
        let report = apply(&SystemRunner, &options)?;
        print!("{}", report.to_text());
        Ok(0)
    }
}
