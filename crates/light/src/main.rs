use clap::Parser;

mod cmd_add;
mod cmd_build;
mod cmd_capabilities;
mod cmd_check;
#[cfg(feature = "dev")]
mod cmd_dev;
mod cmd_devtools;
mod cmd_doctor;
mod cmd_info;
mod cmd_init;
mod cmd_lock;
mod cmd_pack;
mod cmd_publish;
mod cmd_remove;
mod cmd_search;
mod cmd_store;
mod cmd_suggest;
mod cmd_update;
mod cmd_vendor;
mod interaction;
#[cfg(feature = "tui")]
mod prompt;

#[derive(Parser)]
#[command(name = "light", version, about = "Менеджер компонентов Light")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(clap::Subcommand)]
enum Command {
    /// Создать скелет нового проекта Light.
    Init(cmd_init::InitArgs),
    /// Проверить проект: используемые и отсутствующие компоненты.
    Check(cmd_check::CheckArgs),
    /// Подсказать, какие компоненты добавить.
    Suggest(cmd_suggest::SuggestArgs),
    /// Найти компоненты на crates.io.
    Search(cmd_search::SearchArgs),
    /// Показать метаданные компонента Light (встроенный реестр + crates.io).
    Info(cmd_info::InfoArgs),
    /// Диагностика окружения и проекта.
    Doctor(cmd_doctor::DoctorArgs),
    /// Установить компонент в проект.
    Add(cmd_add::AddArgs),
    /// Удалить компонент из проекта.
    Remove(cmd_remove::RemoveArgs),
    /// Показать возможности CLI (версия, платформа, протокол DevTools, команды).
    Capabilities(cmd_capabilities::CapabilitiesArgs),
    /// Сгенерировать или обновить `light.lock`.
    Lock(cmd_lock::LockArgs),
    /// Обновить компоненты до актуальных версий.
    Update(cmd_update::UpdateArgs),
    /// Скопировать исходники компонентов в `vendor/`.
    Vendor(cmd_vendor::VendorArgs),
    /// Опубликовать крейты воркспейса в crates.io.
    Publish(cmd_publish::PublishArgs),
    /// Signed deterministic component packs (build/inspect).
    Pack(cmd_pack::PackArgs),
    /// Local content-addressed store (list/verify/clean/path).
    Store(cmd_store::StoreArgs),
    /// Собрать приложение в release-режиме (`light build [ПУТЬ]`).
    Build(cmd_build::BuildArgs),
    /// Разработать приложение Light с горячей перезагрузкой и восстановлением
    /// состояния (`light dev [ПАКЕТ] [аргументы cargo…]`).
    #[cfg(feature = "dev")]
    Dev(cmd_dev::DevArgs),
    /// ТЗ 0.16.0: агентное управление DevTools по TCP (tree, layout, find,
    /// click, type, key, state, shot, session).
    Devtools(cmd_devtools::DevtoolsArgs),
}

/// Формат вывода отчёта.
#[derive(Clone, Copy, clap::ValueEnum)]
enum OutputFormat {
    Text,
    Json,
}

fn main() {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Init(args) => cmd_init::run(args),
        Command::Check(args) => cmd_check::run(args),
        Command::Suggest(args) => cmd_suggest::run(args),
        Command::Search(args) => cmd_search::run(args),
        Command::Info(args) => cmd_info::run(args),
        Command::Doctor(args) => cmd_doctor::run(args),
        Command::Add(args) => cmd_add::run(args),
        Command::Remove(args) => cmd_remove::run(args),
        Command::Lock(args) => cmd_lock::run(args),
        Command::Update(args) => cmd_update::run(args),
        Command::Vendor(args) => cmd_vendor::run(args),
        Command::Publish(args) => cmd_publish::run(args),
        Command::Pack(args) => cmd_pack::run(args),
        Command::Store(args) => cmd_store::run(args),
        Command::Build(args) => cmd_build::run(args),
        #[cfg(feature = "dev")]
        Command::Dev(args) => cmd_dev::run(args),
        Command::Devtools(args) => cmd_devtools::run(args),
        Command::Capabilities(args) => cmd_capabilities::run(args),
    };
    match result {
        Ok(code) => std::process::exit(code),
        Err(error) => {
            // ТЗ 0.25.0 S2.6a (C4): ключевые ошибки — через единый формат
            // «что → почему → что делать»; `what` сохраняет прежний текст.
            if let Some(e) = error.downcast_ref::<light_fw_cli_core::error::Error>() {
                eprintln!("{}", e.diagnostic());
            } else if let Some(e) =
                error.downcast_ref::<light_fw_cli_core::devtools::DevtoolsError>()
            {
                eprintln!("{}", e.diagnostic());
            } else {
                eprintln!("{error}");
            }
            std::process::exit(light_fw_cli_core::output::EXIT_ERROR);
        }
    }
}
