use std::collections::BTreeSet;
#[cfg(any(feature = "archive", test))]
use std::io::Read as _;
use std::path::Path;

use crate::error::{Error, Result};
use crate::process::{CommandRunner, SystemRunner};

use super::types::{ComponentMetadata, LIGHT_CORE_VERSION, ValidationError};
use crate::manifest::{Provides, parse_manifest_from_text};
use crate::registry::ComponentRegistry;

/// Собирает метаданные ВСЕХ установленных Light-компонентов в проекте
/// (published, path, git) через `cargo metadata`.
///
/// Вызываемый **без** `--no-deps` и **с** `--all-features`: при этом в
/// `packages` попадают не только root-пакет, но и транзитивные зависимости,
/// включая **опциональные** (активные в текущей feature-конфигурации). Именно
/// так становится видимым `light-fw-element-form` (`checkbox`/`radio`/
/// `select`/`option`), объявленный как `optional = true`: без
/// `--all-features` `cargo metadata` его пропускает, и `light dev`/`light
/// check` объявляли `<checkbox>` «не установлен», запуская ложный auto-install
/// (регрессия 0.20.2 / BUG-10).
///
/// Для каждого пакета, чей `Cargo.toml` (в `.cargo/registry/...` для
/// опубликованных крейтов это `Cargo.toml.orig`) содержит секцию
/// `[package.metadata.light]`, возвращает [`ComponentMetadata`] (имя, версия и
/// `provides` из манифеста). Пакеты без секции пропускаются; один и тот же
/// пакет может появиться несколько раз (workspace-мембры с одинаковыми
/// name+version), дубликаты удаляются по паре `(name, version)`.
///
/// Если `cargo metadata` завершился ошибкой (нет cargo в PATH, пустой stdout,
/// битый JSON, unpublished-пакет, проект без целей), функция **не**
/// возвращает ошибку: печатает предупреждение на stderr и возвращает
/// компонентную картину, синтезированную из манифеста проекта
/// ([`installed_components_from_manifest`]). Это делает `light check`
/// устойчивым: отчёт формируется по данным из bundled registry и сканера
/// шаблонов, а «Установлено» заполняется известными компонентами из
/// `[dependencies]`, даже когда `cargo` недоступен или не может разрешить
/// проект. Для интерактивного использования это приемлемо: пользователь
/// видит предупреждение и может повторить команду в рабочей среде.
pub fn load_installed(project_root: &Path) -> Result<Vec<ComponentMetadata>> {
    let result = (|| -> Result<Vec<ComponentMetadata>> {
        let runner = SystemRunner;
        let out = runner.run(
            "cargo",
            &[
                "metadata".into(),
                "--format-version".into(),
                "1".into(),
                "--all-features".into(),
            ],
            Some(project_root),
        )?;
        load_installed_from_json(&out.stdout)
    })();
    match result {
        Ok(v) => Ok(merge_installed(
            v,
            installed_components_from_manifest(project_root),
        )),
        Err(e) => {
            eprintln!("warning: cargo metadata failed: {e}");
            Ok(installed_components_from_manifest(project_root))
        }
    }
}

/// Разбирает вывод `cargo metadata` (JSON, format-version 1) и извлекает
/// метаданные компонентов. Вынесено отдельно от запуска процесса, чтобы логику
/// можно было проверить на фикстуре без реального `cargo`.
///
/// Разбирает JSON-ответ `cargo metadata --format-version 1` и извлекает
/// `[package.metadata.light]` из каждого пакета. Пакеты без метаданных
/// пропускаются (не ошибаются). Без `--no-deps` в `packages` попадают
/// транзитивные зависимости: один и тот же пакет может присутствовать несколько
/// раз (workspace-мембры / разные версии), поэтому дубликаты удаляются по паре
/// `(name, version)`. Если `manifest_path` недоступен на диске (крайне редкий
/// случай) — пакет пропускается, а не роняет весь парсинг. Публичный для
/// интеграционных тестов, которые не хотят запускать реальный `cargo metadata`.
pub fn load_installed_from_json(json: &str) -> Result<Vec<ComponentMetadata>> {
    use std::collections::BTreeSet;

    #[derive(serde::Deserialize)]
    struct Metadata {
        packages: Vec<Pkg>,
    }

    #[derive(serde::Deserialize)]
    struct Pkg {
        name: String,
        version: String,
        manifest_path: String,
    }

    let meta: Metadata = serde_json::from_str(json)?;
    let mut installed = Vec::new();
    let mut seen = BTreeSet::new();
    for pkg in meta.packages {
        // Дедупликация по (name, version): без `--no-deps` пакет может
        // встретиться повторно (workspace-мембры с одинаковыми координатами).
        if !seen.insert((pkg.name.clone(), pkg.version.clone())) {
            continue;
        }
        // Читаем манифест терпимо: если файла нет — пропускаем пакет, не
        // прерывая разбор остальных (в отличие от прежнего жёсткого `?`).
        let Ok(text) = std::fs::read_to_string(&pkg.manifest_path) else {
            continue;
        };
        let Ok(Some(manifest)) = parse_manifest_from_text(&text) else {
            continue;
        };
        installed.push(ComponentMetadata {
            crate_name: pkg.name,
            version: pkg.version,
            kind: Some(manifest_kind_str(manifest.kind)),
            core_version_req: Some(manifest.core.clone()),
            provides_elements: manifest.provides.elements,
            provides_attributes: manifest.provides.attributes,
            provides_directives: manifest.provides.directives,
            requires_components: manifest.requires.components,
        });
    }
    Ok(installed)
}

/// Разбирает манифест проекта и синтезирует метаданные установленных
/// Light-компонентов по встроенному реестру.
///
/// Фолбэк для [`load_installed`]: когда `cargo metadata` недоступен (нет
/// cargo в PATH, unpublished-пакет, проект без целей) или опциональная
/// зависимость не видна в его выводе, известность компонента определяется
/// по именам из `[dependencies]` манифеста: каждое имя, найденное во
/// встроенном реестре, превращается в [`ComponentMetadata`] с `provides` из
/// реестра. Версия берётся из требования в манифесте (если есть), иначе из
/// последней версии из реестра. Функция чистая: только чтение файлов, без
/// запуска процессов.
pub(crate) fn installed_components_from_manifest(project_root: &Path) -> Vec<ComponentMetadata> {
    use crate::manifest::{collect_dependency_details, read_cargo_toml};

    let Ok(text) = read_cargo_toml(&project_root.join("Cargo.toml")) else {
        return Vec::new();
    };
    let Ok(deps) = collect_dependency_details(&text, project_root) else {
        return Vec::new();
    };
    let registry = ComponentRegistry::builtin();
    deps.into_iter()
        .filter_map(|dep| {
            // Path/workspace dependency with [package.metadata.light]:
            // read its own Cargo.toml instead of the builtin registry.
            if let Some(path) = &dep.path {
                let cargo = path.join("Cargo.toml");
                if let Ok(text) = read_cargo_toml(&cargo)
                    && let Ok(Some(manifest)) = parse_manifest_from_text(&text)
                {
                    let version = dep
                        .version
                        .clone()
                        .or_else(|| manifest_version_from_text(&text))
                        .unwrap_or_else(|| manifest.core.clone());
                    return Some(ComponentMetadata {
                        crate_name: dep.name,
                        version,
                        kind: Some(manifest_kind_str(manifest.kind)),
                        core_version_req: Some(manifest.core.clone()),
                        provides_elements: manifest.provides.elements.clone(),
                        provides_attributes: manifest.provides.attributes.clone(),
                        provides_directives: manifest.provides.directives.clone(),
                        requires_components: manifest.requires.components.clone(),
                    });
                }
            }
            let info = registry.by_name(&dep.name)?;
            let version = match dep.version {
                Some(v) => v,
                None => info.latest_version.to_string(),
            };
            Some(ComponentMetadata {
                crate_name: dep.name,
                version,
                kind: Some(manifest_kind_str(info.kind)),
                core_version_req: Some(info.core_requirement.to_string()),
                provides_elements: info.provides.elements.clone(),
                provides_attributes: info.provides.attributes.clone(),
                provides_directives: info.provides.directives.clone(),
                requires_components: Vec::new(),
            })
        })
        .collect()
}

/// Объединяет результаты `cargo metadata` (с приоритетом) с синтезом из
/// манифеста. Компоненты из metadata выигрывают; синтез заполняет пробелы —
/// опциональные зависимости, которые `cargo metadata` не видит, и проект,
/// который он не может разрешить. Дубликаты по имени пакета убираются.
pub(crate) fn merge_installed(
    metadata: Vec<ComponentMetadata>,
    synthesized: Vec<ComponentMetadata>,
) -> Vec<ComponentMetadata> {
    let mut out = metadata;
    let mut known: BTreeSet<String> = out.iter().map(|m| m.crate_name.clone()).collect();
    for s in synthesized {
        if known.insert(s.crate_name.clone()) {
            out.push(s);
        }
    }
    out
}

/// Проверяет `core`-требование против текущей версии ядра.
///
/// Возвращает [`Some(ValidationError::IncompatibleCore)`], если requirement
/// не удовлетворяется текущей версией. Ошибка разбора semver трактуется как
/// несовместимость (требование невозможно проверить).
///
/// **Единое правило pre-release** (сходно с
/// `light-vdom::plugins::check_core_version`): pre-release и
/// build-метаданные версии *ядра* игнорируются при проверке —
/// `0.21.0-alpha.1` считается `0.21.0`. Это делает `^0.21` совместимым
/// с альфа-ядром. Требование применяется как есть (`semver::VersionReq`).
/// Известное ограничение: точное pre-release-требование
/// (`=0.21.0-alpha.1`) не матчит нормализованную текущую версию (`0.21.0`);
/// в манифестах компонентов используются caret-требования.
pub(crate) fn check_core(core_req: &str) -> Option<ValidationError> {
    use semver::{BuildMetadata, Prerelease, Version, VersionReq};

    let req: VersionReq = match VersionReq::parse(core_req) {
        Ok(r) => r,
        Err(_) => {
            return Some(ValidationError::IncompatibleCore {
                required: core_req.to_string(),
                current: LIGHT_CORE_VERSION.to_string(),
            });
        }
    };
    let current: Version = match Version::parse(LIGHT_CORE_VERSION) {
        Ok(v) => v,
        // Версию самого CLI разобрали мы сами — fallback к "0.0.0", чтобы
        // требование типа `>=0` прошло, а `^0.19` упало.
        Err(_) => return None,
    };
    // Единое правило: срезаем pre-release и build-метаданные у ТЕКУЩЕЙ
    // версии ядра перед матчем (не у требования). Это согласует CLI-валидацию
    // с light-vdom::plugins::check_core_version, который тоже срезает
    // pre/build у текущей версии (semver::VersionReq). Сообщение об ошибке
    // сохраняет оригинальный `current` (с -alpha.1) для диагностики.
    let mut effective = current.clone();
    effective.pre = Prerelease::EMPTY;
    effective.build = BuildMetadata::EMPTY;
    if !req.matches(&effective) {
        return Some(ValidationError::IncompatibleCore {
            required: core_req.to_string(),
            current: current.to_string(),
        });
    }
    None
}

/// Пусто ли `provides` (нет ни элементов, ни атрибутов, ни директив).
pub(crate) fn is_empty_provides(provides: &Provides) -> bool {
    provides.elements.is_empty() && provides.attributes.is_empty() && provides.directives.is_empty()
}

/// Строковое представление `kind` (та же штриховая нотация, что в TOML).
pub(crate) fn manifest_kind_str(kind: crate::manifest::ComponentKind) -> String {
    use crate::manifest::ComponentKind::*;
    let s = match kind {
        Element => "element",
        Behavior => "behavior",
        Widget => "widget",
        Integration => "integration",
        Subsystem => "subsystem",
        Dev => "dev",
    };
    s.to_string()
}

/// Достаёт `version` из секции `[package]` текста `Cargo.toml` (best-effort).
pub(crate) fn manifest_version_from_text(toml_text: &str) -> Option<String> {
    use std::str::FromStr;
    let manifest: toml_edit::DocumentMut = toml_edit::DocumentMut::from_str(toml_text).ok()?;
    let version = manifest.get("package")?.get("version")?;
    version.as_str().map(|v| v.trim_matches('"').to_string())
}

/// Извлекает содержимое первого `*/Cargo.toml` из архива `.crate` (tar.gz).
///
/// `.crate`-артефакт — это tar.gz с единственным верхним каталогом
/// `<name>-<version>/…`. Ищем первый путь, завершающийся `Cargo.toml`.
/// Возвращает текст `Cargo.toml`; если архив битый или файл не найден —
/// [`Error::Manifest`].
#[cfg(any(feature = "archive", test))]
pub fn extract_cargo_toml(crate_bytes: &[u8]) -> Result<String> {
    use flate2::read::GzDecoder;
    use tar::Archive;

    let gz = GzDecoder::new(crate_bytes);
    let mut archive = Archive::new(gz);
    for entry in archive
        .entries()
        .map_err(|e| Error::Manifest(format!("битый tar-архив: {e}")))?
    {
        let mut entry =
            entry.map_err(|e| Error::Manifest(format!("ошибка чтения tar-записи: {e}")))?;
        let path = entry
            .path()
            .map_err(|e| Error::Manifest(format!("некорректный путь в tar: {e}")))?
            .to_path_buf();
        // Первый *Cargo.toml на любом уровне.
        if path.file_name().and_then(|n| n.to_str()) == Some("Cargo.toml") {
            let mut buf = Vec::new();
            entry
                .read_to_end(&mut buf)
                .map_err(|e| Error::Manifest(format!("не удалось прочитать Cargo.toml: {e}")))?;
            let text = String::from_utf8(buf)
                .map_err(|e| Error::Manifest(format!("Cargo.toml не UTF-8: {e}")))?;
            return Ok(text);
        }
    }
    Err(Error::Manifest("в .crate не найден Cargo.toml".to_string()))
}

/// Stub without the `archive` feature: `.crate` extraction needs tar/flate2.
#[cfg(not(any(feature = "archive", test)))]
pub fn extract_cargo_toml(_crate_bytes: &[u8]) -> Result<String> {
    Err(Error::Manifest(
        "archive feature disabled: enable `archive` to extract .crate archives".to_owned(),
    ))
}
