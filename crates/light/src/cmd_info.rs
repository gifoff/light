use std::path::PathBuf;

use light_fw_cli_core::component_info::ComponentInfoView;
use light_fw_cli_core::error::Error;
use light_fw_cli_core::fetch::{RegistryClient, RegistryVersion, RemoteRegistry};
use light_fw_cli_core::registry::ComponentRegistry;

/// Аргументы команды `light info`.
#[derive(clap::Args)]
pub struct InfoArgs {
    /// Имя крейта компонента (например, `light-fw-element-form`).
    pub name: String,

    /// Вывод в JSON-формате (для скриптов).
    #[arg(long)]
    pub json: bool,

    /// Каталог проекта (содержит `Cargo.toml`), для проверки совместимости
    /// с ядром.
    #[arg(long, default_value = ".")]
    pub path: PathBuf,

    /// Учитывать pre-release версии.
    #[arg(long)]
    pub pre: bool,

    /// Не обращаться к сети: только данные встроенного реестра.
    #[arg(long)]
    pub offline: bool,

    /// Обращаться к сети (переопределяет --offline/LIGHT_OFFLINE).
    #[arg(long)]
    pub online: bool,
}

/// Реестр без данных (офлайн-режим): все запросы возвращают «неизвестно».
struct OfflineRegistry;

impl RemoteRegistry for OfflineRegistry {
    fn latest_version_with(
        &self,
        _name: &str,
        _include_pre: bool,
    ) -> light_fw_cli_core::Result<Option<light_fw_cli_core::semver::Version>> {
        Ok(None)
    }

    fn owners(&self, _name: &str) -> light_fw_cli_core::Result<Vec<String>> {
        Ok(Vec::new())
    }

    fn versions(
        &self,
        _name: &str,
        _include_pre: bool,
    ) -> light_fw_cli_core::Result<Vec<RegistryVersion>> {
        Ok(Vec::new())
    }
}

/// Показывает метаданные компонента Light.
pub fn run(args: InfoArgs) -> anyhow::Result<i32> {
    let registry = ComponentRegistry::builtin();
    let project_root = &args.path;

    let offline = light_fw_cli_core::fetch::resolve_offline(
        args.offline,
        args.online,
        light_fw_cli_core::fetch::env_offline(),
    )
    .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    if offline {
        let view = ComponentInfoView::from_registry(
            &registry,
            &args.name,
            project_root,
            &OfflineRegistry,
            args.pre,
            "https://crates.io",
        )
        .ok_or_else(|| Error::ComponentNotFound(args.name.clone()))?;
        eprintln!("⚠️ --offline: только данные встроенного реестра (версия/размер из реестра)");
        return print_view(&view, args.json);
    }

    let (client, config_warning) = RegistryClient::from_project(project_root);
    if let Some(w) = config_warning {
        eprintln!("⚠️ {w}");
    }
    let registry_url = client.config().url.clone();

    // Известное встроенному реестру: локальные данные + remote-данные с
    // грациозным откатом при сетевых ошибках.
    if registry.by_name(&args.name).is_some() {
        match client.latest_version_with(&args.name, args.pre) {
            Ok(Some(_)) => {}
            _ => eprintln!(
                "⚠️ данные реестра недоступны (или крейт не опубликован) — \
                 вывод по встроенному реестру"
            ),
        }
        let view = match ComponentInfoView::from_registry(
            &registry,
            &args.name,
            project_root,
            &client,
            args.pre,
            &registry_url,
        ) {
            Some(view) => view,
            None => {
                // Не должно случиться: имя известно встроенному реестру.
                return Err(Error::ComponentNotFound(args.name.clone()).into());
            }
        };
        return print_view(&view, args.json);
    }

    // Неизвестно встроенному реестру: только данные удалённого реестра.
    match ComponentInfoView::from_remote(&args.name, &client, args.pre, &registry_url) {
        Some(view) => print_view(&view, args.json),
        None => Err(Error::ComponentNotFound(args.name.clone()).into()),
    }
}

/// Выводит вид компонента (текст или JSON).
fn print_view(view: &ComponentInfoView, json: bool) -> anyhow::Result<i32> {
    if json {
        println!("{}", serde_json::to_string_pretty(view)?);
        return Ok(0);
    }
    println!(
        "{} — {}",
        view.name,
        view.description.as_deref().unwrap_or("")
    );
    println!(
        "  Версия:        {}",
        view.version.as_deref().unwrap_or("неизвестно")
    );
    println!(
        "  Официальный:   {}",
        if view.official { "да" } else { "нет" }
    );
    if let Some(link) = &view.link {
        println!("  Ссылка:        {link}");
    }
    match view.compatible {
        Some(true) => {
            println!(
                "  Совместимо:    да (ядро проекта: {})",
                view.project_core.as_deref().unwrap_or("неизвестно")
            );
        }
        Some(false) => {
            println!(
                "  Совместимо:    нет (требуется ядро {}, в проекте: {})",
                view.required_core.as_deref().unwrap_or("?"),
                view.project_core.as_deref().unwrap_or("неизвестно")
            );
        }
        None => println!("  Совместимо:    неизвестно"),
    }
    if let Some(core) = &view.required_core {
        println!("  Требование:    ядро {core}");
    }
    if !view.light_features.is_empty() {
        println!("  Фичи light-fw: {}", view.light_features.join(", "));
    }
    if !view.elements.is_empty() {
        println!("  Элементы:      {}", view.elements.join(", "));
    }
    if !view.attributes.is_empty() {
        println!("  Атрибуты:      {}", view.attributes.join(", "));
    }
    if !view.directives.is_empty() {
        println!("  Директивы:     {}", view.directives.join(", "));
    }
    if !view.feature_hints.is_empty() {
        println!(
            "  Подсказки:     {}",
            light_fw_cli_core::search::render_feature_hints(&view.feature_hints)
        );
    }
    if let Some(size) = view.size_bytes {
        println!("  Размер:        {size} байт");
    }
    Ok(0)
}
