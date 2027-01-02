use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::helpers::{choose_feature, is_core_name, split_requirement};
use super::types::{AddOptions, AddPlan, RequiredComponent};
use crate::check::helpers::is_standard_tag;
use crate::check::run::scan_used_tags;
use crate::edit;
use crate::error::{Error, Result};
use crate::fetch::{Catalog, DependencyEntry, ResolvedComponent, SourceKind};
use crate::manifest::{
    DependencyFeatures, collect_dependency_details, has_package_section, read_cargo_toml,
    resolve_dependency_features, resolve_dependency_version,
};
use crate::metadata::load_installed;
use crate::registry::ComponentInfo;

/// Эффективный `include_pre`: явный `--pre` либо pre-release ядро проекта.
/// Stable-проекты сохраняют stable-only поведение.
pub(crate) fn effective_include_pre(opts: &AddOptions, core: Option<&semver::Version>) -> bool {
    opts.include_pre || core.is_some_and(|v| !v.pre.is_empty())
}

/// Строит план добавления компонента `name` в проект `project_root`.
pub fn plan_add(project_root: &Path, name: &str, opts: &AddOptions) -> Result<AddPlan> {
    let core = crate::manifest::resolve_core_version(project_root)
        .ok()
        .flatten();
    let catalog = Catalog::discover_with_pre(
        project_root,
        opts.offline,
        effective_include_pre(opts, core.as_ref()),
    );
    plan_add_with_catalog(project_root, name, opts, &catalog)
}

/// Проверяет конфликт по тегам элемента: новый компонент не должен «вытеснять»
/// уже установленного владельца общего элемента без `--force`.
///
/// Возврат:
/// - [`Error::Conflict`] — есть общий элемент с установленным компонентом и
///   не включён `--force`; структура (`tag`, `existing_crate`, `new_crate`)
///   используется CLI для интерактивного промпта.
/// - `Ok(Vec<(tag, new_crate)>)` — список приоритетов, которые нужно записать
///   в секцию `[plugins]` файла `light.lock` (только при `--force`).
///
/// Сравнение идёт по `provides.elements` — тем же данным, что использует
/// `light check` для построения отчёта о конфликтах (см. [`crate::check`]).
pub(crate) fn check_tag_conflict(
    component: &ResolvedComponent,
    project_root: &Path,
    opts: &AddOptions,
) -> Result<Vec<(String, String)>> {
    if component.provides.elements.is_empty() {
        return Ok(Vec::new());
    }
    let installed = load_installed(project_root)?;
    let mut priorities = Vec::new();
    for tag in &component.provides.elements {
        let existing = installed
            .iter()
            .filter(|m| m.crate_name != component.name)
            .find(|m| m.provides_elements.iter().any(|e| e == tag));
        match existing {
            Some(provider) if !opts.force => {
                return Err(Error::Conflict {
                    tag: tag.clone(),
                    existing_crate: provider.crate_name.clone(),
                    new_crate: component.name.clone(),
                });
            }
            Some(_provider) => {
                // --force: новый компонент вытесняет старого владельца тега;
                // приоритет фиксируется на стороне CLI через do_add.
                priorities.push((tag.clone(), component.name.clone()));
            }
            None => {}
        }
    }
    Ok(priorities)
}

/// Авто-фичи: фичи, нужные, чтобы включить все использованные в шаблонах
/// (ненормальные) элементы компонента, которые выключены в текущем состоянии
/// зависимости (`state`). Возвращает отсортированный (алфавитный) список.
///
/// Стандартные теги пропускаются: они поддерживаются ядром как обычный HTML
/// и не должны требовать фич (согласовано с `check`/`resolve`).
fn auto_features_for_component(
    info: &ComponentInfo,
    used_tags: &BTreeMap<String, usize>,
    state: &DependencyFeatures,
) -> Vec<String> {
    let mut features: BTreeSet<String> = BTreeSet::new();
    for tag in used_tags.keys() {
        if is_standard_tag(tag) {
            continue;
        }
        if !info.provides.elements.iter().any(|e| e.as_str() == tag) {
            continue;
        }
        if !info.is_element_enabled(tag, state.default_features, &state.features)
            && let Some(feature) = info.feature_for_element(tag)
        {
            features.insert(feature.to_string());
        }
    }
    features.into_iter().collect()
}

/// Tags handled natively by the template macro (`gen_element` in
/// `light-macros` plus preprocessed `window`/`include`). `check::is_standard_tag`
/// is NOT used: it also lists `dialog`/`table`, which are custom elements
/// (not macro builtins), so they must stay in `provides.elements`.
const MACRO_BUILTIN_TAGS: &[&str] = &[
    "div", "span", "h1", "h2", "h3", "h4", "h5", "button", "titlebar", "text", "password",
    "checkbox", "radio", "select", "image", "include", "window",
];

/// Enabled non-builtin tags of `info` for the resulting feature state,
/// sorted and deduped.
fn enabled_provides_elements(
    info: &ComponentInfo,
    default_features: bool,
    features: &[String],
) -> Vec<String> {
    let mut out = std::collections::BTreeSet::new();
    for tag in &info.provides.elements {
        if !MACRO_BUILTIN_TAGS.contains(&tag.as_str())
            && info.is_element_enabled(tag, default_features, features)
        {
            out.insert(tag.clone());
        }
    }
    out.into_iter().collect()
}

/// Фича уже активна в зависимости: явно указана в `state.features` либо все
/// её элементы покрываются `features["default"]` при включённых default-фичах.
/// Фича без записи в реестре (например, `async-runtime`) считается неактивной,
/// чтобы явные `--features` пользователя не терялись.
fn is_feature_active(info: &ComponentInfo, feature: &str, state: &DependencyFeatures) -> bool {
    if state.features.iter().any(|f| f == feature) {
        return true;
    }
    if !state.default_features {
        return false;
    }
    let Some(elements) = info.features.get(feature) else {
        return false;
    };
    let Some(default_elements) = info.features.get("default") else {
        return false;
    };
    !elements.is_empty()
        && elements
            .iter()
            .all(|el| default_elements.iter().any(|d| d == el))
}

/// Итоговый список фич крейта для плана: явные `opts.features` в порядке CLI,
/// затем авто-фичи в алфавитном порядке, дубликаты удалены.
fn merge_features(explicit: &[String], auto: &[String]) -> Vec<String> {
    let mut out = explicit.to_vec();
    for f in auto {
        if !out.contains(f) {
            out.push(f.clone());
        }
    }
    out
}

/// Строит план с явно заданным каталогом (подменяемый crates.io для тестов).
pub fn plan_add_with_catalog(
    project_root: &Path,
    name: &str,
    opts: &AddOptions,
    catalog: &Catalog,
) -> Result<AddPlan> {
    let cargo_path = project_root.join("Cargo.toml");
    if !cargo_path.is_file() {
        return Err(Error::Manifest(format!(
            "Cargo.toml не найден в {}",
            project_root.display()
        )));
    }
    let text = read_cargo_toml(&cargo_path)?;
    if !has_package_section(&text)? {
        return Err(Error::Manifest(
            "Cargo.toml не содержит секции [package]: укажите каталог приложения".to_string(),
        ));
    }

    let installed = collect_dependency_details(&text, project_root)?;
    let installed_names: Vec<&str> = installed.iter().map(|d| d.name.as_str()).collect();

    if installed_names.contains(&name) {
        return already_installed_plan(project_root, &text, name, opts, catalog);
    }

    let mut component = catalog.resolve(name)?;
    if let Some(version) = &opts.version {
        component.version = semver::Version::parse(version)?;
    }

    // Обёртка переименована: новый проект зависит от `light-fw`; старые
    // (опубликованные) проекты могут всё ещё использовать `light` — обе
    // версии дают версию ядра.
    let core = crate::manifest::resolve_core_version(project_root)?;
    if let Some(core) = &core
        && !crate::compatibility::core_matches(&component.core, core)
    {
        // Явная `--version`: только валидация, никогда не подменяем версией.
        if opts.version.is_some() {
            let mv = opts
                .version
                .clone()
                .unwrap_or_else(|| component.version.to_string());
            return Err(Error::Incompatible {
                component: name.to_string(),
                reason: crate::compatibility::incompatible_reason(
                    name,
                    &component.core,
                    core,
                    &mv,
                    &component.light_features,
                ),
            });
        }
        // Ядро проекта несовместимо с версией из реестра (например, проект на
        // 0.16, а реестр требует ^0.17). Ищем максимальную совместимую версию:
        // сначала локальный workspace/vendor, затем `remote.versions()` по
        // убыванию semver (`--pre` соблюдается). Если список версий есть и ни
        // одна не совместима — ошибка; если списка нет — прежний fallback на
        // последнюю remote-версию (C4).
        let local = catalog
            .resolve_local(name)?
            .and_then(|c| crate::compatibility::core_matches(&c.core, core).then_some(c));
        let compatible =
            local.or_else(|| catalog.resolve_remote_compatible(name, core).ok().flatten());
        let has_versions = catalog.has_remote_versions(name).unwrap_or(false);
        component = match compatible {
            Some(fresh) => fresh,
            None if has_versions => {
                return Err(Error::Incompatible {
                    component: name.to_string(),
                    reason: crate::compatibility::incompatible_reason(
                        name,
                        &component.core,
                        core,
                        &component.version.to_string(),
                        &component.light_features,
                    ),
                });
            }
            None => match catalog.resolve_remote_latest(name).ok().flatten() {
                Some(fresh) => fresh,
                None => {
                    return Err(Error::Incompatible {
                        component: name.to_string(),
                        reason: crate::compatibility::incompatible_reason(
                            name,
                            &component.core,
                            core,
                            &component.version.to_string(),
                            &component.light_features,
                        ),
                    });
                }
            },
        };
    }

    // Этап 2 Plugin API: проверка по `conflicts` (имена крейтов из манифеста) —
    // новый компонент явно несовместим с установленным крейтом.
    for conflict in &component.conflicts {
        if installed_names.iter().any(|n| n == conflict) {
            return Err(Error::Conflict {
                tag: conflict.clone(),
                existing_crate: conflict.clone(),
                new_crate: name.to_string(),
            });
        }
    }

    // Конфликт по тегам элемента (`provides.elements`): новый «вытесняет»
    // установленного владельца, если только не включён `--force`. При `--force`
    // получаем список приоритетов для записи в light.lock секцию [plugins].
    let plugin_priorities = check_tag_conflict(&component, project_root, opts)?;

    let feature = match &opts.feature {
        Some(feature) => feature.clone(),
        None => choose_feature(&text, name)?,
    };
    let creates_feature = !edit::has_feature(&text, &feature)?;

    let dependency = catalog.dependency_entry(&component)?;

    let mut requires = Vec::new();
    for requirement in &component.requires {
        let (dep_name, _) = split_requirement(requirement);
        if is_core_name(dep_name) || installed_names.contains(&dep_name) {
            continue;
        }
        if requires
            .iter()
            .any(|r: &RequiredComponent| r.name == dep_name)
        {
            continue;
        }
        let resolved = catalog.resolve(dep_name)?;
        requires.push(RequiredComponent {
            name: dep_name.to_string(),
            dependency: catalog.dependency_entry(&resolved)?,
        });
    }

    // Авто-фичи: у нового компонента default-фичи считаются включёнными
    // (`light add` не выключает default-фичи крейта), явные `--features` —
    // уже включёнными.
    let used_tags = scan_used_tags(project_root)?;
    let crate_features = match catalog.registry().by_name(name) {
        Some(info) => {
            let state = DependencyFeatures {
                default_features: true,
                features: opts.features.clone(),
            };
            merge_features(
                &opts.features,
                &auto_features_for_component(info, &used_tags, &state),
            )
        }
        None => opts.features.clone(),
    };
    let light_features = component.light_features.clone();
    let mut provides_elements = catalog
        .registry()
        .by_name(name)
        .map(|info| enabled_provides_elements(info, true, &crate_features))
        .unwrap_or_default();
    for req in &requires {
        if let Some(info) = catalog.registry().by_name(&req.name) {
            provides_elements.extend(enabled_provides_elements(info, true, &[]));
        }
    }
    provides_elements.sort();
    provides_elements.dedup();
    // Only missing tags: plan/dry-run show what will actually be added.
    let existing = edit::existing_provides_elements(&text)?;
    provides_elements.retain(|tag| !existing.iter().any(|e| e == tag));
    Ok(AddPlan {
        component,
        dependency,
        crate_features,
        light_features,
        feature,
        creates_feature,
        already_installed: false,
        requires,
        plugin_priorities,
        provides_elements,
    })
}

/// План для уже установленного компонента: ничего не меняет, но и не ошибка.
fn already_installed_plan(
    project_root: &Path,
    text: &str,
    name: &str,
    opts: &AddOptions,
    catalog: &Catalog,
) -> Result<AddPlan> {
    let current = resolve_dependency_version(project_root, name)?;
    if let (Some(requested), Some(current)) = (&opts.version, &current)
        && current.to_string() != *requested
    {
        // Повторный `add` с явной версией ≠ текущей. Это не «конфликт по
        // тегу» (см. [`Error::Conflict`]), но переиспользуем тот же вариант
        // для согласованности вывода: `tag` содержит всю диагностику.
        return Err(Error::Conflict {
            tag: format!("{name} уже установлен (версия {current}), запрошена {requested}"),
            existing_crate: name.to_string(),
            new_crate: name.to_string(),
        });
    }
    let version = current.unwrap_or_else(|| semver::Version::new(0, 0, 0));
    let info = catalog.registry().by_name(name);
    let local = catalog.resolve_local(name)?;
    let (source, path) = match &local {
        Some(resolved) => (resolved.source, resolved.path.clone()),
        None => (SourceKind::CratesIo, None),
    };
    let component = ResolvedComponent {
        name: name.to_string(),
        version: version.clone(),
        core: info
            .map(|i| i.core_requirement.clone())
            .unwrap_or(semver::VersionReq::STAR),
        light_features: info.map(|i| i.light_features.clone()).unwrap_or_default(),
        provides: info.map(|i| i.provides.clone()).unwrap_or_default(),
        requires: Vec::new(),
        conflicts: Vec::new(),
        source,
        path,
    };
    let feature = match &opts.feature {
        Some(feature) => feature.clone(),
        None => choose_feature(text, name)?,
    };
    // Авто-фичи для уже установленного компонента: состояние берётся из
    // манифеста (`resolve_dependency_features`); при отсутствии/ошибке
    // авто-фичи не добавляются (консервативно, без ложных изменений).
    // Фичи, уже активные в зависимости, исключаются; если ничего не
    // осталось — план остаётся идемпотентным (без изменений).
    let used_tags = scan_used_tags(project_root)?;
    let state = resolve_dependency_features(project_root, name)?;
    let crate_features = match &state {
        Some(state) => match info {
            Some(info) => merge_features(
                &opts.features,
                &auto_features_for_component(info, &used_tags, state),
            )
            .into_iter()
            .filter(|f| !is_feature_active(info, f, state))
            .collect(),
            None => opts.features.clone(),
        },
        None => opts.features.clone(),
    };
    let mut provides_elements = match (info, &state) {
        (Some(info), Some(state)) => {
            let mut resulting = state.features.clone();
            for f in &crate_features {
                if !resulting.contains(f) {
                    resulting.push(f.clone());
                }
            }
            enabled_provides_elements(info, state.default_features, &resulting)
        }
        (Some(info), None) => enabled_provides_elements(info, true, &crate_features),
        (None, _) => Vec::new(),
    };
    let existing = edit::existing_provides_elements(text)?;
    provides_elements.retain(|tag| !existing.iter().any(|e| e == tag));
    Ok(AddPlan {
        component,
        dependency: DependencyEntry::Version(version.to_string()),
        feature,
        crate_features,
        light_features: info.map(|i| i.light_features.clone()).unwrap_or_default(),
        creates_feature: false,
        already_installed: true,
        requires: Vec::new(),
        plugin_priorities: Vec::new(),
        provides_elements,
    })
}
