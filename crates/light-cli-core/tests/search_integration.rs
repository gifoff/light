//! Интеграционные тесты `light search` через wiremock.
//!
//! Тестируют: ранжирование (официальные > имя-в-описании > загрузки),
//! prefix-фильтрацию, owners-проверку, download + validate.
//!
//! Запускаются только с фичей `network` (нужен reqwest для реальных
//! HTTP-запросов к wiremock-серверу):
//! ```bash
//! cargo test -p light-fw-cli-core --test search_integration --features network
//! ```

#![cfg(feature = "network")]

use light_fw_cli_core::fetch::{RegistryClient, RemoteRegistry};
use light_fw_cli_core::registry_config::RegistryConfig;
use light_fw_cli_core::search::{SearchResult, filter_by_prefix, rank, truncate_description};
use wiremock::matchers::{method, path, path_regex};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Строит tar.gz архив с `Cargo.toml` внутри.
fn crate_bytes(cargo_toml: &str) -> Vec<u8> {
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use std::io::Write;

    let mut builder = tar::Builder::new(Vec::new());
    let mut header = tar::Header::new_gnu();
    let name = "light-widget-datepicker-0.20.0/Cargo.toml";
    header.set_path(name).expect("set path");
    header.set_size(cargo_toml.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    builder
        .append(&header, cargo_toml.as_bytes())
        .expect("append");
    let tar_bytes = builder.into_inner().expect("into inner");

    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&tar_bytes).expect("write all");
    encoder.finish().expect("finish")
}

/// Создаёт RegistryConfig с указанными URL.
fn test_config(base: &str, download: &str) -> RegistryConfig {
    RegistryConfig {
        url: base.to_string(),
        download_url: download.to_string(),
        docs_url: "https://docs.rs".to_string(),
        source: light_fw_cli_core::registry_config::ConfigSource::Builtin,
    }
}

/// sha256 архива (hex, нижний регистр) — как в crates.io API
/// (`version.checksum`).
fn checksum_of(archive: &[u8]) -> String {
    use sha2::{Digest, Sha256};

    let mut hasher = Sha256::new();
    hasher.update(archive);
    hex::encode(hasher.finalize())
}

/// Монтирует version API (`/api/v1/crates/<name>/<version>`) с checksum
/// архива.
async fn mount_version_api(server: &MockServer, name: &str, version: &str, checksum: &str) {
    Mock::given(method("GET"))
        .and(path(format!("/api/v1/crates/{name}/{version}")))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Content-Type", "application/json")
                .set_body_string(
                    serde_json::json!({ "version": { "checksum": checksum } }).to_string(),
                ),
        )
        .mount(server)
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn search_ranking_official_first() {
    let server = MockServer::start().await;

    // Search API: возвращаем 3 результата.
    let search_body = serde_json::json!({
        "crates": [
            {
                "name": "light-widget-alpha",
                "max_version": "1.0.0",
                "newest_version": "1.0.0",
                "max_stable_version": "1.0.0",
                "description": "Alpha widget for Light forms",
                "downloads": 5000
            },
            {
                "name": "light-widget-beta",
                "max_version": "1.0.0",
                "newest_version": "1.0.0",
                "max_stable_version": "1.0.0",
                "description": "A component called light-widget-beta",
                "downloads": 100
            },
            {
                "name": "light-widget-gamma",
                "max_version": "1.0.0",
                "newest_version": "1.0.0",
                "max_stable_version": "1.0.0",
                "description": "Gamma widget, no name in description",
                "downloads": 9999
            }
        ]
    })
    .to_string();

    Mock::given(method("GET"))
        .and(path("/api/v1/crates"))
        .respond_with(ResponseTemplate::new(200).set_body_string(search_body))
        .mount(&server)
        .await;

    // Owners API: alpha → gifoff (official), beta/gamma → none.
    Mock::given(method("GET"))
        .and(path_regex(r"/api/v1/crates/light-widget-alpha/owners.*"))
        .respond_with(
            ResponseTemplate::new(200).set_body_string(r#"{"users":[{"login":"gifoff"}]}"#),
        )
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path_regex(r"/api/v1/crates/light-widget-beta/owners.*"))
        .respond_with(ResponseTemplate::new(200).set_body_string(r#"{"users":[]}"#))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path_regex(r"/api/v1/crates/light-widget-gamma/owners.*"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;

    // RegistryClient использует reqwest::blocking (создаёт свой runtime).
    // В async-контексте drop этого runtime pan'ит. Выносим все sync-вызовы
    // в spawn_blocking, чтобы они выполнялись на отдельном worker-thread.
    let uri = server.uri();
    let raw = {
        let u = uri.clone();
        tokio::task::spawn_blocking(move || {
            let config = test_config(&u, &u);
            let client = RegistryClient::new(config);
            client.search("widget", 30).expect("search")
        })
        .await
        .expect("spawn_blocking join")
    };
    let filtered = filter_by_prefix(&raw);
    assert_eq!(filtered.len(), 3, "all three should pass prefix filter");

    // Build SearchResult items with official flags from owners check.
    // Owners — тоже blocking, выносим в spawn_blocking.
    let names: Vec<String> = filtered.iter().map(|i| i.name.clone()).collect();
    let owners_map = {
        let u = uri.clone();
        let nms = names;
        tokio::task::spawn_blocking(move || {
            let config = test_config(&u, &u);
            let client = RegistryClient::new(config);
            nms.into_iter()
                .map(|n| {
                    let owners = client.owners(&n).unwrap_or_default();
                    (n, owners)
                })
                .collect::<Vec<_>>()
        })
        .await
        .expect("spawn_blocking join")
    };

    let mut results: Vec<SearchResult> = Vec::new();
    for item in &filtered {
        let owners = owners_map
            .iter()
            .find(|(n, _)| n == &item.name)
            .map(|(_, o)| o.clone())
            .unwrap_or_default();
        let official = owners.iter().any(|o| o == "gifoff");
        results.push(SearchResult {
            name: item.name.clone(),
            version: item.version.clone(),
            description: truncate_description(item.description.as_deref()),
            official,
            downloads: item.downloads,
            link: item.url.clone(),
            already_installed: false,
        });
    }

    let ranked = rank(&results, "widget");
    // 1st: alpha (official — always first)
    assert_eq!(ranked[0].name, "light-widget-alpha");
    assert!(ranked[0].official);
    // 2nd/3rd: gamma (9999) > beta (100) by downloads.
    assert_eq!(ranked[1].name, "light-widget-gamma");
    assert_eq!(ranked[2].name, "light-widget-beta");
}

#[tokio::test(flavor = "multi_thread")]
async fn prefix_filter_excludes_non_light() {
    let server = MockServer::start().await;

    let search_body = serde_json::json!({
        "crates": [
            {"name": "light-fw-datepicker", "max_version": "1.0.0", "newest_version": "1.0.0", "max_stable_version": "1.0.0", "description": "Date picker", "downloads": 100},
            {"name": "my-datepicker", "max_version": "1.0.0", "newest_version": "1.0.0", "max_stable_version": "1.0.0", "description": "Another date picker", "downloads": 500},
            {"name": "light-element-button", "max_version": "1.0.0", "newest_version": "1.0.0", "max_stable_version": "1.0.0", "description": "Button element", "downloads": 200},
            {"name": "serde", "max_version": "1.0.0", "newest_version": "1.0.0", "max_stable_version": "1.0.0", "description": "Serialization", "downloads": 100000}
        ]
    })
    .to_string();

    Mock::given(method("GET"))
        .and(path("/api/v1/crates"))
        .respond_with(ResponseTemplate::new(200).set_body_string(search_body))
        .mount(&server)
        .await;

    let uri = server.uri();
    let raw = tokio::task::spawn_blocking(move || {
        let config = test_config(&uri, &uri);
        let client = RegistryClient::new(config);
        client.search("date", 30).expect("search")
    })
    .await
    .expect("spawn_blocking join");
    let filtered = filter_by_prefix(&raw);
    assert_eq!(filtered.len(), 2);
    assert_eq!(filtered[0].name, "light-fw-datepicker");
    assert_eq!(filtered[1].name, "light-element-button");
}

#[tokio::test(flavor = "multi_thread")]
async fn download_and_validate_ok_manifest() {
    let server = MockServer::start().await;

    // Фикстура core-версии выводится из версии крейта (env! CARGO_PKG_VERSION):
    // pre-release (0.21.0-alpha.1) → ^0.21-0 (карет на уровне major.minor),
    // stable (0.21.0) → ^0.21.
    // Семан: ^0.21-0 = >=0.21-0 < 0.22.0, и все pre-release'ы 0.21.x
    // (alpha, beta, rc…) попадают в диапазон. См. semver 2.0 pre-release rule.
    let crate_version = env!("CARGO_PKG_VERSION");
    let core_req = if crate_version.contains('-') {
        // Pre-release: базовая часть до первого `-` + `-0`.
        let base = crate_version.split('-').next().unwrap_or(crate_version);
        format!("{base}-0")
    } else {
        // Stable: major.minor (caret).
        let parts: Vec<&str> = crate_version.split('.').collect();
        if parts.len() >= 2 {
            format!("^{}.{}", parts[0], parts[1])
        } else {
            crate_version.to_string()
        }
    };

    let cargo_toml = format!(
        r#"
[package]
name = "light-widget-datepicker"
version = "0.20.0"
edition = "2024"

[dependencies]

[package.metadata.light]
kind = "widget"
display-name = "Datepicker"
core = "{core_req}"

[package.metadata.light.provides]
elements = ["datepicker"]
attributes = []
directives = []

[package.metadata.light.requires]
components = []
"#
    );
    let archive = crate_bytes(&cargo_toml);

    // Version API: checksum для проверки целостности перед скачиванием.
    let checksum = checksum_of(&archive);
    mount_version_api(&server, "light-widget-datepicker", "0.20.0", &checksum).await;

    // Static-layout URL: /crates/<name>/<name>-<version>.crate.
    Mock::given(method("GET"))
        .and(path(
            "/crates/light-widget-datepicker/light-widget-datepicker-0.20.0.crate",
        ))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Content-Type", "application/octet-stream")
                .set_body_bytes(archive),
        )
        .mount(&server)
        .await;

    let uri = server.uri();
    let result = tokio::task::spawn_blocking(move || {
        let config = test_config(&uri, &uri);
        let client = RegistryClient::new(config);
        let bytes = client
            .download_crate("light-widget-datepicker", "0.20.0")
            .expect("download");
        let toml_text = light_fw_cli_core::metadata::extract_cargo_toml(&bytes).expect("extract");
        light_fw_cli_core::metadata::validate_metadata(&toml_text, "light-widget-datepicker")
    })
    .await
    .expect("spawn_blocking join");
    match result {
        light_fw_cli_core::metadata::ValidationResult::Ok(meta) => {
            assert_eq!(meta.crate_name, "light-widget-datepicker");
            assert_eq!(meta.version, "0.20.0");
            assert_eq!(meta.provides_elements, vec!["datepicker".to_string()]);
        }
        other => panic!("expected Ok, got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn download_and_validate_no_metadata() {
    let server = MockServer::start().await;

    let cargo_toml = r#"
[package]
name = "light-widget-broken"
version = "0.1.0"
edition = "2024"
"#;
    let archive = crate_bytes(cargo_toml);

    let checksum = checksum_of(&archive);
    mount_version_api(&server, "light-widget-broken", "0.1.0", &checksum).await;

    Mock::given(method("GET"))
        .and(path(
            "/crates/light-widget-broken/light-widget-broken-0.1.0.crate",
        ))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Content-Type", "application/octet-stream")
                .set_body_bytes(archive),
        )
        .mount(&server)
        .await;

    let uri = server.uri();
    let result = tokio::task::spawn_blocking(move || {
        let config = test_config(&uri, &uri);
        let client = RegistryClient::new(config);
        let bytes = client
            .download_crate("light-widget-broken", "0.1.0")
            .expect("download");
        let toml_text = light_fw_cli_core::metadata::extract_cargo_toml(&bytes).expect("extract");
        light_fw_cli_core::metadata::validate_metadata(&toml_text, "light-widget-broken")
    })
    .await
    .expect("spawn_blocking join");
    match result {
        light_fw_cli_core::metadata::ValidationResult::Fatal(err) => {
            let msg = light_fw_cli_core::metadata::ValidationError::message(&err);
            assert!(msg.contains("[package.metadata.light]"), "получено: {msg}");
            assert!(msg.contains("не компонент Light"), "получено: {msg}");
        }
        other => panic!("expected Fatal(NoMetadata), got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn download_and_validate_incompatible_core() {
    let server = MockServer::start().await;

    let cargo_toml = r#"
[package]
name = "light-widget-future"
version = "0.1.0"
edition = "2024"

[package.metadata.light]
kind = "widget"
display-name = "Future"
core = "^99"

[package.metadata.light.provides]
elements = ["future"]
attributes = []
directives = []

[package.metadata.light.requires]
components = []
"#;
    let archive = crate_bytes(cargo_toml);

    let checksum = checksum_of(&archive);
    mount_version_api(&server, "light-widget-future", "0.1.0", &checksum).await;

    Mock::given(method("GET"))
        .and(path(
            "/crates/light-widget-future/light-widget-future-0.1.0.crate",
        ))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Content-Type", "application/octet-stream")
                .set_body_bytes(archive),
        )
        .mount(&server)
        .await;

    let uri = server.uri();
    let result = tokio::task::spawn_blocking(move || {
        let config = test_config(&uri, &uri);
        let client = RegistryClient::new(config);
        let bytes = client
            .download_crate("light-widget-future", "0.1.0")
            .expect("download");
        let toml_text = light_fw_cli_core::metadata::extract_cargo_toml(&bytes).expect("extract");
        light_fw_cli_core::metadata::validate_metadata(&toml_text, "light-widget-future")
    })
    .await
    .expect("spawn_blocking join");
    match result {
        light_fw_cli_core::metadata::ValidationResult::Fatal(err) => {
            let msg = light_fw_cli_core::metadata::ValidationError::message(&err);
            assert!(
                msg.contains("99"),
                "expected incompatible core error, got: {msg}"
            );
        }
        other => panic!("expected Fatal(IncompatibleCore), got {other:?}"),
    }
}

/// BUG-02: version API возвращает checksum от других байтов → `download_crate`
/// возвращает Err с текстом `sha256`; валидация метаданных не вызывается.
#[tokio::test(flavor = "multi_thread")]
async fn download_crate_rejects_checksum_mismatch() {
    let server = MockServer::start().await;

    let cargo_toml = r#"
[package]
name = "light-widget-mismatch"
version = "0.1.0"
edition = "2024"
"#;
    let archive = crate_bytes(cargo_toml);

    // Checksum других байтов — не совпадает с архивом.
    let wrong_checksum = checksum_of(b"other bytes");

    mount_version_api(&server, "light-widget-mismatch", "0.1.0", &wrong_checksum).await;

    Mock::given(method("GET"))
        .and(path(
            "/crates/light-widget-mismatch/light-widget-mismatch-0.1.0.crate",
        ))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Content-Type", "application/octet-stream")
                .set_body_bytes(archive),
        )
        .mount(&server)
        .await;

    let uri = server.uri();
    let result = tokio::task::spawn_blocking(move || {
        let config = test_config(&uri, &uri);
        let client = RegistryClient::new(config);
        client.download_crate("light-widget-mismatch", "0.1.0")
    })
    .await
    .expect("spawn_blocking join");
    match result {
        Ok(bytes) => panic!("download should fail on checksum mismatch, got {bytes:?}"),
        Err(e) => {
            let msg = e.to_string();
            assert!(msg.contains("sha256"), "получено: {msg}");
            assert!(msg.contains("ожидался"), "получено: {msg}");
            assert!(msg.contains("получен"), "получено: {msg}");
        }
    }
}

/// Регресс-тест (T17/S3): старый `fetch_crates_io` брал
/// `max_stable_version` (без учёта `versions[]`), поэтому yanked-версию
/// возвращал как последнюю. Новый код считает верхнеуровневый `versions[]`,
/// пропуская yanked и (без `--pre`) pre-release.
#[tokio::test(flavor = "multi_thread")]
async fn fetch_crates_io_excludes_yanked_and_pre() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/crates/light-widget-test"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Content-Type", "application/json")
                .set_body_string(
                    r#"{
                        "crate": {
                            "max_stable_version": "0.26.0",
                            "max_version": "0.26.0"
                        },
                        "versions": [
                            { "num": "0.24.0", "yanked": false },
                            { "num": "0.25.0-alpha.1", "yanked": false },
                            { "num": "0.26.0", "yanked": true }
                        ]
                    }"#,
                ),
        )
        .mount(&server)
        .await;

    let uri = server.uri();
    let version = tokio::task::spawn_blocking(move || {
        let config = test_config(&uri, &uri);
        let client = RegistryClient::new(config);
        client
            .latest_version("light-widget-test")
            .expect("latest_version")
    })
    .await
    .expect("spawn_blocking join")
    .expect("version found");
    assert_eq!(
        version.to_string(),
        "0.24.0",
        "yanked 0.26.0 должно быть исключено, pre без --pre не выбрано"
    );
}

/// S3/T17: `fetch_crates_io_with` — выбор версии через верхнеуровневый
/// `versions[]` с учётом `include_pre` (`--pre`). Yanked исключается всегда.
#[tokio::test(flavor = "multi_thread")]
async fn fetch_crates_io_with_selects_by_pre_flag() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/crates/light-widget-test"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Content-Type", "application/json")
                .set_body_string(
                    r#"{
                        "crate": {
                            "max_stable_version": "0.24.0",
                            "max_version": "0.25.0-alpha.1"
                        },
                        "versions": [
                            { "num": "0.24.0", "yanked": false },
                            { "num": "0.25.0-alpha.1", "yanked": false },
                            { "num": "0.26.0", "yanked": true }
                        ]
                    }"#,
                ),
        )
        .mount(&server)
        .await;

    let uri = server.uri();
    let (stable, pre) = tokio::task::spawn_blocking(move || {
        let config = test_config(&uri, &uri);
        let client = RegistryClient::new(config);
        (
            client
                .latest_version_with("light-widget-test", false)
                .expect("latest_version_with stable"),
            client
                .latest_version_with("light-widget-test", true)
                .expect("latest_version_with pre"),
        )
    })
    .await
    .expect("spawn_blocking join");
    assert_eq!(
        stable.as_ref().map(|v| v.to_string()),
        Some("0.24.0".to_string()),
        "без --pre должна выбираться stable, а не yanked/pre"
    );
    assert_eq!(
        pre.as_ref().map(|v| v.to_string()),
        Some("0.25.0-alpha.1".to_string()),
        "с --pre должна выбираться pre, yanked 0.26.0 исключено"
    );
}

/// S3/T17: `fetch_crates_io_with` — fallback на `max_*`, когда верхнеуровневый
/// `versions[]` отсутствует.
#[tokio::test(flavor = "multi_thread")]
async fn fetch_crates_io_with_fallback_to_max_fields() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/crates/light-widget-test"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Content-Type", "application/json")
                .set_body_string(
                    r#"{
                        "crate": {
                            "max_stable_version": "0.24.0",
                            "max_version": "0.25.0-alpha.1"
                        }
                    }"#,
                ),
        )
        .mount(&server)
        .await;

    let uri = server.uri();
    let (stable, pre) = tokio::task::spawn_blocking(move || {
        let config = test_config(&uri, &uri);
        let client = RegistryClient::new(config);
        (
            client
                .latest_version_with("light-widget-test", false)
                .expect("latest_version_with stable"),
            client
                .latest_version_with("light-widget-test", true)
                .expect("latest_version_with pre"),
        )
    })
    .await
    .expect("spawn_blocking join");
    assert_eq!(
        stable.as_ref().map(|v| v.to_string()),
        Some("0.24.0".to_string()),
        "fallback без --pre: max_stable"
    );
    assert_eq!(
        pre.as_ref().map(|v| v.to_string()),
        Some("0.25.0-alpha.1".to_string()),
        "fallback с --pre: max_version"
    );
}

/// S3/T17: `fetch_crates_io_with` — 404 → `None`.
#[tokio::test(flavor = "multi_thread")]
async fn fetch_crates_io_with_not_found_returns_none() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/crates/light-widget-missing"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;

    let uri = server.uri();
    let version = tokio::task::spawn_blocking(move || {
        let config = test_config(&uri, &uri);
        let client = RegistryClient::new(config);
        client
            .latest_version_with("light-widget-missing", true)
            .expect("latest_version_with")
    })
    .await
    .expect("spawn_blocking join");
    assert_eq!(version, None, "404 → None");
}

/// S3/T17: `fetch_crates_io_search_with` — версия в поиске выбирается с учётом
/// `include_pre`; без флага pre не показывать молча.
#[tokio::test(flavor = "multi_thread")]
async fn fetch_crates_io_search_with_selects_by_pre_flag() {
    let server = MockServer::start().await;
    let search_body = serde_json::json!({
        "crates": [
            {
                "name": "light-widget-test",
                "max_stable_version": "0.24.0",
                "max_version": "0.25.0-alpha.1",
                "description": "Test widget",
                "downloads": 10
            }
        ]
    })
    .to_string();
    Mock::given(method("GET"))
        .and(path("/api/v1/crates"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Content-Type", "application/json")
                .set_body_string(search_body),
        )
        .mount(&server)
        .await;

    let uri = server.uri();
    let (stable, pre) = tokio::task::spawn_blocking(move || {
        let config = test_config(&uri, &uri);
        let client = RegistryClient::new(config);
        (
            client
                .search_with_pre("test", 30, false)
                .expect("search_with_pre stable"),
            client
                .search_with_pre("test", 30, true)
                .expect("search_with_pre pre"),
        )
    })
    .await
    .expect("spawn_blocking join");
    assert_eq!(stable.len(), 1);
    assert_eq!(stable[0].version, "0.24.0");
    assert_eq!(pre.len(), 1);
    assert_eq!(pre[0].version, "0.25.0-alpha.1");
}
