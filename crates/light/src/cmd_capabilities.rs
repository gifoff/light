//! ТЗ 0.25.0 S2.1 (D4): подкоманда `light capabilities` — машиночитаемый
//! (`--json`) и человекочитаемый отчёт о возможностях сборки CLI: версия,
//! платформа, фичи, протокол DevTools, подкоманды, session recorder.
//!
//! Работает вне проекта: не читает `Cargo.toml`/`light.config.json`, не ходит
//! в сеть и не зависит от запущенного приложения.

use clap::{Args, CommandFactory};
use light_fw_cli_core::capabilities::Capabilities;

/// Аргументы подкоманды `capabilities`.
#[derive(Args, Debug)]
pub struct CapabilitiesArgs {
    /// Выводить JSON (машиночитаемый формат).
    #[arg(long, default_value_t = false)]
    json: bool,
}

/// Собирает и печатает отчёт о возможностях CLI.
pub fn run(args: CapabilitiesArgs) -> anyhow::Result<i32> {
    use light_fw_cli_core::output::EXIT_OK;
    // Подкоманды берутся из clap-модели, а не захардкожено: `capabilities`
    // не дрейфует от списка подкоманд. Авто-`help` исключаем.
    let cli_commands: Vec<String> = crate::Cli::command()
        .get_subcommands()
        .filter(|c| c.get_name() != "help")
        .map(|c| c.get_name().to_owned())
        .collect();
    let caps = Capabilities::collect(cli_commands);
    if args.json {
        println!("{}", serde_json::to_string_pretty(&caps)?);
    } else {
        print!("{}", caps.render_text());
    }
    Ok(EXIT_OK)
}
