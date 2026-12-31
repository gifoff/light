//! ТЗ 0.25.0 S2.6a (C4): проверка совместимости компонента с проектом
//! ДО скачивания `.crate`.
//!
//! Использует встроенный реестр (`core_requirement`, `light_features`) и
//! конфигурацию проекта (`Cargo.toml`: версия ядра, фичи `light-fw`). Возвращает
//! структурированную [`Diagnostic`] («что → почему → что делать») без сети;
//! вызывающий код (`search`/`add`/`init`/`update`) не запускает загрузку при
//! несовместимости.

use std::path::Path;

use crate::diagnostics::Diagnostic;
use crate::manifest::{
    collect_dependency_details, read_cargo_toml, resolve_core_version, resolve_dependency_features,
    resolve_dependency_version,
};
use crate::metadata::LIGHT_CORE_VERSION;
use crate::registry::ComponentInfo;

/// Проверяет `core`-требование против версии ядра с единым правилом
/// pre-release/build-метаданных: у текущей версии они срезаются (как в
/// `metadata::installed::check_core` и `light-vdom`), требование — как есть.
pub fn core_matches(req: &semver::VersionReq, current: &semver::Version) -> bool {
    let mut effective = current.clone();
    effective.pre = semver::Prerelease::EMPTY;
    effective.build = semver::BuildMetadata::EMPTY;
    req.matches(&effective)
}

/// Человекочитаемая причина несовместимости ядра (сохраняет прежние
/// подстроки: `Компонент ... требует ядро ...`, `в проекте ...`,
/// `light add <name>@<версия>`).
pub fn incompatible_reason(
    name: &str,
    required: &semver::VersionReq,
    current: &semver::Version,
    version: &str,
    light_features: &[String],
) -> String {
    let features = if light_features.is_empty() {
        String::new()
    } else {
        format!(" Требуемые фичи light-fw: {}.", light_features.join(", "))
    };
    let pre_hint = if !current.pre.is_empty() {
        format!(" (ядро pre-release: попробуйте `light add {name} --pre` для pre-release версий)")
    } else {
        String::new()
    };
    format!(
        "Компонент {name} требует ядро {required}, но в проекте {current}.{features} \
         Обновите проект до версии ядра, совместимой с {required}, \
         или установите компонент вручную: light add {name}@{version}{pre_hint}"
    )
}

/// Диагностика несовместимости ядра (код `incompatible_component`).
pub fn incompatible_core_diagnostic(
    name: &str,
    required: &semver::VersionReq,
    current: &semver::Version,
    version: &str,
    light_features: &[String],
) -> Diagnostic {
    let reason = incompatible_reason(name, required, current, version, light_features);
    let features_note = if light_features.is_empty() {
        String::new()
    } else {
        format!("; требуемые фичи: {}", light_features.join(", "))
    };
    Diagnostic::new(
        "incompatible_component",
        format!("компонент `{name}` несовместим: {reason}"),
        format!("требуемое ядро {required} несовместимо с ядром проекта {current}{features_note}"),
        format!(
            "обновите ядро проекта до версии, совместимой с {required}, или установите \
             совместимую версию: `light add {name}@{version}`; проверьте `light check` и \
             `light doctor`"
        ),
    )
}

/// Проверяет запись встроенного реестра против проекта до скачивания.
///
/// * `current_core` — версия ядра проекта (или НЕТ, если проект без ядра/новый);
/// * `features_can_be_enabled` — `true` для операций, которые сами допишут
///   `light_features` в `light-fw` (`light add`); `false` для `search`/`update`,
///   где отсутствие обязательной фичи при `default-features = false` —
///   несовместимость конфигурации.
pub fn precheck_registry_component(
    project_root: &Path,
    name: &str,
    info: &ComponentInfo,
    current_core: Option<&semver::Version>,
    features_can_be_enabled: bool,
) -> std::result::Result<(), Diagnostic> {
    if let Some(core) = current_core
        && !core_matches(&info.core_requirement, core)
    {
        let version = info.latest_version.to_string();
        return Err(incompatible_core_diagnostic(
            name,
            &info.core_requirement,
            core,
            &version,
            &info.light_features,
        ));
    }
    if !features_can_be_enabled
        && !info.light_features.is_empty()
        && let Some(missing) = missing_required_features(project_root, &info.light_features)
    {
        return Err(Diagnostic::new(
            "incompatible_features",
            format!(
                "компонент `{name}` несовместим: требуются фичи `light-fw`: {}",
                info.light_features.join(", ")
            ),
            format!(
                "в проекте отключены default-фичи `light-fw` и не включены обязательные \
                 фичи: {}",
                missing.join(", ")
            ),
            format!(
                "включите фичи `{}` в зависимости `light-fw` в Cargo.toml или выполните \
                 `light add {name}`",
                missing.join("`, `")
            ),
        ));
    }
    Ok(())
}

/// Список обязательных `light_features`, отсутствующих в конфигурации
/// `light-fw` проекта, когда `default-features = false`.
pub(crate) fn missing_required_features(
    project_root: &Path,
    required: &[String],
) -> Option<Vec<String>> {
    if !project_root.join("Cargo.toml").is_file() {
        return None;
    }
    let meta = ["light-fw", "light"].into_iter().find_map(|name| {
        resolve_dependency_features(project_root, name)
            .ok()
            .flatten()
    });
    let state = meta?;
    if state.default_features {
        return None;
    }
    let missing: Vec<String> = required
        .iter()
        .filter(|f| !state.features.iter().any(|enabled| enabled == *f))
        .cloned()
        .collect();
    (!missing.is_empty()).then_some(missing)
}

/// Версия ядра проекта для pre-download проверок: явная зависимость проекта,
/// иначе версия текущего CLI (для проектов без Cargo.toml/ядра, например поиск
/// вне проекта).
pub fn project_core_or_cli(project_root: &Path) -> Option<semver::Version> {
    resolve_core_version(project_root)
        .ok()
        .flatten()
        .or_else(|| semver::Version::parse(LIGHT_CORE_VERSION).ok())
}

/// Версия ядра только для «современных» проектов (`light-fw`/`light-fw-core`).
/// Устаревшая обёртка `light` не проверяется (совместимость старых проектов).
pub fn modern_core_version(project_root: &Path) -> Option<semver::Version> {
    let cargo = project_root.join("Cargo.toml");
    let text = read_cargo_toml(&cargo).ok()?;
    let deps = collect_dependency_details(&text, project_root).ok()?;
    let modern = deps
        .iter()
        .any(|d| d.name == "light-fw" || d.name == "light-fw-core");
    if !modern {
        return None;
    }
    resolve_core_version(project_root).ok().flatten()
}

/// Проверка pre-download для `light search` (перед `RemoteRegistry::download_crate`):
/// возвращает `Err(Diagnostic)` при несовместимости записи встроенного реестра
/// с проектом. Если имя не известно реестру — проверка не блокирует.
pub fn precheck_search_selection(
    project_root: &Path,
    name: &str,
    registry: &crate::registry::ComponentRegistry,
) -> std::result::Result<(), Diagnostic> {
    let Some(info) = registry.by_name(name) else {
        return Ok(());
    };
    let core = project_core_or_cli(project_root);
    precheck_registry_component(project_root, name, info, core.as_ref(), false)
}

/// Проверка совместимости в `light add`: ядро проекта против требования
/// компонента (фичи `add` допишет сам). Возвращает `Diagnostic` при
/// несовместимости.
pub fn precheck_add_component(
    project_root: &Path,
    name: &str,
    version: &str,
    core_req: &semver::VersionReq,
    light_features: &[String],
) -> std::result::Result<(), Diagnostic> {
    let Some(core) = resolve_core_version(project_root).ok().flatten() else {
        return Ok(());
    };
    if core_matches(core_req, &core) {
        return Ok(());
    }
    Err(incompatible_core_diagnostic(
        name,
        core_req,
        &core,
        version,
        light_features,
    ))
}

/// Проверка pre-download для `light update`: запись встроенного реестра против
/// ядра современного проекта (`light-fw`/`light-fw-core`).
pub fn precheck_update_component(
    project_root: &Path,
    name: &str,
    info: &ComponentInfo,
) -> std::result::Result<(), Diagnostic> {
    let Some(core) = modern_core_version(project_root) else {
        return Ok(());
    };
    precheck_registry_component(project_root, name, info, Some(&core), false)
}

/// Проверка `light init --with`: запись реестра против версии ядра нового
/// проекта (каталог ещё не создан, поэтому только core-требование).
pub fn precheck_init_component(
    name: &str,
    info: &ComponentInfo,
    project_core: &semver::Version,
) -> std::result::Result<(), Diagnostic> {
    precheck_registry_component(Path::new(""), name, info, Some(project_core), false)
}

/// Проверка `precheck_*` + извлечение версии зависимости проекта (для тестов
/// и единого доступа).
pub fn dependency_version(project_root: &Path, name: &str) -> Option<semver::Version> {
    resolve_dependency_version(project_root, name)
        .ok()
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::ComponentRegistry;
    use std::path::PathBuf;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "light-compat-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp");
        dir
    }

    fn old_project(name: &str) -> (PathBuf, semver::Version) {
        let dir = temp_dir(name);
        let reg = ComponentRegistry::builtin();
        let req = &reg
            .by_name("light-fw-element-form")
            .expect("component")
            .core_requirement;
        let minor = req.comparators[0].minor.unwrap_or(0);
        let old = semver::Version::new(0, minor.saturating_sub(1), 0);
        std::fs::write(
            dir.join("Cargo.toml"),
            format!(
                "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
                 [dependencies]\nlight-fw = \"{}\"\n",
                old
            ),
        )
        .expect("write");
        (dir, old)
    }

    #[test]
    fn core_matches_ignores_prerelease_of_current() {
        let req = semver::VersionReq::parse("^0.24").unwrap();
        let current = semver::Version::parse("0.24.0-alpha.1").unwrap();
        assert!(core_matches(&req, &current));
        let old = semver::Version::parse("0.23.0").unwrap();
        assert!(!core_matches(&req, &old));
    }

    #[test]
    fn precheck_reports_core_mismatch_with_what_why_action() {
        let (dir, old) = old_project("core");
        let reg = ComponentRegistry::builtin();
        let info = reg.by_name("light-fw-element-form").unwrap();
        let err = precheck_registry_component(&dir, info.name.as_str(), info, Some(&old), false)
            .expect_err("incompatible");
        assert_eq!(err.code, "incompatible_component");
        assert!(
            err.what
                .contains("компонент `light-fw-element-form` несовместим")
        );
        assert!(err.what.contains(&old.to_string()));
        assert!(err.why.contains("требуемое ядро"));
        assert!(err.action.contains("light add light-fw-element-form@"));
        assert!(err.what.contains("elements-form"));
    }

    #[test]
    fn precheck_reports_missing_light_features_when_defaults_disabled() {
        let dir = temp_dir("features");
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [dependencies]\nlight-fw = { version = \"0.25\", default-features = false }\n",
        )
        .expect("write");
        let reg = ComponentRegistry::builtin();
        let info = reg.by_name("light-fw-element-form").unwrap();
        let core = semver::Version::new(0, 25, 0);
        let err = precheck_registry_component(&dir, info.name.as_str(), info, Some(&core), false)
            .expect_err("missing features");
        assert_eq!(err.code, "incompatible_features");
        assert!(err.what.contains("elements-form"));
        assert!(err.why.contains("default-фичи"), "{}", err.why);
        assert!(err.action.contains("light add light-fw-element-form"));
        // add сам допишет фичи — для add это не блокер.
        assert!(
            precheck_registry_component(&dir, info.name.as_str(), info, Some(&core), true).is_ok()
        );
    }

    /// `light init --with`: запись реестра, требующая другое ядро, отклоняется
    /// структурированной диагностикой до создания файлов.
    #[test]
    fn init_precheck_rejects_incompatible_registry_entry() {
        let info = ComponentInfo {
            name: "light-fw-x".to_string(),
            kind: crate::manifest::ComponentKind::Element,
            display_name: "X".to_string(),
            latest_version: semver::Version::new(1, 0, 0),
            core_requirement: semver::VersionReq::parse("^9.0").unwrap(),
            light_features: vec!["x-feature".to_string()],
            provides: Default::default(),
            features: Default::default(),
        };
        let core = semver::Version::new(0, 24, 0);
        let err = precheck_init_component("light-fw-x", &info, &core).expect_err("incompatible");
        assert_eq!(err.code, "incompatible_component");
        assert!(err.what.contains("компонент `light-fw-x` несовместим"));
        assert!(err.what.contains("x-feature"), "{}", err.what);
        assert!(err.why.contains("^9.0"), "{}", err.why);
        assert!(
            err.action.contains("light add light-fw-x@"),
            "{}",
            err.action
        );
    }
}
