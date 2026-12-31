use std::path::PathBuf;

#[cfg(feature = "tui")]
use dialoguer::Select;
use light_fw_cli_core::compatibility::{core_matches, project_core_or_cli};
use light_fw_cli_core::fetch::{RegistryClient, RemoteRegistry};
use light_fw_cli_core::registry::ComponentRegistry;
use light_fw_cli_core::search::{
    FeatureHint, feature_hints_for, filter_by_prefix, is_already_installed, merge_builtin_matches,
    rank, render_feature_hints, truncate_description,
};
use light_fw_cli_core::search::{SearchOptions, SearchResult};
use serde::Serialize;

/// Аргументы команды `light search`.
#[derive(clap::Args)]
pub struct SearchArgs {
    /// Поисковый запрос (например, `datepicker`).
    pub query: String,

    /// Максимум результатов (по умолчанию 30).
    #[arg(long, default_value_t = 30)]
    pub limit: usize,

    /// Автоматически выбрать первый официальный компонент.
    #[arg(long)]
    pub yes: bool,

    /// Вывод в JSON-формате (для скриптов).
    #[arg(long)]
    pub json: bool,

    /// Учитывать pre-release версии (по умолчанию только stable).
    #[arg(long)]
    pub pre: bool,

    /// Не обращаться к сети: только pack/store/builtin результаты.
    #[arg(long)]
    pub offline: bool,

    /// Обращаться к сети (переопределяет --offline/LIGHT_OFFLINE).
    #[arg(long)]
    pub online: bool,

    /// Каталог проекта (содержит `Cargo.toml`), для проверки `already_installed`.
    #[arg(long, default_value = ".")]
    pub path: PathBuf,
}

/// Корневой объект JSON-вывода `--json`.
#[derive(Serialize)]
struct JsonOutput {
    query: String,
    registry: String,
    /// Режим поиска: включает ли pre-release версии.
    pre: bool,
    results: Vec<JsonResult>,
}

/// Один результат в JSON-выводе.
#[derive(Serialize)]
struct JsonResult {
    name: String,
    version: String,
    description: String,
    official: bool,
    downloads: u64,
    link: String,
    already_installed: bool,
    /// Фиче-подсказки из встроенного реестра (пустой массив для
    /// неизвестных крейтов). Аддитивно — существующие поля не меняются.
    feature_hints: Vec<FeatureHint>,
    /// Совместим ли с ядром проекта (`None` — неизвестно). Аддитивно.
    compatible: Option<bool>,
    /// Требование к ядру из встроенного реестра (`None` — неизвестно). Аддитивно.
    required_core: Option<String>,
    /// Фичи мета-крейта `light-fw` (пусто для неизвестных крейтов). Аддитивно.
    light_features: Vec<String>,
    /// Элементы, которые предоставляет компонент (пусто для неизвестных). Аддитивно.
    elements: Vec<String>,
    /// Атрибуты, которые предоставляет компонент (пусто для неизвестных). Аддитивно.
    attributes: Vec<String>,
    /// Директивы, которые предоставляет компонент (пусто для неизвестных). Аддитивно.
    directives: Vec<String>,
    /// Размер `.crate`-архива в байтах (`None` — неизвестно). Аддитивно.
    size_bytes: Option<u64>,
}

/// Результат расширенного поиска с метаданными: базовый [`SearchResult`]
/// плюс обогащение из встроенного реестра (совместимость, ядро, фичи, теги)
/// и удалённого реестра (размер архива). ТЗ 0.25.0 S2.6b-1.
#[derive(Debug, Clone)]
struct SearchResultEnriched {
    /// Базовый результат поиска.
    pub result: SearchResult,
    /// Совместим ли с ядром проекта (`None` — неизвестно).
    pub compatible: Option<bool>,
    /// Требование к ядру из встроенного реестра.
    pub required_core: Option<String>,
    /// Фичи мета-крейта `light-fw`.
    pub light_features: Vec<String>,
    /// Элементы, которые предоставляет компонент.
    pub elements: Vec<String>,
    /// Атрибуты, которые предоставляет компонент.
    pub attributes: Vec<String>,
    /// Директивы, которые предоставляет компонент.
    pub directives: Vec<String>,
    /// Размер `.crate`-архива в байтах.
    pub size_bytes: Option<u64>,
}

/// Ищет компоненты Light в настраиваемом реестре.
pub fn run(args: SearchArgs) -> anyhow::Result<i32> {
    let offline = light_fw_cli_core::fetch::resolve_offline(
        args.offline,
        args.online,
        light_fw_cli_core::fetch::env_offline(),
    )
    .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    if offline {
        let catalog = light_fw_cli_core::fetch::Catalog::discover(&args.path, true);
        let candidates = catalog.local_search(&args.query, args.limit)?;
        let registry = ComponentRegistry::builtin();
        let results: Vec<SearchResultEnriched> = candidates
            .into_iter()
            .map(|c| {
                let info = registry.by_name(&c.name);
                SearchResultEnriched {
                    result: SearchResult {
                        name: c.name.clone(),
                        version: c.version.to_string(),
                        description: String::new(),
                        official: info.is_some(),
                        downloads: 0,
                        link: match c.source {
                            light_fw_cli_core::fetch::SourceKind::Pack
                            | light_fw_cli_core::fetch::SourceKind::Store => String::new(),
                            _ => format!("https://crates.io/crates/{}", c.name),
                        },
                        already_installed: is_already_installed(&c.name, &args.path),
                    },
                    compatible: None,
                    required_core: info.map(|i| i.core_requirement.to_string()),
                    light_features: info.map(|i| i.light_features.clone()).unwrap_or_default(),
                    elements: info
                        .map(|i| i.provides.elements.clone())
                        .unwrap_or_default(),
                    attributes: info
                        .map(|i| i.provides.attributes.clone())
                        .unwrap_or_default(),
                    directives: info
                        .map(|i| i.provides.directives.clone())
                        .unwrap_or_default(),
                    size_bytes: None,
                }
            })
            .collect();
        if args.json {
            return print_json(&results, &args.query, "https://crates.io", args.pre);
        }
        if results.is_empty() {
            println!("Ничего не найдено (offline: pack/store/builtin).");
            return Ok(0);
        }
        for r in &results {
            println!("{} {} (offline)", r.result.name, r.result.version);
        }
        return Ok(0);
    }
    // Загружаем конфиг реестра из проекта.
    let (client, config_warning) = RegistryClient::from_project(&args.path);
    if let Some(w) = config_warning {
        eprintln!("⚠️ {w}");
    }
    let config = client.config().clone();

    let options = SearchOptions {
        query: args.query.clone(),
        limit: args.limit,
        yes: args.yes,
        json: args.json,
        include_pre: args.pre,
    };

    let results = execute_search(&client, &options, &args.path)?;
    // С2.6b-1: обогащение результатов метаданными (реестр + remote).
    let results = enrich_results(&client, &options, &args.path, &results);

    if args.json {
        return print_json(&results, &options.query, &config.url, options.include_pre);
    }

    if results.is_empty() {
        println!("Ничего не найдено. Попробуйте `light search <другой запрос>`.");
        return Ok(0);
    }

    if args.yes {
        return auto_select_official(&client, &results, &args.path, &options.query);
    }

    interactive_loop(&client, &results, &args.path)
}

/// Выполняет поиск: fetch → prefix filter → owners check → rank.
fn execute_search(
    client: &RegistryClient,
    options: &SearchOptions,
    project_root: &std::path::Path,
) -> anyhow::Result<Vec<SearchResult>> {
    let project_core_prerelease = project_core_or_cli(project_root)
        .map(|v| !v.pre.is_empty())
        .unwrap_or(false);
    let raw = match client.search_with_pre(&options.query, options.limit, options.include_pre) {
        Ok(raw) => merge_builtin_matches(
            &options.query,
            raw,
            options.include_pre,
            project_core_prerelease,
        ),
        // Network failure: fall back to builtin registry matches.
        Err(_) => merge_builtin_matches(
            &options.query,
            Vec::new(),
            options.include_pre,
            project_core_prerelease,
        ),
    };
    let filtered = filter_by_prefix(&raw);

    // Параллельная проверка owners (2s timeout, failure → official=false).
    let mut results: Vec<SearchResult> = Vec::with_capacity(filtered.len());
    for item in &filtered {
        let owners = client.owners(&item.name).unwrap_or_default();
        let official = owners.iter().any(|o| o == "gifoff");
        let installed = is_already_installed(&item.name, project_root);
        let link = if item.url.is_empty() {
            format!(
                "{}/crates/{}",
                client.config().url.trim_end_matches('/'),
                item.name
            )
        } else {
            item.url.clone()
        };
        results.push(SearchResult {
            name: item.name.clone(),
            version: item.version.clone(),
            description: truncate_description(item.description.as_deref()),
            official,
            downloads: item.downloads,
            link,
            already_installed: installed,
        });
    }

    Ok(rank(&results, &options.query))
}

/// S2.6b-1: обогащает результаты поиска метаданными из встроенного
/// реестра (совместимость с ядром проекта, `core`-требование, фичи, теги)
/// и удалённого реестра (размер `.crate`-архива для выбранной версии).
/// Сетевые ошибки — `None`/пусто, как и для неизвестных крейтов.
fn enrich_results(
    client: &RegistryClient,
    options: &SearchOptions,
    project_root: &std::path::Path,
    results: &[SearchResult],
) -> Vec<SearchResultEnriched> {
    let registry = ComponentRegistry::builtin();
    let project_core = project_core_or_cli(project_root);

    results
        .iter()
        .map(|r| {
            let info = registry.by_name(&r.name);
            let compatible = match (info, project_core.as_ref()) {
                (Some(i), Some(core)) => Some(core_matches(&i.core_requirement, core)),
                _ => None,
            };
            let size_bytes = client
                .versions(&r.name, options.include_pre)
                .unwrap_or_default()
                .into_iter()
                .find(|v| v.version.to_string() == r.version)
                .and_then(|v| v.crate_size);
            SearchResultEnriched {
                result: r.clone(),
                compatible,
                required_core: info.map(|i| i.core_requirement.to_string()),
                light_features: info.map(|i| i.light_features.clone()).unwrap_or_default(),
                elements: info
                    .map(|i| i.provides.elements.clone())
                    .unwrap_or_default(),
                attributes: info
                    .map(|i| i.provides.attributes.clone())
                    .unwrap_or_default(),
                directives: info
                    .map(|i| i.provides.directives.clone())
                    .unwrap_or_default(),
                size_bytes,
            }
        })
        .collect()
}

/// Печатает JSON-вывод.
fn print_json(
    results: &[SearchResultEnriched],
    query: &str,
    registry_url: &str,
    include_pre: bool,
) -> anyhow::Result<i32> {
    let json_out = JsonOutput {
        query: query.to_string(),
        registry: registry_url.to_string(),
        pre: include_pre,
        results: results
            .iter()
            .map(|r| JsonResult {
                name: r.result.name.clone(),
                version: r.result.version.clone(),
                description: r.result.description.clone(),
                official: r.result.official,
                downloads: r.result.downloads,
                link: r.result.link.clone(),
                already_installed: r.result.already_installed,
                feature_hints: feature_hints_for(&r.result.name),
                compatible: r.compatible,
                required_core: r.required_core.clone(),
                light_features: r.light_features.clone(),
                elements: r.elements.clone(),
                attributes: r.attributes.clone(),
                directives: r.directives.clone(),
                size_bytes: r.size_bytes,
            })
            .collect(),
    };
    let out = serde_json::to_string_pretty(&json_out)?;
    println!("{out}");
    Ok(0)
}

/// Ненормативный режим: автоматически выбирает первый официальный компонент.
///
/// S2.6b-1: учитываются только совместимые кандидаты — несовместимые
/// пропускаются полностью (без скачивания). Если совместимых кандидатов
/// нет вовсе — диагностика (exit 1), скачивание не начинается.
fn auto_select_official(
    client: &dyn RemoteRegistry,
    results: &[SearchResultEnriched],
    project_root: &std::path::Path,
    query: &str,
) -> anyhow::Result<i32> {
    use crate::cmd_search::cmd_search_internal::validate_and_report;

    // Только совместимые кандидаты: `compatible == Some(false)` пропущено.
    let compatible: Vec<&SearchResultEnriched> = results
        .iter()
        .filter(|r| r.compatible != Some(false))
        .collect();

    if compatible.is_empty() {
        // Совместимых кандидатов нет вовсе — диагностика, скачивание не начинаем.
        return Err(
            light_fw_cli_core::error::Error::NoCompatibleComponent(query.to_string()).into(),
        );
    }

    let first_official = compatible.iter().find(|r| r.result.official);
    match first_official {
        Some(r) => {
            let result = &r.result;
            println!("✓ Выбран {name} (официальный)", name = result.name);
            println!("  Версия: {}", result.version);
            println!("  Описание: {}", result.description);
            if let Some(core) = &r.required_core {
                match r.compatible {
                    Some(true) => println!("  Ядро: {core} (совместимо)"),
                    None => println!("  Ядро: {core} (совместимость неизвестна)"),
                    // Some(false) здесь недостижимо: отфильтровано выше.
                    Some(false) => {}
                }
            }
            // Фиче-подсказки из встроенного реестра (если есть).
            let hints = feature_hints_for(&result.name);
            if !hints.is_empty() {
                println!("  features: {}", render_feature_hints(&hints));
            }

            match validate_and_report(client, result, project_root) {
                Ok(meta) => {
                    println!(
                        "✅ {} v{} прошёл валидацию. Готов к установке (Этап 2).",
                        meta.crate_name, meta.version
                    );
                    Ok(0)
                }
                Err(ChoiceResult::Fatal(msg)) => {
                    eprintln!("❌ {} отклонён: {msg}", result.name);
                    Ok(1)
                }
                Err(ChoiceResult::Declined | ChoiceResult::WarningAcknowledged) => {
                    eprintln!(
                        "❌ {}: требуется интерактивное подтверждение. Запустите без --yes.",
                        result.name
                    );
                    Ok(1)
                }
            }
        }
        None => {
            eprintln!("Не найден ни один официальный компонент для запроса.");
            Ok(1)
        }
    }
}

/// Интерактивный цикл выбора компонентов.
/// `unreachable_code`/`unused_variables` под `not(tui)`: ранний возврат.
#[allow(unreachable_code, unused_variables)]
fn interactive_loop(
    client: &RegistryClient,
    initial_results: &[SearchResultEnriched],
    project_root: &std::path::Path,
) -> anyhow::Result<i32> {
    #[cfg(not(feature = "tui"))]
    return Err(anyhow::anyhow!(
        "interactive selection requires the `tui` feature; use --yes (non-interactive)"
    ));
    use crate::cmd_search::cmd_search_internal::validate_and_report;

    // Список ошибок по индексам (для повторного выбора ⛔).
    let mut error_cache: std::collections::HashMap<usize, String> =
        std::collections::HashMap::new();
    let current: Vec<SearchResultEnriched> = initial_results.to_vec();

    loop {
        // Строим строки для Select.
        let mut lines: Vec<String> = Vec::with_capacity(current.len());
        for (idx, r) in current.iter().enumerate() {
            let result = &r.result;
            let badge = if result.official { "✅" } else { "⬜" };
            let err_mark = if error_cache.contains_key(&idx) {
                " ⛔"
            } else {
                ""
            };
            let installed_mark = if result.already_installed {
                " (уже установлен)"
            } else {
                ""
            };
            let features_mark = {
                let hints = feature_hints_for(&result.name);
                if hints.is_empty() {
                    String::new()
                } else {
                    format!(" [{}]", render_feature_hints(&hints))
                }
            };
            // S2.6b-1: краткие подсказки совместимости, размера и тегов.
            let compat_mark = match r.compatible {
                Some(false) => format!(
                    " ⚠️ несовместимо (ядро {})",
                    r.required_core.as_deref().unwrap_or("?")
                ),
                _ => String::new(),
            };
            let size_mark = r
                .size_bytes
                .map(|s| format!(" ({} б)", human_size(s)))
                .unwrap_or_default();
            let tags_mark = {
                let mut parts = Vec::new();
                if !r.elements.is_empty() {
                    parts.push(format!("элементы: {}", r.elements.join(", ")));
                }
                if !r.attributes.is_empty() {
                    parts.push(format!("атрибуты: {}", r.attributes.join(", ")));
                }
                if !r.directives.is_empty() {
                    parts.push(format!("директивы: {}", r.directives.join(", ")));
                }
                if parts.is_empty() {
                    String::new()
                } else {
                    format!(" [{}]", parts.join("; "))
                }
            };
            lines.push(format!(
                "{badge} {} v{}{err_mark}{installed_mark}{features_mark}{compat_mark}{size_mark}{tags_mark}",
                result.name, result.version
            ));
        }

        // Добавляем "skip" как последний пункт.
        lines.push("(Пропустить — ничего не устанавливать)".into());

        let n = current.len();
        #[cfg(feature = "tui")]
        let selection = match Select::new()
            .with_prompt("Какой установить?")
            .items(&lines)
            .default(n) // default = skip
            .interact_opt()
        {
            Ok(Some(idx)) => idx,
            _ => {
                // Ctrl+C или Esc
                println!("Отменено.");
                return Ok(0);
            }
        };

        #[cfg(not(feature = "tui"))]
        let selection = n;
        if selection == n {
            // Skip
            println!("Ничего не установлено.");
            return Ok(0);
        }

        let chosen = current[selection].clone();

        // Если был кэшированный error для этого индекса — показываем сразу.
        if let Some(err_msg) = error_cache.get(&selection) {
            eprintln!("⛔ Ошибка при выборе {name}:", name = chosen.result.name);
            eprintln!("   {err_msg}");
            continue;
        }

        println!(
            "Загрузка {} v{}…",
            chosen.result.name, chosen.result.version
        );

        match validate_and_report(client, &chosen.result, project_root) {
            Ok(meta) => {
                println!(
                    "✓ Валидация пройдена: {} v{}",
                    meta.crate_name, meta.version
                );
                if !meta.provides_elements.is_empty() {
                    println!("  elements: {}", meta.provides_elements.join(", "));
                }
                if !meta.provides_attributes.is_empty() {
                    println!("  attributes: {}", meta.provides_attributes.join(", "));
                }
                if !meta.provides_directives.is_empty() {
                    println!("  directives: {}", meta.provides_directives.join(", "));
                }
                if !meta.requires_components.is_empty() {
                    println!("  requires: {}", meta.requires_components.join(", "));
                }
                // Фиче-подсказки из встроенного реестра (если есть).
                let hints = feature_hints_for(&chosen.result.name);
                if !hints.is_empty() {
                    println!("  features: {}", render_feature_hints(&hints));
                }
                println!("\nКомпонент готов к установке (Этап 2 — `light add`).");
                return Ok(0);
            }
            Err(ChoiceResult::WarningAcknowledged) => {
                // Пользователь подтвердил warning — продолжаем с этим же выбором.
                println!("✓ Принято. Компонент готов к установке (Этап 2 — `light add`).");
                return Ok(0);
            }
            Err(ChoiceResult::Declined) => {
                // N — возвращаемся к списку.
                println!("Выбор отклонён. Вернитесь к списку или пропустите.");
                continue;
            }
            Err(ChoiceResult::Fatal(msg)) => {
                error_cache.insert(selection, msg.clone());
                eprintln!("⛔ {msg}");
                continue;
            }
        }
    }
}

/// Человеческое чтение размера в байтах (для текстовых подсказок).
fn human_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} б")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} КБ", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} МБ", bytes as f64 / (1024.0 * 1024.0))
    }
}

mod cmd_search_internal {
    use super::{ChoiceResult, SearchResult};
    #[cfg(feature = "tui")]
    use dialoguer::Confirm;
    use light_fw_cli_core::fetch::RemoteRegistry;
    use light_fw_cli_core::metadata::ComponentMetadata;

    /// Валидирует выбранный компонент и обрабатывает warnings.
    #[allow(unreachable_code)]
    pub fn validate_and_report(
        client: &dyn RemoteRegistry,
        choice: &SearchResult,
        project_root: &std::path::Path,
    ) -> anyhow::Result<ComponentMetadata, ChoiceResult> {
        // ТЗ 0.25.0 S2.6a (C4): проверка совместимости по встроенному реестру
        // и конфигурации проекта ДО скачивания `.crate` (при несовместимости
        // `download_crate` не вызывается).
        let registry = light_fw_cli_core::registry::ComponentRegistry::builtin();
        if let Err(diag) = light_fw_cli_core::compatibility::precheck_search_selection(
            project_root,
            &choice.name,
            &registry,
        ) {
            return Err(ChoiceResult::Fatal(diag.to_string()));
        }
        let bytes = match client.download_crate(&choice.name, &choice.version) {
            Ok(b) => b,
            Err(e) => {
                return Err(ChoiceResult::Fatal(format!(
                    "Не удалось скачать {name}: {e}",
                    name = choice.name
                )));
            }
        };
        let toml_text = light_fw_cli_core::metadata::extract_cargo_toml(&bytes)
            .map_err(|e| ChoiceResult::Fatal(format!("Ошибка чтения архива: {e}")))?;
        let result = light_fw_cli_core::metadata::validate_metadata(&toml_text, &choice.name);
        match result {
            light_fw_cli_core::metadata::ValidationResult::Ok(meta) => Ok(meta),
            light_fw_cli_core::metadata::ValidationResult::Fatal(err) => {
                Err(ChoiceResult::Fatal(err.message().to_string()))
            }
            light_fw_cli_core::metadata::ValidationResult::Warning {
                metadata: _,
                warning,
            } => {
                let msg = warning.message();
                eprintln!("⚠️ {msg}");
                #[cfg(not(feature = "tui"))]
                return Err(ChoiceResult::Fatal(
                    "interactive prompt requires the `tui` feature; use --yes (non-interactive)"
                        .to_owned(),
                ));
                #[cfg(feature = "tui")]
                let confirmed = Confirm::new()
                    .with_prompt("Установить несмотря на предупреждение?")
                    .default(false)
                    .interact()
                    .map_err(|e| ChoiceResult::Fatal(format!("Ошибка ввода: {e}")))?;
                #[cfg(not(feature = "tui"))]
                let confirmed = false;
                if confirmed {
                    Err(ChoiceResult::WarningAcknowledged)
                } else {
                    Err(ChoiceResult::Declined)
                }
            }
        }
    }
}

/// Результат обработки выбранного компонента.
pub enum ChoiceResult {
    /// Фатальная ошибка — показываем и возвращаемся к списку.
    Fatal(String),
    /// Предупреждение подтверждено пользователем.
    WarningAcknowledged,
    /// Предупреждение отклонено — возвращаемся к списку.
    Declined,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// S3/T17: JSON-вывод содержит верхнеуровневое поле `"pre": bool`
    /// (аддитивно — старые поля не меняются).
    #[test]
    fn json_output_includes_pre_flag() {
        let results: Vec<JsonResult> = Vec::new();
        let json_out = JsonOutput {
            query: "foo".to_string(),
            registry: "https://crates.io".to_string(),
            pre: true,
            results,
        };
        let s = serde_json::to_string(&json_out).expect("serialize");
        let v: serde_json::Value = serde_json::from_str(&s).expect("parse");
        assert_eq!(
            v["pre"],
            serde_json::json!(true),
            "JSON-поле `pre` должно быть true: {s}"
        );
        assert_eq!(v["query"], serde_json::json!("foo"));
        assert!(v.get("registry").is_some());
        assert!(v.get("results").is_some());

        let json_out = JsonOutput {
            pre: false,
            ..json_out
        };
        let s = serde_json::to_string(&json_out).expect("serialize");
        let v: serde_json::Value = serde_json::from_str(&s).expect("parse");
        assert_eq!(
            v["pre"],
            serde_json::json!(false),
            "JSON-поле `pre` должно быть false: {s}"
        );
    }

    /// S4: JSON-вывод содержит аддитивное поле `feature_hints` (всегда
    /// массив; для неизвестных крейтов пустой). Существующие поля не меняются.
    #[test]
    fn json_output_includes_feature_hints() {
        let results = vec![JsonResult {
            name: "light-fw-ui".to_string(),
            version: "0.24.0".to_string(),
            description: "UI Widgets".to_string(),
            official: true,
            downloads: 0,
            link: "https://crates.io/crates/light-fw-ui".to_string(),
            already_installed: false,
            feature_hints: feature_hints_for("light-fw-ui"),
            compatible: Some(true),
            required_core: Some("^0.24".to_string()),
            light_features: vec!["widget-list".to_string()],
            elements: vec!["list".to_string()],
            attributes: Vec::new(),
            directives: Vec::new(),
            size_bytes: None,
        }];
        let json_out = JsonOutput {
            query: "ui".to_string(),
            registry: "https://crates.io".to_string(),
            pre: false,
            results,
        };
        let s = serde_json::to_string(&json_out).expect("serialize");
        let v: serde_json::Value = serde_json::from_str(&s).expect("parse");
        let hints = v["results"][0]["feature_hints"].as_array().expect("array");
        assert_eq!(hints.len(), 3, "три не-default фичи light-fw-ui");
        // Порядок по имени фичи (BTreeMap).
        assert_eq!(hints[0]["feature"], "widget-list");
        assert_eq!(
            hints[0]["command"],
            "light add light-fw-ui --features widget-list"
        );
        // Существующие поля на месте.
        assert_eq!(v["results"][0]["name"], "light-fw-ui");
        assert_eq!(v["results"][0]["version"], "0.24.0");
        assert_eq!(v["results"][0]["already_installed"], false);

        // Неизвестный крейт — пустой массив.
        let json_out = JsonOutput {
            results: vec![JsonResult {
                name: "light-fw-unknown".to_string(),
                version: "0.1.0".to_string(),
                description: "Unknown".to_string(),
                official: false,
                downloads: 0,
                link: "https://crates.io/crates/light-fw-unknown".to_string(),
                already_installed: false,
                feature_hints: Vec::new(),
                compatible: None,
                required_core: None,
                light_features: Vec::new(),
                elements: Vec::new(),
                attributes: Vec::new(),
                directives: Vec::new(),
                size_bytes: None,
            }],
            ..json_out
        };
        let s = serde_json::to_string(&json_out).expect("serialize");
        let v: serde_json::Value = serde_json::from_str(&s).expect("parse");
        assert!(
            v["results"][0]["feature_hints"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }

    /// ТЗ 0.25.0 S2.6a (C4): несовместимый компонент отсекается по встроенному
    /// реестру и Cargo.toml проекта ДО скачивания `.crate` — счётчик запросов
    /// загрузки остаётся 0, ошибка структурированная (what/why/action).
    #[test]
    fn incompatible_component_is_rejected_before_download() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct CountingRemote {
            downloads: Arc<AtomicUsize>,
        }
        impl RemoteRegistry for CountingRemote {
            fn download_crate(
                &self,
                _name: &str,
                _version: &str,
            ) -> light_fw_cli_core::Result<Vec<u8>> {
                self.downloads.fetch_add(1, Ordering::SeqCst);
                Err(light_fw_cli_core::error::Error::Offline(
                    "mock: download".to_string(),
                ))
            }
        }

        let registry = light_fw_cli_core::registry::ComponentRegistry::builtin();
        let info = registry
            .by_name("light-fw-element-form")
            .expect("bundled component");
        let required_minor = info.core_requirement.comparators[0].minor.unwrap_or(0);
        let old_core = format!("0.{}.0", required_minor.saturating_sub(1));
        let dir = std::env::temp_dir().join(format!(
            "light-s2.6a-search-predownload-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        std::fs::write(
            dir.join("Cargo.toml"),
            format!(
                "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
                 [dependencies]\nlight-fw = \"{old_core}\"\n"
            ),
        )
        .expect("write Cargo.toml");

        let downloads = Arc::new(AtomicUsize::new(0));
        let client = CountingRemote {
            downloads: Arc::clone(&downloads),
        };
        let choice = SearchResult {
            name: info.name.clone(),
            version: info.latest_version.to_string(),
            description: String::new(),
            official: true,
            downloads: 0,
            link: String::new(),
            already_installed: false,
        };
        let err = cmd_search_internal::validate_and_report(&client, &choice, &dir)
            .expect_err("должна быть Fatal-ошибка несовместимости");
        match err {
            ChoiceResult::Fatal(msg) => {
                assert!(msg.contains("несовместим"), "what: {msg}");
                assert!(msg.contains("Why:"), "why: {msg}");
                assert!(msg.contains("How to fix:"), "action: {msg}");
                assert!(msg.contains(&old_core), "текущее ядро: {msg}");
                assert!(
                    msg.contains(&info.core_requirement.to_string()),
                    "требуемое ядро: {msg}"
                );
            }
            _ => panic!("ожидался ChoiceResult::Fatal"),
        }
        assert_eq!(
            downloads.load(Ordering::SeqCst),
            0,
            "скачивание .crate не должно начинаться при несовместимости"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// S2.6b-1: `search --yes` учитывает только совместимые кандидаты.
    /// Если совместимых кандидатов нет вовсе — диагностика (что/почему/что
    /// делать) и скачивание не начинается (счётчик — 0).
    #[test]
    fn yes_no_compatible_candidates_is_diagnostic_without_download() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct CountingRemote {
            downloads: Arc<AtomicUsize>,
        }
        impl RemoteRegistry for CountingRemote {
            fn download_crate(
                &self,
                _name: &str,
                _version: &str,
            ) -> light_fw_cli_core::Result<Vec<u8>> {
                self.downloads.fetch_add(1, Ordering::SeqCst);
                Err(light_fw_cli_core::error::Error::Offline(
                    "mock: download".to_string(),
                ))
            }
        }

        let downloads = Arc::new(AtomicUsize::new(0));
        let client = CountingRemote {
            downloads: Arc::clone(&downloads),
        };

        let results = vec![SearchResultEnriched {
            result: SearchResult {
                name: "light-fw-element-form".to_string(),
                version: "0.24.0".to_string(),
                description: String::new(),
                official: true,
                downloads: 0,
                link: String::new(),
                already_installed: false,
            },
            compatible: Some(false),
            required_core: Some("^0.24".to_string()),
            light_features: Vec::new(),
            elements: Vec::new(),
            attributes: Vec::new(),
            directives: Vec::new(),
            size_bytes: None,
        }];

        let err = auto_select_official(&client, &results, std::path::Path::new("."), "form")
            .expect_err("совместимых кандидатов нет — ожидаю ошибку");
        let err = err
            .downcast_ref::<light_fw_cli_core::error::Error>()
            .expect("ошибка должна быть Error из ядра");
        assert_eq!(err.code(), "no_compatible_component");
        let diag = err.diagnostic();
        assert!(!diag.what.is_empty(), "what: {}", diag.what);
        assert!(!diag.why.is_empty(), "why: {}", diag.why);
        assert!(!diag.action.is_empty(), "action: {}", diag.action);
        assert_eq!(
            downloads.load(Ordering::SeqCst),
            0,
            "скачивание не должно начинаться при отсутствии совместимых кандидатов"
        );
    }

    /// S2.6b-1: `search --yes` пропускает несовместимого официального
    /// компонента и выбирает первый совместимый официальный; скачивание
    /// начинается только для выбранного.
    #[test]
    fn yes_skips_incompatible_in_favor_of_compatible() {
        use std::sync::Arc;
        use std::sync::Mutex;
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct CountingRemote {
            downloads: Arc<AtomicUsize>,
            names: Arc<Mutex<Vec<String>>>,
        }
        impl RemoteRegistry for CountingRemote {
            fn download_crate(
                &self,
                name: &str,
                _version: &str,
            ) -> light_fw_cli_core::Result<Vec<u8>> {
                self.downloads.fetch_add(1, Ordering::SeqCst);
                self.names.lock().unwrap().push(name.to_string());
                Err(light_fw_cli_core::error::Error::Offline(
                    "mock: download".to_string(),
                ))
            }
        }

        let downloads = Arc::new(AtomicUsize::new(0));
        let names = Arc::new(Mutex::new(Vec::new()));
        let client = CountingRemote {
            downloads: Arc::clone(&downloads),
            names: Arc::clone(&names),
        };

        let results = vec![
            SearchResultEnriched {
                result: SearchResult {
                    name: "light-fw-behavior-validation".to_string(),
                    version: "0.24.0".to_string(),
                    description: String::new(),
                    official: true,
                    downloads: 0,
                    link: String::new(),
                    already_installed: false,
                },
                compatible: Some(false),
                required_core: Some("^0.24".to_string()),
                light_features: Vec::new(),
                elements: Vec::new(),
                attributes: Vec::new(),
                directives: Vec::new(),
                size_bytes: None,
            },
            SearchResultEnriched {
                result: SearchResult {
                    name: "light-fw-element-form".to_string(),
                    version: "0.24.0".to_string(),
                    description: String::new(),
                    official: true,
                    downloads: 0,
                    link: String::new(),
                    already_installed: false,
                },
                compatible: Some(true),
                required_core: Some("^0.24".to_string()),
                light_features: Vec::new(),
                elements: Vec::new(),
                attributes: Vec::new(),
                directives: Vec::new(),
                size_bytes: None,
            },
        ];

        // Проект без Cargo.toml → ядро = версия CLI → совместимо с ^0.24.
        let dir = std::env::temp_dir().join(format!(
            "light-s2.6b-1-yes-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");

        // Выбранный совместимый компонент: precheck проходит, скачивание
        // инициируется (mock вернёт ошибку — это не важно для подсчёта).
        let _ = auto_select_official(&client, &results, &dir, "form");

        assert_eq!(
            downloads.load(Ordering::SeqCst),
            1,
            "скачивание должно попытаться только для совместимого компонента"
        );
        assert_eq!(
            names.lock().unwrap().as_slice(),
            &["light-fw-element-form"],
            "несовместимый компонент не должен быть скачан"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
