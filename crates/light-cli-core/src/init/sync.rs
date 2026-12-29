use std::path::{Path, PathBuf};

use super::config::{AGENTS_CORE_MD, AGENTS_DEVTOOLS_MD, CLI_MD, QUICKSTART_MD};
use super::generate::{
    AGENTS_MD_SUBTITLE, AGENTS_MD_TITLE, HEADLESS_DEVTOOLS_NOTE, PROJECT_STRUCTURE_GUI,
    PROJECT_STRUCTURE_HEADLESS, render_agents_md,
};
use crate::error::{Error, Result};

/// Версия формата маркера `AGENTS.md`.
pub const AGENTS_FORMAT: u32 = 1;

/// FNV-1a 64 над встроенными шаблонами в фиксированном порядке, разделёнными
/// байтом `0x1f`. Не зависит от подстановок проекта (имя/версия/компоненты).
pub fn agents_template_hash() -> String {
    let constants: [&str; 9] = [
        AGENTS_CORE_MD,
        AGENTS_DEVTOOLS_MD,
        QUICKSTART_MD,
        CLI_MD,
        PROJECT_STRUCTURE_GUI,
        PROJECT_STRUCTURE_HEADLESS,
        HEADLESS_DEVTOOLS_NOTE,
        AGENTS_MD_TITLE,
        AGENTS_MD_SUBTITLE,
    ];
    let mut hash: u64 = 0xcbf29ce484222325;
    for (index, constant) in constants.iter().enumerate() {
        for byte in constant.as_bytes() {
            hash ^= *byte as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
        if index + 1 < constants.len() {
            hash ^= 0x1f;
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    format!("{hash:016x}")
}

/// Первая строка генерируемого `AGENTS.md`.
pub fn agents_marker(headless: bool) -> String {
    let mode = if headless { "headless" } else { "gui" };
    format!(
        "<!-- light:agents format={AGENTS_FORMAT} mode={mode} template={} -->",
        agents_template_hash()
    )
}

/// Состояние `AGENTS.md` проекта относительно текущих встроенных шаблонов.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentsMdStatus {
    /// Маркер валиден, формат и хэш совпадают с текущими шаблонами.
    UpToDate,
    /// Валидный маркер, но другой формат или хэш (шаблоны изменились).
    OutdatedTemplate,
    /// Файл существует, но маркера нет (старый сгенерированный файл).
    MissingMarker,
    /// Первая строка похожа на маркер, но не разбирается.
    InvalidMarker,
    /// Файла `AGENTS.md` нет.
    MissingFile,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Marker {
    format: u32,
    headless: bool,
    template: String,
}

/// Разбирает первую строку как маркер: `Ok(None)` — маркера нет,
/// `Err(())` — маркер повреждён.
fn parse_marker(first_line: &str) -> std::result::Result<Option<Marker>, ()> {
    let trimmed = first_line.trim();
    if !trimmed.starts_with("<!-- light:agents") {
        return Ok(None);
    }
    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    if parts.len() != 6 || parts[0] != "<!--" || parts[1] != "light:agents" || parts[5] != "-->" {
        return Err(());
    }
    let format = parts[2]
        .strip_prefix("format=")
        .and_then(|v| v.parse::<u32>().ok())
        .ok_or(())?;
    let headless = match parts[3].strip_prefix("mode=") {
        Some("gui") => false,
        Some("headless") => true,
        _ => return Err(()),
    };
    let template = parts[4]
        .strip_prefix("template=")
        .filter(|t| {
            t.len() == 16
                && t.chars()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        })
        .ok_or(())?;
    Ok(Some(Marker {
        format,
        headless,
        template: template.to_string(),
    }))
}

/// Статус `AGENTS.md` в `project_root`.
pub fn agents_md_status(project_root: &Path) -> Result<AgentsMdStatus> {
    let path = project_root.join("AGENTS.md");
    let content = match std::fs::read_to_string(&path) {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(AgentsMdStatus::MissingFile);
        }
        Err(e) => return Err(Error::Io(e)),
    };
    let first = content.lines().next().unwrap_or("");
    match parse_marker(first) {
        Ok(None) => Ok(AgentsMdStatus::MissingMarker),
        Err(()) => Ok(AgentsMdStatus::InvalidMarker),
        Ok(Some(marker)) => {
            if marker.format != AGENTS_FORMAT || marker.template != agents_template_hash() {
                Ok(AgentsMdStatus::OutdatedTemplate)
            } else {
                Ok(AgentsMdStatus::UpToDate)
            }
        }
    }
}

/// Идентичность проекта из заголовка существующего `AGENTS.md`.
struct Header {
    name: String,
    version: String,
    components: Vec<String>,
}

fn parse_header(content: &str) -> Result<Header> {
    for line in content.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("Проект: **") {
            let Some((name, after_name)) = rest.split_once("** · Light Framework **") else {
                continue;
            };
            let Some((version, after_version)) = after_name.split_once("** · Компоненты: ")
            else {
                continue;
            };
            let components_str = after_version.trim();
            if name.is_empty() || version.is_empty() || components_str.is_empty() {
                return Err(Error::Init(
                    "заголовок AGENTS.md повреждён: пустое имя, версия или компоненты".to_string(),
                ));
            }
            let components = if components_str == "по умолчанию" {
                Vec::new()
            } else {
                components_str
                    .split(", ")
                    .map(|s| s.trim().to_string())
                    .collect()
            };
            return Ok(Header {
                name: name.trim().to_string(),
                version: version.trim().to_string(),
                components,
            });
        }
    }
    Err(Error::Init(
        "AGENTS.md не содержит заголовок «Проект: **<name>** · Light Framework **<version>** · Компоненты: …» — невозможно сохранить идентичность проекта; пересоздайте проект через `light init`"
            .to_string(),
    ))
}

fn detect_headless(content: &str) -> bool {
    if content.contains("это **headless**-проект") || content.contains(HEADLESS_DEVTOOLS_NOTE)
    {
        return true;
    }
    let tail = content.rsplit("## Структура проекта").next().unwrap_or("");
    tail.contains("light-fw-core") && !tail.contains("templates/*.html")
}

/// Результат [`update_agents`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentsUpdateReport {
    /// Путь к `AGENTS.md`.
    pub path: PathBuf,
    /// Статус до обновления.
    pub status_before: AgentsMdStatus,
    /// Перезаписан ли файл.
    pub updated: bool,
}

/// Перегенерирует `AGENTS.md` из текущих шаблонов, сохраняя идентичность
/// проекта из существующего файла. Идемпотентно: при `UpToDate` не пишет.
pub fn update_agents(project_root: &Path) -> Result<AgentsUpdateReport> {
    let path = project_root.join("AGENTS.md");
    let content = match std::fs::read_to_string(&path) {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(Error::Init(format!(
                "AGENTS.md не найден в {}: обновлять нечего; создайте проект через `light init`",
                project_root.display()
            )));
        }
        Err(e) => return Err(Error::Io(e)),
    };
    let status_before = agents_md_status(project_root)?;
    if status_before == AgentsMdStatus::UpToDate {
        return Ok(AgentsUpdateReport {
            path,
            status_before,
            updated: false,
        });
    }
    let header = parse_header(&content)?;
    let first = content.lines().next().unwrap_or("");
    let headless = match parse_marker(first) {
        Ok(Some(marker)) => marker.headless,
        Ok(None) => detect_headless(&content),
        Err(()) => {
            return Err(Error::Init(
                "маркер AGENTS.md повреждён (первая строка не разбирается): обновить режим невозможно; восстановите файл через `light init`".to_string(),
            ));
        }
    };
    let rendered = render_agents_md(&header.name, &header.version, &header.components, headless);
    let tmp = project_root.join(".AGENTS.md.tmp");
    std::fs::write(&tmp, &rendered)?;
    std::fs::rename(&tmp, &path)?;
    Ok(AgentsUpdateReport {
        path,
        status_before,
        updated: true,
    })
}
