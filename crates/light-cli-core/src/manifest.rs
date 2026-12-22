use std::path::{Path, PathBuf};
use std::str::FromStr;

use serde::Deserialize;
use toml_edit::DocumentMut;

use crate::error::{Error, Result};

/// Манифест компонента Light (`[package.metadata.light]`).
#[derive(Debug, Clone, Deserialize)]
pub struct LightManifest {
    /// Тип компонента.
    pub kind: ComponentKind,
    /// Человекочитаемое имя.
    #[serde(rename = "display-name")]
    pub display_name: String,
    /// Требование к версии ядра (semver-range).
    pub core: String,
    /// Что компонент предоставляет.
    #[serde(default)]
    pub provides: Provides,
    /// Что компонент требует.
    #[serde(default)]
    pub requires: Requires,
    /// Компоненты, несовместимые с этим.
    #[serde(default)]
    pub conflicts: Vec<String>,
    /// Метаданные реестра.
    #[serde(default)]
    pub registry: RegistryMeta,
}

/// Тип компонента (см. §3 модели компонентов).
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ComponentKind {
    /// Элемент интерфейса (тег или атрибут).
    Element,
    /// Поведение (валидация, фокус, горячие клавиши).
    Behavior,
    /// Готовый виджет.
    Widget,
    /// Интеграция с внешней системой.
    Integration,
    /// Подсистема (рендеринг, доступность).
    Subsystem,
    /// Инструмент разработки.
    Dev,
}

/// Что компонент предоставляет.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Provides {
    /// Новые теги.
    #[serde(default)]
    pub elements: Vec<String>,
    /// Новые атрибуты.
    #[serde(default)]
    pub attributes: Vec<String>,
    /// Новые директивы.
    #[serde(default)]
    pub directives: Vec<String>,
}

/// Что компонент требует.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Requires {
    /// Обязательные компоненты (имя + semver-range).
    #[serde(default)]
    pub components: Vec<String>,
}

/// Метаданные компонента для реестра.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct RegistryMeta {
    /// Официальный ли компонент.
    #[serde(default)]
    pub official: bool,
    /// Теги для поиска.
    #[serde(default)]
    pub tags: Vec<String>,
}

/// Зависимость из `[dependencies]` потребительского проекта.
#[derive(Debug, Clone)]
pub struct Dependency {
    /// Имя крейта.
    pub name: String,
    /// Версия, если указана строкой или как `version = "..."`.
    pub version: Option<String>,
}

/// Разбирает секцию `[package.metadata.light]` из текста `Cargo.toml`.
///
/// Возвращает `Ok(None)`, если секции нет (обычный крейт без компонента).
pub fn parse_manifest_from_text(toml_text: &str) -> Result<Option<LightManifest>> {
    let manifest: CargoManifest =
        toml_edit::de::from_str(toml_text).map_err(|e| Error::Manifest(e.to_string()))?;
    let Some(light) = manifest
        .package
        .and_then(|pkg| pkg.metadata)
        .and_then(|meta| meta.light)
    else {
        return Ok(None);
    };
    semver::VersionReq::from_str(&light.core)
        .map_err(|e| Error::Manifest(format!("invalid core range: {e}")))?;
    Ok(Some(light))
}

#[derive(Debug, Deserialize)]
struct CargoManifest {
    #[serde(default)]
    package: Option<PackageSection>,
}

#[derive(Debug, Deserialize)]
struct PackageSection {
    #[serde(default)]
    metadata: Option<MetadataSection>,
}

#[derive(Debug, Deserialize)]
struct MetadataSection {
    #[serde(default)]
    light: Option<LightManifest>,
}

/// Читает `Cargo.toml` с диска.
pub fn read_cargo_toml(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).map_err(Into::into)
}

/// Собирает зависимости из секции `[dependencies]`.
pub fn collect_dependencies(cargo_toml: &str) -> Result<Vec<Dependency>> {
    let doc: DocumentMut = cargo_toml
        .parse::<DocumentMut>()
        .map_err(|e| Error::Manifest(e.to_string()))?;
    let mut dependencies = Vec::new();
    if let Some(deps) = doc.get("dependencies").and_then(|d| d.as_table_like()) {
        for (name, item) in deps.iter() {
            let version = if let Some(s) = item.as_str() {
                Some(s.to_string())
            } else {
                item.as_table_like()
                    .and_then(|t| t.get("version"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
            };
            dependencies.push(Dependency {
                name: name.to_string(),
                version,
            });
        }
    }
    dependencies.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(dependencies)
}

/// Подробности одной зависимости (`[dependencies]` или `[workspace.dependencies]`).
#[derive(Debug, Clone)]
pub struct DepDetail {
    /// Имя крейта.
    pub name: String,
    /// Строковое требование версии (`"0.1"`, `"^0.1"`, `">=0.1,<0.2"`).
    pub version: Option<String>,
    /// Путь (`path = "..."`), относительный к каталогу манифеста.
    pub path: Option<PathBuf>,
    /// Ссылка на workspace-зависимость (`workspace = true`).
    pub workspace: bool,
    /// Необязательная зависимость (`optional = true`).
    pub optional: bool,
    /// Фичи зависимости из `features = [...]` (строковой формы — пусто).
    pub features: Vec<String>,
    /// `default-features` (по умолчанию true; false только при явном false).
    pub default_features: bool,
}

fn details_from_table(table: &dyn toml_edit::TableLike, base_dir: &Path) -> Vec<DepDetail> {
    let mut out = Vec::new();
    for (name, item) in table.iter() {
        if let Some(version) = item.as_str() {
            out.push(DepDetail {
                name: name.to_string(),
                version: Some(version.to_string()),
                path: None,
                workspace: false,
                optional: false,
                features: Vec::new(),
                default_features: true,
            });
            continue;
        }
        let Some(tbl) = item.as_table_like() else {
            continue;
        };
        let version = tbl
            .get("version")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let path = tbl
            .get("path")
            .and_then(|v| v.as_str())
            .map(|p| base_dir.join(p));
        let workspace = tbl
            .get("workspace")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let optional = tbl
            .get("optional")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        // Фичи: массив строк (нестроковые значения и отсутствие → пусто).
        let features = tbl
            .get("features")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        // `default-features` — bool, по умолчанию true.
        let default_features = tbl
            .get("default-features")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        out.push(DepDetail {
            name: name.to_string(),
            version,
            path,
            workspace,
            optional,
            features,
            default_features,
        });
    }
    out
}

/// Собирает подробности из секции `[dependencies]` манифеста.
pub fn collect_dependency_details(cargo_toml: &str, base_dir: &Path) -> Result<Vec<DepDetail>> {
    let doc: DocumentMut = cargo_toml
        .parse::<DocumentMut>()
        .map_err(|e| Error::Manifest(e.to_string()))?;
    let mut out = Vec::new();
    if let Some(deps) = doc.get("dependencies").and_then(|d| d.as_table_like()) {
        out.extend(details_from_table(deps, base_dir));
    }
    Ok(out)
}

/// Читает `[workspace.dependencies]` корневого манифеста.
pub fn read_workspace_dependencies(workspace_root: &Path) -> Result<Vec<DepDetail>> {
    let cargo = workspace_root.join("Cargo.toml");
    let text = read_cargo_toml(&cargo)?;
    let doc: DocumentMut = text
        .parse::<DocumentMut>()
        .map_err(|e| Error::Manifest(e.to_string()))?;
    let mut out = Vec::new();
    if let Some(deps) = doc
        .get("workspace")
        .and_then(|w| w.as_table_like())
        .and_then(|w| w.get("dependencies"))
        .and_then(|d| d.as_table_like())
    {
        out.extend(details_from_table(deps, workspace_root));
    }
    Ok(out)
}

/// Читает имя пакета из текста `Cargo.toml`.
pub fn read_package_name_from_text(cargo_toml: &str) -> Result<Option<String>> {
    let doc: DocumentMut = cargo_toml
        .parse::<DocumentMut>()
        .map_err(|e| Error::Manifest(e.to_string()))?;
    Ok(doc
        .get("package")
        .and_then(|p| p.as_table_like())
        .and_then(|p| p.get("name"))
        .and_then(|n| n.as_str())
        .map(str::to_string))
}

/// Проверяет наличие секции `[package]` в манифесте.
pub fn has_package_section(cargo_toml: &str) -> Result<bool> {
    let doc: DocumentMut = cargo_toml
        .parse::<DocumentMut>()
        .map_err(|e| Error::Manifest(e.to_string()))?;
    Ok(doc.get("package").is_some())
}

/// Делает путь абсолютным относительно текущего каталога, не обращаясь к ФС.
///
/// Нужно перед подъёмом вверх по дереву каталогов: у относительного пути вида
/// `.` нет родительского компонента, поэтому [`PathBuf::pop`] не может подняться
/// выше (`crates/light-demo` → `crates` → корень теряется).
pub fn absolute(path: &Path) -> PathBuf {
    if path.is_absolute() {
        return path.to_path_buf();
    }
    match std::env::current_dir() {
        Ok(cwd) => cwd.join(path),
        Err(_) => path.to_path_buf(),
    }
}

/// Находит корень workspace, поднимаясь от `start` вверх по каталогам.
///
/// Возвращает первый каталог с `Cargo.toml`, содержащим секцию `[workspace]`.
pub fn find_workspace_root(start: &Path) -> Option<PathBuf> {
    let start = absolute(start);
    let mut dir = if start.is_file() {
        start.parent().map(Path::to_path_buf)?
    } else {
        start
    };
    loop {
        let cargo = dir.join("Cargo.toml");
        if cargo.is_file()
            && let Ok(text) = std::fs::read_to_string(&cargo)
            && let Ok(doc) = text.parse::<DocumentMut>()
            && doc.get("workspace").is_some()
        {
            return Some(dir);
        }
        if !dir.pop() {
            return None;
        }
    }
}

/// Читает версию пакета из манифеста, разрешая `version.workspace = true`.
pub fn read_package_version(crate_dir: &Path) -> Result<Option<semver::Version>> {
    let cargo = crate_dir.join("Cargo.toml");
    let text = read_cargo_toml(&cargo)?;
    let doc: DocumentMut = text
        .parse::<DocumentMut>()
        .map_err(|e| Error::Manifest(e.to_string()))?;
    let Some(pkg) = doc.get("package").and_then(|p| p.as_table_like()) else {
        return Ok(None);
    };
    match pkg.get("version") {
        Some(v) if v.as_str().is_some() => {
            Ok(semver::Version::parse(v.as_str().expect("checked")).ok())
        }
        Some(v) if v.as_table_like().is_some() => {
            let is_workspace = v
                .as_table_like()
                .and_then(|t| t.get("workspace"))
                .and_then(|w| w.as_bool())
                .unwrap_or(false);
            if is_workspace && let Some(root) = find_workspace_root(crate_dir) {
                return read_workspace_package_version(&root);
            }
            Ok(None)
        }
        _ => Ok(None),
    }
}

fn read_workspace_package_version(workspace_root: &Path) -> Result<Option<semver::Version>> {
    let cargo = workspace_root.join("Cargo.toml");
    let text = read_cargo_toml(&cargo)?;
    let doc: DocumentMut = text
        .parse::<DocumentMut>()
        .map_err(|e| Error::Manifest(e.to_string()))?;
    let version = doc
        .get("workspace")
        .and_then(|w| w.as_table_like())
        .and_then(|w| w.get("package"))
        .and_then(|p| p.as_table_like())
        .and_then(|p| p.get("version"))
        .and_then(|v| v.as_str())
        .and_then(|s| semver::Version::parse(s).ok());
    Ok(version)
}

/// Минимальная версия, удовлетворяющая требованию (нижняя граница первого
/// компаратора), **включая pre-release-метку** (`0.21.0-alpha.1` → `0.21.0-alpha.1`).
///
/// Без этой правки `light publish` для alpha/beta/rc версий падало с ошибкой
/// «версии должны совпадать», потому что `min_version("^0.21.0-alpha.1")`
/// возвращала `0.21.0` и сравнивалась с фактической `0.21.0-alpha.1` как
/// неравные.
pub fn min_version(req: &semver::VersionReq) -> Option<semver::Version> {
    let c = req.comparators.first()?;
    Some(semver::Version {
        major: c.major,
        minor: c.minor.unwrap_or(0),
        patch: c.patch.unwrap_or(0),
        pre: semver::Prerelease::new(c.pre.as_str()).ok()?,
        build: semver::BuildMetadata::EMPTY,
    })
}

/// Разрешает версию зависимости `name` в проекте `project_dir`.
///
/// Учитывает `version = "..."`, `path = "..."` и `workspace = true`.
pub fn resolve_dependency_version(
    project_dir: &Path,
    name: &str,
) -> Result<Option<semver::Version>> {
    let cargo = project_dir.join("Cargo.toml");
    let text = read_cargo_toml(&cargo)?;
    let details = collect_dependency_details(&text, project_dir)?;
    let Some(dep) = details.into_iter().find(|d| d.name == name) else {
        return Ok(None);
    };
    if dep.workspace
        && let Some(root) = find_workspace_root(project_dir)
    {
        let ws = read_workspace_dependencies(&root)?;
        if let Some(ws_dep) = ws.into_iter().find(|d| d.name == name) {
            return resolve_detail_version(&ws_dep);
        }
    }
    resolve_detail_version(&dep)
}

fn resolve_detail_version(dep: &DepDetail) -> Result<Option<semver::Version>> {
    if let Some(path) = &dep.path {
        return read_package_version(path);
    }
    if let Some(req) = &dep.version {
        let req = semver::VersionReq::parse(req)?;
        return Ok(min_version(&req));
    }
    Ok(None)
}

/// Фичи зависимости компонента из `Cargo.toml` (или `workspace.dependencies`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DependencyFeatures {
    /// Явно включённые фичи крейта (`features = [...]`).
    pub features: Vec<String>,
    /// Включены ли default-фичи (`default-features`, по умолчанию true).
    pub default_features: bool,
}

/// Разрешает фичи зависимости `name` в проекте `project_dir`.
///
/// Читает `[dependencies]` проекта; если зависимость — `workspace = true`,
/// читает `[workspace.dependencies]` корня workspace и объединяет `features`
/// (без дубликатов), а `default_features` ставит в false, если хотя бы один из
/// двух источников явно выключил default. Возвращает `Ok(None)`, если
/// зависимость отсутствует (транзитивная/непонятная).
pub fn resolve_dependency_features(
    project_dir: &Path,
    name: &str,
) -> Result<Option<DependencyFeatures>> {
    let cargo = project_dir.join("Cargo.toml");
    let text = read_cargo_toml(&cargo)?;
    let details = collect_dependency_details(&text, project_dir)?;
    let Some(dep) = details.into_iter().find(|d| d.name == name) else {
        return Ok(None);
    };
    if dep.workspace
        && let Some(root) = find_workspace_root(project_dir)
    {
        let ws = read_workspace_dependencies(&root)?;
        if let Some(ws_dep) = ws.into_iter().find(|d| d.name == name) {
            // Объединение project + workspace: features без дублей,
            // default_features — false, если хотя бы один источник отключил.
            let mut features = dep.features.clone();
            for f in &ws_dep.features {
                if !features.contains(f) {
                    features.push(f.clone());
                }
            }
            return Ok(Some(DependencyFeatures {
                features,
                default_features: dep.default_features && ws_dep.default_features,
            }));
        }
    }
    Ok(Some(DependencyFeatures {
        features: dep.features,
        default_features: dep.default_features,
    }))
}

/// Версия ядра Light в проекте: явный `light-fw-core` или мета-крейт `light`.
///
/// Разрешает `path`-/`workspace`-зависимости, поэтому корректно работает и в
/// воркспейсах, где обёртка подключается как `workspace = true`.
pub fn resolve_core_version(project_dir: &Path) -> Result<Option<semver::Version>> {
    Ok(resolve_dependency_version(project_dir, "light-fw-core")?
        .or_else(|| {
            resolve_dependency_version(project_dir, "light-fw")
                .ok()
                .flatten()
        })
        .or_else(|| {
            resolve_dependency_version(project_dir, "light")
                .ok()
                .flatten()
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_component_manifest() {
        let toml = r#"
            [package]
            name = "light-widget-datepicker"
            version = "0.3.1"

            [package.metadata.light]
            kind = "widget"
            display-name = "Date Picker"
            core = "^0.3"
            conflicts = ["light-widget-old-datepicker"]

            [package.metadata.light.provides]
            elements = ["datepicker"]

            [package.metadata.light.requires]
            components = ["light-fw-element-form ^0.3"]

            [package.metadata.light.registry]
            official = false
            tags = ["form", "date"]
        "#;
        let manifest = parse_manifest_from_text(toml)
            .expect("parse")
            .expect("manifest present");
        assert_eq!(manifest.kind, ComponentKind::Widget);
        assert_eq!(manifest.display_name, "Date Picker");
        assert_eq!(manifest.provides.elements, vec!["datepicker"]);
        assert_eq!(
            manifest.requires.components,
            vec!["light-fw-element-form ^0.3"]
        );
        assert_eq!(manifest.conflicts, vec!["light-widget-old-datepicker"]);
        assert_eq!(manifest.registry.tags, vec!["form", "date"]);
    }

    #[test]
    fn returns_none_without_metadata() {
        let toml = "[package]\nname = \"plain\"\nversion = \"0.1.0\"\n";
        assert!(parse_manifest_from_text(toml).expect("parse").is_none());
    }

    #[test]
    fn rejects_bad_core_range() {
        let toml = r#"
            [package.metadata.light]
            kind = "element"
            display-name = "Broken"
            core = "not-a-range"
        "#;
        assert!(parse_manifest_from_text(toml).is_err());
    }

    #[test]
    fn finds_workspace_root_from_relative_path() {
        let root = find_workspace_root(Path::new(".")).expect("workspace root from '.'");
        assert!(root.is_absolute(), "корень должен быть абсолютным");
        assert!(root.join("Cargo.toml").is_file());
        assert_eq!(
            find_workspace_root(Path::new("src")).expect("workspace root from 'src'"),
            root
        );
    }

    #[test]
    fn collects_dependencies_variants() {
        let toml = r#"
            [dependencies]
            light = { version = "0.3", features = ["elements-basic"] }
            light-fw-element-form = "0.3"
            serde = { version = "1", features = ["derive"] }
            local = { path = "../local" }
        "#;
        let deps = collect_dependencies(toml).expect("collect");
        assert_eq!(deps.len(), 4);
        let by_name = |n: &str| deps.iter().find(|d| d.name == n).expect("dep");
        assert_eq!(by_name("light").version.as_deref(), Some("0.3"));
        assert_eq!(
            by_name("light-fw-element-form").version.as_deref(),
            Some("0.3")
        );
        assert_eq!(by_name("serde").version.as_deref(), Some("1"));
        assert!(by_name("local").version.is_none());
    }

    #[test]
    fn min_version_preserves_pre_release_tag() {
        // Regression: `light publish` для alpha/beta/rc версий падало с
        // «версии должны совпадать», потому что `min_version("^0.21.0-alpha.1")`
        // возвращала `0.21.0` (без pre-release), а не `0.21.0-alpha.1`.
        let req = semver::VersionReq::parse("^0.21.0-alpha.1").unwrap();
        let got = min_version(&req).unwrap();
        assert_eq!(got.to_string(), "0.21.0-alpha.1");
    }

    #[test]
    fn min_version_plain_semver_unchanged() {
        let req = semver::VersionReq::parse("^0.3").unwrap();
        assert_eq!(min_version(&req).unwrap().to_string(), "0.3.0");
        let req = semver::VersionReq::parse("1").unwrap();
        assert_eq!(min_version(&req).unwrap().to_string(), "1.0.0");
    }

    // ─── S4: resolve_dependency_features ─────────────────────────────────

    /// Временный проект с заданным `Cargo.toml`.
    fn temp_project(cargo_toml: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("Cargo.toml"), cargo_toml).expect("write Cargo.toml");
        dir
    }

    /// Строковая зависимость (`name = "0.1"`): `features = []`,
    /// `default_features = true`.
    #[test]
    fn resolve_dependency_features_string_dep() {
        let dir = temp_project(
            r#"
                [package]
                name = "app"
                version = "0.1.0"
                edition = "2021"

                [dependencies]
                light-fw-ui = "0.23"
            "#,
        );
        assert_eq!(
            resolve_dependency_features(dir.path(), "light-fw-ui").expect("resolve"),
            Some(DependencyFeatures {
                features: Vec::new(),
                default_features: true,
            })
        );
    }

    /// Табличная зависимость: `features`-массив и `default-features = false`
    /// читаются из манифеста.
    #[test]
    fn resolve_dependency_features_table_dep() {
        let dir = temp_project(
            r#"
                [package]
                name = "app"
                version = "0.1.0"
                edition = "2021"

                [dependencies]
                light-fw-ui = { version = "0.23", default-features = false, features = ["widget-list"] }
            "#,
        );
        assert_eq!(
            resolve_dependency_features(dir.path(), "light-fw-ui").expect("resolve"),
            Some(DependencyFeatures {
                features: vec!["widget-list".to_string()],
                default_features: false,
            })
        );
    }

    /// `workspace = true` — чтение из `[workspace.dependencies]`:
    /// объединение `features` (без дублей, проект первый), `default_features` —
    /// false, если хотя бы один источник явно отключил default.
    #[test]
    fn resolve_dependency_features_workspace_merge() {
        let dir = temp_project(
            r#"
                [package]
                name = "app"
                version = "0.1.0"
                edition = "2021"

                [workspace]

                [dependencies]
                light-fw-ui = { workspace = true, features = ["widget-list"] }

                [workspace.dependencies]
                light-fw-ui = { version = "0.23", default-features = false, features = ["widget-table"] }
            "#,
        );
        assert_eq!(
            resolve_dependency_features(dir.path(), "light-fw-ui").expect("resolve"),
            Some(DependencyFeatures {
                features: vec!["widget-list".to_string(), "widget-table".to_string()],
                default_features: false,
            })
        );
    }

    /// Зависимость отсутствует (транзитивная) → `Ok(None)`.
    #[test]
    fn resolve_dependency_features_missing_dependency_returns_none() {
        let dir = temp_project(
            r#"
                [package]
                name = "app"
                version = "0.1.0"
                edition = "2021"

                [dependencies]
                light-fw-ui = "0.23"
            "#,
        );
        assert_eq!(
            resolve_dependency_features(dir.path(), "not-a-dependency").expect("resolve"),
            None
        );
    }

    /// Битый манифест — ошибка (вызывающий код использует консервативный
    /// fallback: элементы считаются доступными).
    #[test]
    fn resolve_dependency_features_broken_manifest_is_error() {
        let dir = temp_project("[dependencies]\nlight-fw-ui = { version = ");
        assert!(resolve_dependency_features(dir.path(), "light-fw-ui").is_err());
    }
}
