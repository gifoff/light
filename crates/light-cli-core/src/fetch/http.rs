use super::types::CrateSearchResult;
use crate::error::{Error, Result};
/// Быстрая проверка доступности crates.io (HEAD-запрос с таймаутом 5 с).
pub fn ping_crates_io() -> bool {
    use std::time::Duration;
    let client = match reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
    {
        Ok(c) => c,
        Err(_) => return false,
    };
    client
        .get("https://crates.io/api/v1/crates/light")
        .header("User-Agent", "light-fw-cli (diagnostics)")
        .send()
        .is_ok()
}

/// Разбирает ответ `GET /api/v1/crates?q=...` (только stable версии).
#[cfg(feature = "network")]
pub fn parse_search_response(
    body: &str,
    config: &crate::registry_config::RegistryConfig,
) -> Result<Vec<CrateSearchResult>> {
    parse_search_response_with(body, config, false)
}

/// Разбирает ответ `GET /api/v1/crates?q=...`.
///
/// При `include_pre = false` записи без валидной stable-версии пропускаются
/// (pre-release не показывать молча); при `include_pre = true` допускается
/// pre-release (`max_version` как приоритет).
#[cfg(feature = "network")]
pub fn parse_search_response_with(
    body: &str,
    config: &crate::registry_config::RegistryConfig,
    include_pre: bool,
) -> Result<Vec<CrateSearchResult>> {
    #[derive(serde::Deserialize)]
    struct Response {
        #[serde(default)]
        crates: Vec<Entry>,
    }
    #[derive(serde::Deserialize)]
    struct Entry {
        name: String,
        #[serde(default)]
        max_stable_version: Option<String>,
        #[serde(default)]
        max_version: Option<String>,
        #[serde(default)]
        description: Option<String>,
        #[serde(default)]
        downloads: u64,
    }

    let response: Response = serde_json::from_str(body)?;
    Ok(response
        .crates
        .into_iter()
        .filter_map(|entry| {
            let version = select_search_version(
                entry.max_stable_version.as_deref(),
                entry.max_version.as_deref(),
                include_pre,
            )?;
            Some(CrateSearchResult {
                version,
                url: format!("{}/crates/{}", config.url.trim_end_matches('/'), entry.name),
                name: entry.name,
                description: entry.description,
                downloads: entry.downloads,
                owners: Vec::new(),
            })
        })
        .collect())
}

/// Разбирает версию и применяет политику pre-release: при `include_pre ==
/// false` принимаются только stable версии. Возвращает разобранную версию или
/// `None`, если она невалидна (или pre-release в stable-режиме).
fn parse_version(v: &str, include_pre: bool) -> Option<semver::Version> {
    let parsed = semver::Version::parse(v).ok()?;
    if !include_pre && !parsed.pre.is_empty() {
        return None;
    }
    Some(parsed)
}

/// Выбор версии для поиска: из полей `max_stable_version`/`max_version`
/// записи crates.io.
///
/// - `include_pre == false`: первый валидный `max_stable`; если его нет
///   (или он битый) — `max_version` только если он валидный stable
///   (`pre.is_empty()`); иначе `None` (запись пропускается — не показывать
///   pre молча).
/// - `include_pre == true`: первый валидный `max_version` (любой, включая
///   pre); если его нет/битый — валидный `max_stable`; иначе `None`.
///
/// Валидность — через [`semver::Version::parse`]; возвращается исходная
/// валидная строка выбранного поля (не переформатированная).
fn select_search_version(
    max_stable: Option<&str>,
    max_version: Option<&str>,
    include_pre: bool,
) -> Option<String> {
    // Кандидаты в порядке приоритета: первый валидный (и в stable-режиме —
    // non-pre) выигрывает.
    let candidates: [Option<&str>; 2] = if include_pre {
        [max_version, max_stable]
    } else {
        [max_stable, max_version]
    };
    for v in candidates.into_iter().flatten() {
        if parse_version(v, include_pre).is_some() {
            return Some(v.to_string());
        }
    }
    None
}

/// Ищет крейты на crates.io через API (только stable версии).
#[cfg(feature = "network")]
pub fn fetch_crates_io_search(
    query: &str,
    per_page: usize,
    config: &crate::registry_config::RegistryConfig,
) -> Result<Vec<CrateSearchResult>> {
    fetch_crates_io_search_with(query, per_page, config, false)
}

/// Ищет крейты на crates.io через API, включая pre-release версии в
/// зависимости от `include_pre`.
#[cfg(feature = "network")]
pub fn fetch_crates_io_search_with(
    query: &str,
    per_page: usize,
    config: &crate::registry_config::RegistryConfig,
    include_pre: bool,
) -> Result<Vec<CrateSearchResult>> {
    use std::time::Duration;

    let per_page = per_page.to_string();
    let base = config.url.trim_end_matches('/');
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()?;
    let response = client
        .get(format!("{base}/api/v1/crates"))
        .query(&[
            ("q", query),
            ("per_page", per_page.as_str()),
            ("sort", "relevance"),
        ])
        .header("User-Agent", "light-fw-cli (component search)")
        .send()?
        .error_for_status()?;
    let body = response.text()?;
    parse_search_response_with(&body, config, include_pre)
}

/// Запрашивает последнюю версию крейта на crates.io (только stable версии).
///
/// Возвращает `Ok(None)`, если крейт не найден (HTTP 404).
#[cfg(feature = "network")]
pub fn fetch_crates_io(
    name: &str,
    config: &crate::registry_config::RegistryConfig,
) -> Result<Option<semver::Version>> {
    fetch_crates_io_with(name, config, false)
}

/// Ответ `GET /api/v1/crates/<name>`: верхнеуровневые поля и список версий.
#[derive(serde::Deserialize)]
struct CrateResponse {
    #[serde(rename = "crate")]
    krate: CrateInfo,
    #[serde(default)]
    versions: Vec<VersionEntry>,
}

#[derive(serde::Deserialize)]
struct CrateInfo {
    #[serde(default)]
    max_stable_version: Option<String>,
    #[serde(default)]
    max_version: Option<String>,
}

#[derive(serde::Deserialize)]
struct VersionEntry {
    num: String,
    #[serde(default)]
    yanked: bool,
    #[serde(default)]
    crate_size: Option<u64>,
}

/// Загружает и разбирает ответ `GET /api/v1/crates/<name>`.
///
/// Возвращает `Ok(None)`, если крейт не найден (HTTP 404).
fn fetch_crates_io_response(
    name: &str,
    config: &crate::registry_config::RegistryConfig,
) -> Result<Option<CrateResponse>> {
    use std::time::Duration;

    let base = config.url.trim_end_matches('/');
    let url = format!("{base}/api/v1/crates/{name}");
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()?;
    let response = client
        .get(&url)
        .header("User-Agent", "light-fw-cli (component manager)")
        .send()?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let response = response.error_for_status()?;
    Ok(Some(response.json()?))
}

/// Запрашивает последнюю версию крейта на crates.io.
///
/// При `include_pre = false` выбирается последняя stable версия — yanked и
/// pre-release пропускаются. При `include_pre = true` допустимы pre-release,
/// но yanked исключаются всегда. Возвращает `Ok(None)`, если крейт не
/// найден (HTTP 404).
#[cfg(feature = "network")]
pub fn fetch_crates_io_with(
    name: &str,
    config: &crate::registry_config::RegistryConfig,
    include_pre: bool,
) -> Result<Option<semver::Version>> {
    let Some(parsed) = fetch_crates_io_response(name, config)? else {
        return Ok(None);
    };
    let versions: Vec<(String, bool)> = parsed
        .versions
        .into_iter()
        .map(|v| (v.num, v.yanked))
        .collect();
    select_crate_version(
        &versions,
        parsed.krate.max_stable_version.as_deref(),
        parsed.krate.max_version.as_deref(),
        include_pre,
    )
}

/// Запрашивает список версий крейта на crates.io.
///
/// Возвращает версии без yanked; pre-release включены только при
/// `include_pre = true`. Битые `num` пропускаются. Возвращает пустой вектор,
/// если крейт не найден (HTTP 404).
#[cfg(feature = "network")]
pub fn fetch_crates_io_versions_with(
    name: &str,
    config: &crate::registry_config::RegistryConfig,
    include_pre: bool,
) -> Result<Vec<super::types::RegistryVersion>> {
    let Some(parsed) = fetch_crates_io_response(name, config)? else {
        return Ok(Vec::new());
    };
    parse_crate_versions(&parsed, include_pre)
}

/// Разбирает список версий из ответа crates.io и применяет политику
/// pre-release: yanked всегда пропускать, pre-release — только при
/// `include_pre = true`, битые `num` пропускать.
fn parse_crate_versions(
    response: &CrateResponse,
    include_pre: bool,
) -> Result<Vec<super::types::RegistryVersion>> {
    Ok(response
        .versions
        .iter()
        .filter_map(|v| {
            if v.yanked {
                return None;
            }
            let version = semver::Version::parse(&v.num).ok()?;
            if !include_pre && !version.pre.is_empty() {
                return None;
            }
            Some(super::types::RegistryVersion {
                version,
                yanked: false,
                crate_size: v.crate_size,
            })
        })
        .collect())
}

/// Выбор версии крейта по ответу crates.io.
///
/// Правила:
/// 1. Если верхнеуровневый `versions[]` непустой — рассматривается только он:
///    `yanked == true` пропускать (всегда), при `include_pre == false`
///    пропускать pre-release; битые `num` пропускать; выбрать максимальную по
///    [`semver::Version`] (`Ord`).
/// 2. Если `versions` пуст — fallback на `max_stable_version`/`max_version`:
///    - `include_pre == false`: `max_stable`, иначе `max_version` только если
///      он stable; иначе `None`;
///    - `include_pre == true`: `max_version`, иначе `max_stable`.
/// 3. Если после фильтрации `versions` ничего нет — `Ok(None)` (не
///    откатываться на `max_*`, т.к. `versions` был непустым).
/// 4. `yanked` исключается всегда, независимо от `--pre`.
fn select_crate_version(
    versions: &[(String, bool)],
    max_stable: Option<&str>,
    max_version: Option<&str>,
    include_pre: bool,
) -> Result<Option<semver::Version>> {
    if versions.is_empty() {
        let candidates: [Option<&str>; 2] = if include_pre {
            [max_version, max_stable]
        } else {
            [max_stable, max_version]
        };
        for v in candidates.into_iter().flatten() {
            if let Some(parsed) = parse_version(v, include_pre) {
                return Ok(Some(parsed));
            }
        }
        return Ok(None);
    }

    let mut best: Option<semver::Version> = None;
    for (num, yanked) in versions {
        if *yanked {
            continue;
        }
        let parsed = match semver::Version::parse(num) {
            Ok(v) => v,
            Err(_) => continue,
        };
        if !include_pre && !parsed.pre.is_empty() {
            continue;
        }
        best = Some(match best {
            Some(current) if current > parsed => current,
            _ => parsed,
        });
    }
    Ok(best)
}

/// Запрашивает владельцев крейта: `GET /api/v1/crates/<name>/owners`.
///
/// Таймаут 2 с. При любой ошибке (сеть, 404, rate-limit) возвращает
/// пустой вектор — вызывающий интерпретирует как «неизвестно» и не
/// ставит бейдж official.
#[cfg(feature = "network")]
pub fn fetch_owners(
    name: &str,
    config: &crate::registry_config::RegistryConfig,
) -> Result<Vec<String>> {
    use std::time::Duration;

    #[derive(serde::Deserialize)]
    struct OwnersResponse {
        #[serde(default)]
        users: Vec<OwnerEntry>,
    }
    #[derive(serde::Deserialize)]
    struct OwnerEntry {
        login: String,
    }

    let base = config.url.trim_end_matches('/');
    let url = format!("{base}/api/v1/crates/{name}/owners");
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(2))
        .build()?;
    match client
        .get(&url)
        .header("User-Agent", "light-fw-cli (owners check)")
        .send()?
    {
        response if response.status() == reqwest::StatusCode::NOT_FOUND => Ok(Vec::new()),
        response => {
            let response = response.error_for_status()?;
            let body = response.text()?;
            let parsed: OwnersResponse = serde_json::from_str(&body)?;
            Ok(parsed.users.into_iter().map(|u| u.login).collect())
        }
    }
}

/// Получает sha256 checksum `.crate` из API версии:
/// `GET {url}/api/v1/crates/{name}/{version}` → `version.checksum`.
///
/// Возвращает нормализованный (нижний регистр) checksum. При 404 —
/// [`Error::ComponentNotFound`]; при ошибке сети/отсутствии/битом
/// checksum — понятная ошибка; непроверенный архив не скачивается.
#[cfg(feature = "network")]
pub fn fetch_crate_checksum(
    name: &str,
    version: &str,
    config: &crate::registry_config::RegistryConfig,
) -> Result<String> {
    use std::time::Duration;

    let base = config.url.trim_end_matches('/');
    let url = format!("{base}/api/v1/crates/{name}/{version}");
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()?;
    let response = client
        .get(&url)
        .header("User-Agent", "light-fw-cli (crate checksum)")
        .send()?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(Error::ComponentNotFound(format!("{name} v{version}")));
    }
    let response = response.error_for_status()?;
    let body = response.text()?;
    super::download::parse_version_checksum(&body)
}

/// Скачивает `.crate`-архив:
/// 1. получает sha256 из API версии (`GET {url}/api/v1/crates/{name}/{version}`);
/// 2. строит URL через [`RegistryConfig::download_url_for`]
///    (crates.io static layout: `<download_url>/crates/<name>/<name>-<version>.crate`);
/// 3. скачивает через [`Downloader`] (3 попытки, задержка 500 мс) и проверяет sha256.
#[cfg(feature = "network")]
pub fn fetch_crate_archive(
    name: &str,
    version: &str,
    config: &crate::registry_config::RegistryConfig,
) -> Result<Vec<u8>> {
    let checksum = fetch_crate_checksum(name, version, config)?;
    let url = config.download_url_for(name, version);
    let transport = super::download::ReqwestTransport::new()?;
    let downloader = super::download::Downloader::default_with(transport);
    downloader.download(&url, Some(&checksum))
}

#[cfg(test)]
mod tests {
    use super::{CrateResponse, parse_crate_versions, select_crate_version};

    #[test]
    fn select_crate_version_yanked_above_stable_is_stable() {
        // yanked-версия выше stable — исключается в обоих режимах.
        let versions = vec![("0.24.0".to_string(), false), ("0.26.0".to_string(), true)];
        assert_eq!(
            select_crate_version(&versions, Some("0.24.0"), Some("0.26.0"), false).unwrap(),
            Some(semver::Version::new(0, 24, 0))
        );
        assert_eq!(
            select_crate_version(&versions, Some("0.24.0"), Some("0.26.0"), true).unwrap(),
            Some(semver::Version::new(0, 24, 0))
        );
    }

    #[test]
    fn select_crate_version_pre_above_stable() {
        // pre выше stable: без флага — stable, с флагом — pre.
        let versions = vec![
            ("0.24.0".to_string(), false),
            ("0.25.0-alpha.1".to_string(), false),
        ];
        assert_eq!(
            select_crate_version(&versions, None, None, false).unwrap(),
            Some(semver::Version::new(0, 24, 0))
        );
        assert_eq!(
            select_crate_version(&versions, None, None, true).unwrap(),
            Some(semver::Version::parse("0.25.0-alpha.1").expect("parse"))
        );
    }

    #[test]
    fn select_crate_version_only_pre() {
        // Только pre-release: без флага — None, с флагом — pre.
        let versions = vec![("0.25.0-alpha.1".to_string(), false)];
        assert_eq!(
            select_crate_version(&versions, None, None, false).unwrap(),
            None
        );
        assert_eq!(
            select_crate_version(&versions, None, None, true).unwrap(),
            Some(semver::Version::parse("0.25.0-alpha.1").expect("parse"))
        );
    }

    #[test]
    fn select_crate_version_skips_broken_versions() {
        // Битые `num` пропускаются; выбирается максимум из валидных.
        let versions = vec![
            ("not-a-version".to_string(), false),
            ("0.24.0".to_string(), false),
            ("0.21.0".to_string(), false),
        ];
        assert_eq!(
            select_crate_version(&versions, None, None, false).unwrap(),
            Some(semver::Version::new(0, 24, 0))
        );
    }

    #[test]
    fn select_crate_version_empty_versions_fallback() {
        // Пустой `versions` — fallback на max_*: без флага stable (max_version
        // только если stable), с флагом max_version.
        assert_eq!(
            select_crate_version(&[], Some("0.24.0"), Some("0.25.0-alpha.1"), false).unwrap(),
            Some(semver::Version::new(0, 24, 0))
        );
        assert_eq!(
            select_crate_version(&[], None, Some("0.25.0-alpha.1"), false).unwrap(),
            None,
            "max_version только pre без флага — None"
        );
        assert_eq!(
            select_crate_version(&[], None, Some("0.25.0-alpha.1"), true).unwrap(),
            Some(semver::Version::parse("0.25.0-alpha.1").expect("parse"))
        );
        assert_eq!(
            select_crate_version(&[], Some("0.24.0"), None, true).unwrap(),
            Some(semver::Version::new(0, 24, 0)),
            "с флагом: max_version нет → max_stable"
        );
    }

    #[test]
    fn select_crate_version_nonempty_versions_no_fallback() {
        // Пустой результат фильтрации — Ok(None), без отката на max_*.
        let versions = vec![("0.26.0".to_string(), true)];
        assert_eq!(
            select_crate_version(&versions, Some("0.24.0"), Some("0.26.0"), true).unwrap(),
            None,
            "yanked-единственный — None, fallback запрещён"
        );
    }

    /// TЗ 0.25.0 S2.6b-1: разбор списка версий — yanked всегда пропускаются,
    /// pre-release только при `include_pre`, размер сохраняется.
    #[test]
    fn parse_crate_versions_filters_yanked_and_pre() {
        let body = r#"{
            "crate": {
                "max_stable_version": "0.24.0",
                "max_version": "0.25.0-alpha.1"
            },
            "versions": [
                {"num": "0.24.0", "yanked": false, "crate_size": 1000},
                {"num": "0.25.0-alpha.1", "yanked": false, "crate_size": 2000},
                {"num": "0.26.0", "yanked": true, "crate_size": 3000}
            ]
        }"#;
        let response: CrateResponse = serde_json::from_str(body).expect("parse response");
        // Без флага: только stable, без yanked.
        let versions = parse_crate_versions(&response, false).expect("parse");
        assert_eq!(versions.len(), 1, "{versions:?}");
        assert_eq!(versions[0].version, semver::Version::new(0, 24, 0));
        assert!(!versions[0].yanked);
        assert_eq!(versions[0].crate_size, Some(1000));
        // С флагом: pre-версия включена, yanked всё равно отсечён.
        let versions = parse_crate_versions(&response, true).expect("parse");
        assert_eq!(versions.len(), 2, "{versions:?}");
        assert!(
            versions
                .iter()
                .any(|v| v.version.to_string() == "0.25.0-alpha.1")
        );
        assert!(!versions.iter().any(|v| v.version.to_string() == "0.26.0"));
    }

    #[test]
    fn parse_crate_versions_skips_broken_and_missing_size() {
        let body = r#"{
            "crate": {},
            "versions": [
                {"num": "not-a-version", "yanked": false},
                {"num": "0.24.0", "yanked": false}
            ]
        }"#;
        let response: CrateResponse = serde_json::from_str(body).expect("parse response");
        let versions = parse_crate_versions(&response, true).expect("parse");
        assert_eq!(versions.len(), 1, "{versions:?}");
        assert_eq!(versions[0].version, semver::Version::new(0, 24, 0));
        // `crate_size` отсутствует в API → None.
        assert_eq!(versions[0].crate_size, None);
    }
}
