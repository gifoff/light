use std::path::PathBuf;

use dialoguer::Select;
use light_fw_cli_core::fetch::{RegistryClient, RemoteRegistry};
use light_fw_cli_core::search::{
    FeatureHint, feature_hints_for, filter_by_prefix, is_already_installed, rank,
    render_feature_hints, truncate_description,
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
}

/// Ищет компоненты Light в настраиваемом реестре.
pub fn run(args: SearchArgs) -> anyhow::Result<i32> {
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

    if args.json {
        return print_json(&results, &options.query, &config.url, options.include_pre);
    }

    if results.is_empty() {
        println!("Ничего не найдено. Попробуйте `light search <другой запрос>`.");
        return Ok(0);
    }

    if args.yes {
        return auto_select_official(&client, &results, &args.path);
    }

    interactive_loop(&client, &results, &args.path)
}

/// Выполняет поиск: fetch → prefix filter → owners check → rank.
fn execute_search(
    client: &RegistryClient,
    options: &SearchOptions,
    project_root: &std::path::Path,
) -> anyhow::Result<Vec<SearchResult>> {
    let raw = client.search_with_pre(&options.query, options.limit, options.include_pre)?;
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

/// Печатает JSON-вывод.
fn print_json(
    results: &[SearchResult],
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
                name: r.name.clone(),
                version: r.version.clone(),
                description: r.description.clone(),
                official: r.official,
                downloads: r.downloads,
                link: r.link.clone(),
                already_installed: r.already_installed,
                feature_hints: feature_hints_for(&r.name),
            })
            .collect(),
    };
    let out = serde_json::to_string_pretty(&json_out)?;
    println!("{out}");
    Ok(0)
}

/// Ненормативный режим: автоматически выбирает первый официальный компонент.
fn auto_select_official(
    client: &RegistryClient,
    results: &[SearchResult],
    project_root: &std::path::Path,
) -> anyhow::Result<i32> {
    use crate::cmd_search::cmd_search_internal::validate_and_report;

    let first_official = results.iter().find(|r| r.official);
    match first_official {
        Some(r) => {
            println!("✓ Выбран {name} (официальный)", name = r.name);
            println!("  Версия: {}", r.version);
            println!("  Описание: {}", r.description);
            // Фиче-подсказки из встроенного реестра (если есть).
            let hints = feature_hints_for(&r.name);
            if !hints.is_empty() {
                println!("  features: {}", render_feature_hints(&hints));
            }

            match validate_and_report(client, r, project_root) {
                Ok(meta) => {
                    println!(
                        "✅ {} v{} прошёл валидацию. Готов к установке (Этап 2).",
                        meta.crate_name, meta.version
                    );
                    Ok(0)
                }
                Err(ChoiceResult::Fatal(msg)) => {
                    eprintln!("❌ {} отклонён: {msg}", r.name);
                    Ok(1)
                }
                Err(ChoiceResult::Declined | ChoiceResult::WarningAcknowledged) => {
                    eprintln!(
                        "❌ {}: требуется интерактивное подтверждение. Запустите без --yes.",
                        r.name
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
fn interactive_loop(
    client: &RegistryClient,
    initial_results: &[SearchResult],
    project_root: &std::path::Path,
) -> anyhow::Result<i32> {
    use crate::cmd_search::cmd_search_internal::validate_and_report;

    // Список ошибок по индексам (для повторного выбора ⛔).
    let mut error_cache: std::collections::HashMap<usize, String> =
        std::collections::HashMap::new();
    let current: Vec<SearchResult> = initial_results.to_vec();

    loop {
        // Строим строки для Select.
        let mut lines: Vec<String> = Vec::with_capacity(current.len());
        for (idx, r) in current.iter().enumerate() {
            let badge = if r.official { "✅" } else { "⬜" };
            let err_mark = if error_cache.contains_key(&idx) {
                " ⛔"
            } else {
                ""
            };
            let installed_mark = if r.already_installed {
                " (уже установлен)"
            } else {
                ""
            };
            let features_mark = {
                let hints = feature_hints_for(&r.name);
                if hints.is_empty() {
                    String::new()
                } else {
                    format!(" [{}]", render_feature_hints(&hints))
                }
            };
            lines.push(format!(
                "{badge} {} v{}{err_mark}{installed_mark}{features_mark}",
                r.name, r.version
            ));
        }

        // Добавляем "skip" как последний пункт.
        lines.push("(Пропустить — ничего не устанавливать)".into());

        let n = current.len();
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

        if selection == n {
            // Skip
            println!("Ничего не установлено.");
            return Ok(0);
        }

        let chosen = current[selection].clone();

        // Если был кэшированный error для этого индекса — показываем сразу.
        if let Some(err_msg) = error_cache.get(&selection) {
            eprintln!("⛔ Ошибка при выборе {name}:", name = chosen.name);
            eprintln!("   {err_msg}");
            continue;
        }

        println!("Загрузка {} v{}…", chosen.name, chosen.version);

        match validate_and_report(client, &chosen, project_root) {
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
                let hints = feature_hints_for(&chosen.name);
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

mod cmd_search_internal {
    use super::{ChoiceResult, SearchResult};
    use dialoguer::Confirm;
    use light_fw_cli_core::fetch::RemoteRegistry;
    use light_fw_cli_core::metadata::ComponentMetadata;

    /// Валидирует выбранный компонент и обрабатывает warnings.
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
                let confirmed = Confirm::new()
                    .with_prompt("Установить несмотря на предупреждение?")
                    .default(false)
                    .interact()
                    .map_err(|e| ChoiceResult::Fatal(format!("Ошибка ввода: {e}")))?;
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
}
