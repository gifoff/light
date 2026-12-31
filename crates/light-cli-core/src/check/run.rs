use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::Path;

use super::helpers::{
    attr_used, extract_attr_names, extract_tag_names, is_interactive, is_standard_tag, meta_to_info,
};
use super::types::{AvailableComponent, CheckReport, ComponentInfo, Conflict};
use crate::manifest::DependencyFeatures;
use crate::metadata::load_installed;
use crate::project::analyze_project;
use crate::registry::ComponentRegistry;
use crate::report::ProjectReport;

/// Проверяет наличие компонентов в проекте.
///
/// Возвращает `true`, если проект готов к запуску (все компоненты на месте
/// либо пользователь/автоматика согласились на установку), и `false`, если
/// пользователь отказался — вызывающий код должен завершиться с кодом 1.
///
/// В интерактивном режиме (stdin — TTY) спрашивает пользователя «(Y/n):».
/// В неинтерактивном (CI, пайплайн, `echo Y | light build`) — **не** блокируется
/// на чтении stdin, а устанавливает недостающие компоненты автоматически,
/// чтобы `light build` / `light dev` не зависали.
///
/// # Аргументы
/// * `project_root` — корневой каталог проекта (где лежит `Cargo.toml`).
/// * `install_fn` — колбэк для установки компонента (имя → `Result<()>`).
/// * `auto_install` — разрешена ли автоматическая установка. Если `false`
///   (флаг `--no-auto-install`) — компоненты **не** устанавливаются ни в каком
///   режиме: показывается предупреждение и ручные инструкции `light add`,
///   а функция возвращает `false`.
pub fn ensure_components_present(
    project_root: &Path,
    install_fn: &dyn Fn(&str) -> crate::Result<()>,
    auto_install: bool,
) -> crate::Result<bool> {
    let report = analyze_project(project_root)?;
    if report.missing.is_empty() {
        return Ok(true);
    }

    let block = format_missing_block(&report);
    print!("{block}");
    io::stdout().flush()?;

    // Флаг --no-auto-install отключает установку вообще (в любом режиме).
    if !auto_install {
        eprintln!(
            "Автоматическая установка отключена (--no-auto-install): \
             установите компоненты вручную."
        );
        for name in &report.missing {
            eprintln!("  light add {}", name.name);
        }
        return Ok(false);
    }

    let interactive = is_interactive();
    let answer = if interactive {
        print!("Установить их автоматически? (Y/n): ");
        io::stdout().flush()?;
        let mut line = String::new();
        io::stdin().read_line(&mut line)?;
        parse_yn(&line)
    } else {
        // Неинтерактивный режим (CI, пайплайн, агент): не читаем stdin, иначе
        // build/dev зависнут на блокирующем `read_line`; устанавливаем
        // автоматически, как если бы ответили «Y».
        eprintln!(
            "Неинтерактивный режим: устанавливаю недостающие компоненты \
             автоматически."
        );
        true
    };

    if !answer {
        // Пользователь отказался — показываем ручные инструкции.
        for name in &report.missing {
            eprintln!("  light add {}", name.name);
        }
        return Ok(false);
    }

    // Устанавливаем каждый недостающий компонент.
    for name in &report.missing {
        eprintln!("⏳ Установка {}…", name.name);
        eprintln!("  → cargo check…");
        install_fn(&name.name)?;
        eprintln!("  ✅ Компонент установлен.");
    }
    Ok(true)
}

/// Форматирует блок «⚠️ Обнаружены недостающие компоненты» по спецификации ТЗ.
///
/// Для каждого недостающего компонента ищет первый тег из его `provides.elements`,
/// который встречается в сканированных шаблонах, и добавляет `(для <tag>)`.
pub fn format_missing_block(report: &ProjectReport) -> String {
    let registry = ComponentRegistry::builtin();
    let mut out = String::from("⚠️ Обнаружены недостающие компоненты:\n");
    for comp in &report.missing {
        let info = registry.by_name(&comp.name);
        let tag_hint = info
            .and_then(|c| {
                c.provides
                    .elements
                    .iter()
                    .find(|el| report.scan.tags.contains_key(*el))
            })
            .map(|el| format!(" (для <{el}>)"))
            .unwrap_or_default();
        out.push_str(&format!("   - {}{}\n", comp.name, tag_hint));
    }
    out
}

/// Разбирает ответ пользователя: пустая строка / "y" / "yes" (без учёта
/// регистра) → `true`; иначе → `false`.
pub fn parse_yn(line: &str) -> bool {
    let trimmed = line.trim().to_lowercase();
    matches!(trimmed.as_str(), "" | "y" | "yes")
}

// ─────────────────────────── Умная проверка (Этап 1 Plugin API) ────────────────
//
// Три категории использованных тегов:
//   * **установлено** — тег предоставляется установленным компонентом;
//   * **доступно**    — тег не установлен, но есть во встроенном реестре
//                       (можно подключить через `light add`);
//   * **неизвестно**  — тег не из стандартного HTML и его нет в реестре
//                       (возможно, нужен плагин — см. `light search`).

/// Извлекает имена использованных тегов из всех `templates/**/*.html`.
///
/// Простой regex-разбор: после каждой `<` читаем до первого пробела/`>`/`/>`
/// имя, начинающееся с буквы. Не разбирает вложенность и комментарии —
/// достаточно для сопоставления с реестром (это не парсер шаблонов).
pub fn scan_used_tags(project_root: &Path) -> crate::Result<BTreeMap<String, usize>> {
    let templates_dir = project_root.join("templates");
    let mut tags: BTreeMap<String, usize> = BTreeMap::new();
    if !templates_dir.exists() {
        return Ok(tags);
    }
    let walker = ignore::WalkBuilder::new(&templates_dir)
        .hidden(true)
        .filter_entry(|e| e.file_name() != "target")
        .build();
    for entry in walker {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("html") {
            continue;
        }
        let text = std::fs::read_to_string(path)?;
        extract_tag_names(&text, &mut tags);
    }
    Ok(tags)
}

/// Чистое сопоставление использованных тегов с установленными компонентами.
/// Используется как ядро [`build_check_report`] и для unit-тестов.
///
/// Эквивалент [`compare_tags_with_features`] с пустой картой фич: фичи
/// неизвестны, все элементы установленных компонентов считаются включёнными
/// (старое поведение — существующие тесты не ломаются).
pub fn compare_tags(used: &BTreeMap<String, usize>, installed: &[ComponentInfo]) -> CheckReport {
    compare_tags_with_features(used, installed, &BTreeMap::new())
}

/// Сканирует имена атрибутов в шаблонах (для unused-проверки).
pub fn scan_used_attrs(project_root: &Path) -> crate::Result<BTreeMap<String, usize>> {
    let templates_dir = project_root.join("templates");
    let mut attrs: BTreeMap<String, usize> = BTreeMap::new();
    if !templates_dir.exists() {
        return Ok(attrs);
    }
    let walker = ignore::WalkBuilder::new(&templates_dir)
        .hidden(true)
        .filter_entry(|e| e.file_name() != "target")
        .build();
    for entry in walker {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("html") {
            continue;
        }
        let text = std::fs::read_to_string(path)?;
        extract_attr_names(&text, &mut attrs);
    }
    Ok(attrs)
}

/// Чистое сопоставление использованных тегов с установленными компонентами,
/// с учётом фич зависимостей (`dependency_features`) и использованных
/// атрибутов (`used_attrs`) для unused-проверки.
///
/// Тег считается «установленным», только если компонент, предоставляющий его,
/// включает этот элемент фичами зависимости (см.
/// [`crate::registry::ComponentInfo::is_element_enabled`]). Если фичи
/// зависимости неизвестны (нет записи в карте) или у записи реестра пустая
/// `features` — элемент считается включённым (консервативный fallback: лучше
/// не показать подсказку, чем выдать ложную).
pub fn compare_tags_with_features(
    used: &BTreeMap<String, usize>,
    installed: &[ComponentInfo],
    dependency_features: &BTreeMap<String, DependencyFeatures>,
) -> CheckReport {
    compare_tags_with_features_and_attrs(used, installed, dependency_features, &BTreeMap::new())
}

/// Как [`compare_tags_with_features`], дополнительно учитывает атрибуты
/// шаблонов (`used_attrs`) при определении неиспользуемых компонентов.
pub fn compare_tags_with_features_and_attrs(
    used: &BTreeMap<String, usize>,
    installed: &[ComponentInfo],
    dependency_features: &BTreeMap<String, DependencyFeatures>,
    used_attrs: &BTreeMap<String, usize>,
) -> CheckReport {
    let registry = ComponentRegistry::builtin();

    // Тег → обладатели (установленные компоненты, предоставляющие этот тег
    // с включённым элементом).
    let mut tag_owners: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for comp in installed {
        for tag in &comp.provides.elements {
            let enabled = registry
                .by_name(&comp.crate_name)
                .map(|info| match dependency_features.get(&comp.crate_name) {
                    Some(state) => {
                        info.is_element_enabled(tag, state.default_features, &state.features)
                    }
                    None => true,
                })
                .unwrap_or(true);
            if enabled {
                tag_owners
                    .entry(tag.clone())
                    .or_default()
                    .push(comp.crate_name.clone());
            }
        }
    }
    let installed_tags: std::collections::HashSet<&str> =
        tag_owners.keys().map(String::as_str).collect();

    // Классификация использованных тегов.
    let mut available: Vec<(AvailableComponent, Option<String>)> = Vec::new();
    let mut unknown: Vec<String> = Vec::new();
    let mut seen: std::collections::BTreeSet<(String, Option<String>)> =
        std::collections::BTreeSet::new();
    for tag in used.keys() {
        if is_standard_tag(tag) {
            continue;
        }
        if installed_tags.contains(tag.as_str()) {
            continue;
        }
        // Недостает: ищем в реестре.
        if let Some(info) = registry.component_for_element(tag) {
            // Фича, открывающая тег (None — элемент доступен всегда).
            // Дедупликация по (crate_name, feature): `<dialog>` (без фичи) и
            // `<list>` (фича `widget-list`) одного крейта — разные подсказки;
            // одинаковые (crate, feature) схлопываются (как раньше для
            // `checkbox`/`radio`).
            let feature = info.feature_for_element(tag).map(str::to_string);
            if seen.insert((info.name.clone(), feature.clone())) {
                available.push((
                    AvailableComponent {
                        tag: tag.clone(),
                        crate_name: info.name.clone(),
                        requirement: info.requirement(),
                    },
                    feature,
                ));
            }
        } else {
            unknown.push(tag.clone());
        }
    }
    // Дедупликация по (crate_name, feature); сортировка по (crate_name,
    // feature, tag).
    available.sort_by(|a, b| {
        (a.0.crate_name.as_str(), a.1.as_deref(), a.0.tag.as_str()).cmp(&(
            b.0.crate_name.as_str(),
            b.1.as_deref(),
            b.0.tag.as_str(),
        ))
    });
    let available: Vec<AvailableComponent> = available.into_iter().map(|(a, _)| a).collect();

    // Неиспользуемые: установлены, но их элементы/атрибуты/директивы не
    // встречены в шаблонах (атрибуты могут иметь префиксы `:`, `@`, `v-`).
    let unused: Vec<ComponentInfo> = installed
        .iter()
        .filter(|c| {
            !c.provides.elements.iter().any(|t| used.contains_key(t))
                && !c
                    .provides
                    .attributes
                    .iter()
                    .any(|a| attr_used(used, a) || attr_used(used_attrs, a))
                && !c
                    .provides
                    .directives
                    .iter()
                    .any(|d| attr_used(used, d) || attr_used(used_attrs, d))
        })
        .cloned()
        .collect();

    // Конфликты: тег, у которого ≥ 2 обладателей (только по включённым).
    let mut conflicts: Vec<Conflict> = Vec::new();
    for (tag, mut owners) in tag_owners {
        if owners.len() >= 2 {
            owners.sort();
            owners.dedup();
            if owners.len() >= 2 {
                conflicts.push(Conflict { tag, owners });
            }
        }
    }
    conflicts.sort_by(|a, b| a.tag.cmp(&b.tag));

    CheckReport {
        installed: installed.to_vec(),
        available,
        unknown,
        unused,
        conflicts,
        lock: crate::lockfile::LockCheck::default(),
    }
}

/// Строит [`CheckReport`] по проекту: сканирует теги, читает установленные
/// компоненты через `cargo metadata`, сопоставляет со встроенным реестром.
pub fn build_check_report(project_root: &Path) -> crate::Result<CheckReport> {
    let cargo_path = project_root.join("Cargo.toml");
    if !cargo_path.is_file() {
        return Err(crate::Error::Manifest(format!(
            "Cargo.toml не найден в {}",
            project_root.display()
        )));
    }
    let used = scan_used_tags(project_root)?;
    let installed_raw = load_installed(project_root)?;
    let installed: Vec<ComponentInfo> = installed_raw.into_iter().map(meta_to_info).collect();
    // Фичи установленных зависимостей из `Cargo.toml`: только для компонентов
    // с записью в реестре; при `None`/ошибке не добавляем (консервативный
    // fallback — см. [`compare_tags_with_features`]).
    let registry = ComponentRegistry::builtin();
    let mut dependency_features: BTreeMap<String, DependencyFeatures> = BTreeMap::new();
    for comp in &installed {
        if registry.by_name(&comp.crate_name).is_none() {
            continue;
        }
        if let Ok(Some(state)) =
            crate::manifest::resolve_dependency_features(project_root, &comp.crate_name)
        {
            dependency_features.insert(comp.crate_name.clone(), state);
        }
    }
    let used_attrs = scan_used_attrs(project_root)?;
    let mut report =
        compare_tags_with_features_and_attrs(&used, &installed, &dependency_features, &used_attrs);
    let store_root = crate::lockfile::default_store_root_opt();
    let issues = crate::lockfile::verify_project_lock(project_root, store_root.as_deref());
    let version = crate::lockfile::Lockfile::read(project_root)
        .ok()
        .map(|l| l.version);
    report.lock = crate::lockfile::LockCheck {
        present: crate::lockfile::Lockfile::path_in(project_root).is_file(),
        version,
        actual: issues.is_empty(),
        issues,
    };
    Ok(report)
}
