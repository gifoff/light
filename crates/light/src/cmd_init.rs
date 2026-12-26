use std::path::PathBuf;

use light_fw_cli_core::init::{InitComponent, InitOptions, InitTemplate, apply};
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
    pub name: String,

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
}

/// Создаёт скелет нового проекта Light.
pub fn run(args: InitArgs) -> anyhow::Result<i32> {
    if args.headless && args.template.is_some() {
        eprintln!("light init: --headless и --template несовместимы (headless-проект без GUI)");
        return Ok(1);
    }

    let options = InitOptions {
        name: args.name,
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
