use std::path::{Path, PathBuf};

use crate::manifest::{
    has_package_section, read_cargo_toml, resolve_core_version, resolve_dependency_version,
};
use crate::project::analyze_project;
use crate::registry::ComponentRegistry;

use super::probe::{EnvironmentProbe, MIN_RUST_VERSION};
use super::types::{
    ComponentStatus, DoctorIssue, DoctorReport, EnvironmentSection, ProjectSection, RegistryInfo,
    Severity, SourcesSection,
};

fn issue(severity: Severity, message: String) -> DoctorIssue {
    DoctorIssue::new(severity, message)
}

fn issue_action(severity: Severity, message: String, action: String) -> DoctorIssue {
    DoctorIssue::with_action(severity, message, action)
}

pub(crate) fn push_check(out: &mut String, version: Option<&str>, program: &str, required: bool) {
    match version {
        Some(v) => out.push_str(&format!("  ✓ {program} {v}\n")),
        None if required => out.push_str(&format!("  ✗ {program} не найден\n")),
        None => out.push_str(&format!("  ⚠ {program} не найден (не обязательно)\n")),
    }
}

/// Запускает диагностику проекта `project_root`.
pub fn doctor(
    project_root: &Path,
    probe: &dyn EnvironmentProbe,
) -> std::result::Result<DoctorReport, crate::error::Error> {
    let mut issues = Vec::new();

    let environment = check_environment(probe, &mut issues);
    let registry = check_registry(project_root, probe, &mut issues);
    let (project, components) = check_project(project_root, &mut issues)?;
    let sources = check_sources(project_root);

    Ok(DoctorReport {
        environment,
        sources,
        project,
        registry,
        components,
        issues,
    })
}

/// Аддитивный статус локальных источников (pack/store) для `doctor`.
fn check_sources(project_root: &Path) -> SourcesSection {
    let pack_dir = std::env::var("LIGHT_PACKS")
        .ok()
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            let candidate = project_root.join("packs");
            candidate.is_dir().then_some(candidate)
        });
    #[cfg(feature = "archive")]
    let (store_root, store_entries) = match crate::store::default_store_root() {
        Ok((root, _)) => {
            let entries = crate::store::Store::open(&root).list().unwrap_or_default();
            (Some(root), entries.len())
        }
        Err(_) => (None, 0),
    };
    #[cfg(not(feature = "archive"))]
    let (store_root, store_entries): (Option<PathBuf>, usize) = (None, 0);
    SourcesSection {
        pack_dir: pack_dir.as_ref().map(|p| p.display().to_string()),
        pack_available: pack_dir.is_some_and(|p| p.is_dir()),
        store_root: store_root.as_ref().map(|p| p.display().to_string()),
        store_entries,
        store_available: store_root.is_some_and(|p| p.is_dir()),
        order: vec![
            "workspace".to_string(),
            "vendor".to_string(),
            "pack".to_string(),
            "store".to_string(),
            "crates.io".to_string(),
        ],
    }
}

fn check_environment(
    probe: &dyn EnvironmentProbe,
    issues: &mut Vec<DoctorIssue>,
) -> EnvironmentSection {
    let rustc = probe.rustc_version();
    let cargo = probe.cargo_version();
    let rustup = probe.rustup_version();
    let network = probe.network_reachable();

    match &rustc {
        Some(v) => {
            let min =
                semver::Version::new(MIN_RUST_VERSION.0, MIN_RUST_VERSION.1, MIN_RUST_VERSION.2);
            if *v < min {
                issues.push(issue(
                    Severity::Error,
                    format!(
                        "rustc {v} старше требуемой {}.{}.{}",
                        MIN_RUST_VERSION.0, MIN_RUST_VERSION.1, MIN_RUST_VERSION.2
                    ),
                ));
            }
        }
        None => issues.push(issue(Severity::Error, "rustc не найден в PATH".to_string())),
    }
    if cargo.is_none() {
        issues.push(issue(Severity::Error, "cargo не найден в PATH".to_string()));
    }
    if rustup.is_none() {
        issues.push(issue(
            Severity::Warning,
            "rustup не обнаружен (не обязательно)".to_string(),
        ));
    }
    if !network && !probe.is_offline() {
        issues.push(issue(
            Severity::Warning,
            "сеть crates.io недоступна — доступен только vendor/workspace".to_string(),
        ));
    }

    EnvironmentSection {
        rustc: rustc.map(|v| v.to_string()),
        cargo: cargo.map(|v| v.to_string()),
        rustup: rustup.map(|v| v.to_string()),
        network,
        cli: env!("CARGO_PKG_VERSION").to_string(),
    }
}

fn check_registry(
    project_root: &Path,
    probe: &dyn EnvironmentProbe,
    issues: &mut Vec<DoctorIssue>,
) -> RegistryInfo {
    let offline = probe.is_offline();
    let config_path = project_root.join("light.config.json");
    let (config, warning) = crate::registry_config::RegistryConfig::load(project_root);
    let valid = !(config_path.is_file() && warning.is_some());
    if config_path.is_file()
        && let Some(w) = &warning
    {
        issues.push(issue_action(
            Severity::Warning,
            format!("light.config.json некорректен: {w}"),
            "исправьте light.config.json или удалите его (используется реестр по умолчанию)"
                .to_string(),
        ));
    }
    let url_ok = config.url.starts_with("http://") || config.url.starts_with("https://");
    if !url_ok {
        issues.push(issue_action(
            Severity::Error,
            format!("URL реестра некорректен: {}", config.url),
            "установите валидный URL (http:// или https://) в секции registry light.config.json"
                .to_string(),
        ));
    }
    let builtin = ComponentRegistry::builtin();
    let builtin_ok = !builtin.all().is_empty()
        && builtin
            .all()
            .iter()
            .all(|info| !info.name.is_empty() && !info.core_requirement.to_string().is_empty());
    if !builtin_ok {
        issues.push(issue(
            Severity::Error,
            "встроенный реестр компонентов пуст или повреждён".to_string(),
        ));
    }
    if !offline && !probe.network_reachable() {
        issues.push(issue_action(
            Severity::Warning,
            format!("реестр {} недоступен (сеть)", config.url),
            "проверьте сеть или запустите `light doctor --offline`".to_string(),
        ));
    }
    RegistryInfo {
        url: config.url,
        valid,
        builtin_ok,
        offline,
    }
}

/// `requires`/`conflicts` установленных компонентов из локальных манифестов
/// (vendor/ workspace) — метаданные, когда они доступны офлайн.
fn check_dependency_metadata(
    project_root: &Path,
    installed: &[crate::manifest::Dependency],
    issues: &mut Vec<DoctorIssue>,
) {
    let installed_names: Vec<&str> = installed.iter().map(|d| d.name.as_str()).collect();
    let candidates = local_manifest_paths(project_root, &installed_names);
    for (name, path) in candidates {
        let Ok(text) = read_cargo_toml(&path) else {
            continue;
        };
        let Ok(Some(manifest)) = crate::manifest::parse_manifest_from_text(&text) else {
            continue;
        };
        for requirement in &manifest.requires.components {
            let parts: Vec<&str> = requirement.split_whitespace().collect();
            let Some(dep_name) = parts.first() else {
                continue;
            };
            if matches!(*dep_name, "light" | "light-fw" | "light-fw-core")
                || installed_names.contains(dep_name)
            {
                continue;
            }
            issues.push(issue_action(
                Severity::Error,
                format!("{name} требует {requirement}, но {dep_name} не установлен"),
                format!("light add {dep_name}"),
            ));
            let _ = parts;
        }
        for conflict in &manifest.conflicts {
            if installed_names.contains(&conflict.as_str()) {
                issues.push(issue_action(
                    Severity::Error,
                    format!("{name} конфликтует с установленным {conflict}"),
                    format!("light remove {conflict}"),
                ));
            }
        }
    }
}

/// Локальные Cargo.toml установленных компонентов: vendor/<name> и
/// workspace crates/<name> (или путь из workspace.dependencies).
fn local_manifest_paths(project_root: &Path, names: &[&str]) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    for name in names {
        let vendor = project_root.join("vendor").join(name).join("Cargo.toml");
        if vendor.is_file() {
            out.push((name.to_string(), vendor));
            continue;
        }
        if let Some(root) = crate::manifest::find_workspace_root(project_root)
            && let Ok(deps) = crate::manifest::read_workspace_dependencies(&root)
        {
            let dir = deps
                .iter()
                .find(|d| d.name == *name)
                .and_then(|d| d.path.clone())
                .unwrap_or_else(|| root.join("crates").join(name));
            let manifest = dir.join("Cargo.toml");
            if manifest.is_file() {
                out.push((name.to_string(), manifest));
            }
        }
    }
    out
}

fn check_project(
    project_root: &Path,
    issues: &mut Vec<DoctorIssue>,
) -> std::result::Result<(ProjectSection, Vec<ComponentStatus>), crate::error::Error> {
    let cargo_path = project_root.join("Cargo.toml");
    let cargo_toml = cargo_path.is_file();
    let mut package_section = false;
    if !cargo_toml {
        issues.push(issue(
            Severity::Error,
            "Cargo.toml не найден в указанном каталоге".to_string(),
        ));
    } else {
        let text = read_cargo_toml(&cargo_path)?;
        package_section = has_package_section(&text)?;
        if !package_section {
            issues.push(issue(
                Severity::Warning,
                "в Cargo.toml нет секции [package]".to_string(),
            ));
        }
    }

    let (installed, templates_found) = if cargo_toml {
        let report = analyze_project(project_root)?;
        (report.installed, report.scan.files.len())
    } else {
        (
            Vec::new(),
            crate::scan::scan_templates(project_root)?.files.len(),
        )
    };
    if templates_found == 0 {
        issues.push(issue(
            Severity::Warning,
            "не найдено ни одного *.html-шаблона (templates/)".to_string(),
        ));
    }

    let core_version = if cargo_toml {
        resolve_core_version(project_root)?
    } else {
        None
    };
    if core_version.is_none() && cargo_toml {
        issues.push(issue(
            Severity::Warning,
            "не удалось определить версию light-fw-core".to_string(),
        ));
    }

    let registry = ComponentRegistry::builtin();
    let mut components = Vec::new();
    for dep in &installed {
        let info = registry.by_name(&dep.name);
        let dep_version = resolve_dependency_version(project_root, &dep.name)?
            .or_else(|| info.map(|i| i.latest_version.clone()));
        // Единое правило pre-release (FIX7, FIX8b): ядро 0.21.0-alpha.1
        // считается 0.21.0 при проверке совместимости. Срезаем pre-release и
        // build-метаданные у ТЕКУЩЕЙ версии ядра перед матчем (не у требования),
        // как в `crate::metadata::installed::check_core` — иначе формальный
        // semver 2.0 не матчит `^0.21` против `0.21.0-alpha.1` и doctor
        // ложно помечает компонент «несовместим».
        let mut effective_core = core_version.clone();
        if let Some(v) = effective_core.as_mut() {
            v.pre = semver::Prerelease::EMPTY;
            v.build = semver::BuildMetadata::EMPTY;
        }
        let compatible = match (info, &effective_core) {
            (Some(info), Some(core)) => info.core_requirement.matches(core),
            _ => true,
        };
        if !compatible {
            let reason = info
                .map(|i| i.core_requirement.to_string())
                .unwrap_or_default();
            issues.push(issue_action(
                Severity::Error,
                format!(
                    "{} несовместим с light-fw-core {} (требуется {})",
                    dep.name,
                    core_version
                        .as_ref()
                        .map(|v| v.to_string())
                        .unwrap_or_default(),
                    reason
                ),
                format!("light add {} (совместимая версия)", dep.name),
            ));
        }
        if let Some(info) = info
            && !info.light_features.is_empty()
            && let Some(missing) =
                crate::compatibility::missing_required_features(project_root, &info.light_features)
        {
            issues.push(issue_action(
                Severity::Error,
                format!(
                    "{} требует фичи light-fw: {} (default-features = false)",
                    dep.name,
                    missing.join(", ")
                ),
                format!(
                    "включите фичи {} в зависимость light-fw или выполните `light add {}`",
                    missing.join(", "),
                    dep.name
                ),
            ));
        }
        components.push(ComponentStatus {
            name: dep.name.clone(),
            version: dep_version.map(|v| v.to_string()),
            compatible,
        });
    }

    check_dependency_metadata(project_root, &installed, issues);

    if project_root.join("AGENTS.md").is_file()
        && let Ok(status) = crate::init::agents_md_status(project_root)
        && status != crate::init::AgentsMdStatus::UpToDate
    {
        let reason = match status {
            crate::init::AgentsMdStatus::OutdatedTemplate => "шаблоны изменились",
            crate::init::AgentsMdStatus::MissingMarker => "нет маркера версии",
            crate::init::AgentsMdStatus::InvalidMarker => "маркер повреждён",
            crate::init::AgentsMdStatus::UpToDate | crate::init::AgentsMdStatus::MissingFile => "",
        };
        if !reason.is_empty() {
            issues.push(issue_action(
                Severity::Warning,
                format!("AGENTS.md устарел ({reason})"),
                "light init --update-agents".to_string(),
            ));
        }
    }

    let lock_path = project_root.join(crate::lockfile::LOCKFILE_NAME);
    let lockfile_present = lock_path.is_file();
    let store_root = crate::lockfile::default_store_root_opt();
    let lock_issues = if cargo_toml {
        crate::lockfile::verify_project_lock(project_root, store_root.as_deref())
    } else {
        Vec::new()
    };
    let lockfile_actual = lockfile_present && lock_issues.is_empty();
    let lock_version = crate::lockfile::Lockfile::read(project_root)
        .ok()
        .map(|l| l.version);
    let modern = installed
        .iter()
        .any(|d| d.name == "light-fw" || d.name == "light-fw-core")
        || crate::manifest::collect_dependency_details(
            &read_cargo_toml(&cargo_path).unwrap_or_default(),
            project_root,
        )
        .map(|deps| {
            deps.iter()
                .any(|d| d.name == "light-fw" || d.name == "light-fw-core")
        })
        .unwrap_or(false);
    let _ = modern;
    for lock_issue in &lock_issues {
        let severity = match lock_issue.severity {
            crate::lockfile::LockSeverity::Error => Severity::Error,
            crate::lockfile::LockSeverity::Warning => Severity::Warning,
        };
        issues.push(issue_action(
            severity,
            lock_issue.message.clone(),
            lock_issue.action.clone(),
        ));
    }

    let project = ProjectSection {
        cargo_toml,
        package_section,
        templates_found,
        lockfile_present,
        lockfile_actual,
        lock_version,
        lock_issues,
        core_version: core_version.map(|v| v.to_string()),
    };
    Ok((project, components))
}

/// Каталог проекта по умолчанию.
pub fn default_project_dir() -> PathBuf {
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}
