//! ТЗ 0.16.0: Session Recorder — журнал действий агента.
//!
//! Когда активна сессия, любая команда `light devtools <cmd>` (кроме
//! `session start`/`stop`) записывается в
//! `.light/agent-sessions/<session-id>/actions.jsonl`. Каждая запись —
//! одна строка JSON:
//!
//! ```json
//! {"ts":"...Z","cmd":"find","args":{...},"result":{...},"screenshot":"screenshots/001.png"}
//! ```
//!
//! Команда `shot` в активной сессии сохраняет PNG в `screenshots/<n>_<cmd>.png`
//! и автоматически дописывает ссылку на него в actions.jsonl.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

/// Имя маркера активной сессии.
const CURRENT_MARKER: &str = "current";
/// Подкаталоги внутри каждой сессии.
const SCREENSHOTS_DIR: &str = "screenshots";
const STATE_DIR: &str = "state";
/// Имя журнала действий.
const ACTIONS_FILE: &str = "actions.jsonl";
/// Имя итогового отчёта.
const SUMMARY_FILE: &str = "summary.md";

/// Ошибка работы с session recorder.
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    /// Файловая операция не удалась.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    /// Нет активной сессии.
    #[error("no active session")]
    NoActiveSession,
    /// JSON-ошибка (например, при записи строки).
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    /// Ошибка декодирования base64 (скриншот).
    #[error("base64: {0}")]
    Decode(String),
}

/// Результат операций session recorder.
pub type Result<T> = std::result::Result<T, SessionError>;

fn sessions_dir(cwd: &Path) -> PathBuf {
    cwd.join(".light").join("agent-sessions")
}

fn current_marker_path(cwd: &Path) -> PathBuf {
    sessions_dir(cwd).join(CURRENT_MARKER)
}

/// Метаданные сессии (`state/session.json`): время начала/окончания.
///
/// ТЗ 0.16.1, задача 3: `started_at` фиксируется при `Session::start`,
/// `ended_at` — при `stop()`. Это позволяет `summary.md` показывать даты даже
/// для пустых/аварийно завершённых сессий (раньше обе строки были `?`).
pub fn read_session_meta(cwd: &Path, id: &str) -> Option<Value> {
    let p = sessions_dir(cwd)
        .join(id)
        .join(STATE_DIR)
        .join("session.json");
    let s = fs::read_to_string(&p).ok()?;
    serde_json::from_str(&s).ok()
}

fn write_session_meta(cwd: &Path, id: &str, meta: &Value) {
    let dir = sessions_dir(cwd).join(id).join(STATE_DIR);
    let _ = fs::create_dir_all(&dir);
    let _ = fs::write(
        dir.join("session.json"),
        serde_json::to_string(meta).unwrap_or_default(),
    );
}

/// ID активной сессии (содержимое файла `current`), если сессия запущена.
pub fn active_session_id(cwd: &Path) -> Option<String> {
    fs::read_to_string(current_marker_path(cwd))
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn rand_suffix() -> String {
    // Достаём энтропию из времени + PID; для имени каталога более чем
    // достаточно. Формат: 6 hex-символов.
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let pid = std::process::id() as u64;
    let x = (now ^ pid.wrapping_mul(0x9E37_79B9_7F4A_7C15)) & 0xFFFFF;
    format!("{x:05x}")
}

/// Создаёт новую сессию, возвращает её id (имя каталога).
///
/// Структура: `<id>/actions.jsonl`, `<id>/screenshots/`, `<id>/state/`, а id
/// записывается в `.light/agent-sessions/current`.
pub fn start_session(cwd: &Path) -> Result<String> {
    let root = sessions_dir(cwd);
    fs::create_dir_all(&root)?;
    // id: `<timestamp>_<rand>`.
    let now = SystemTime::now();
    let secs = now
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // Локальное время в формате YYYY-MM-DDTHH-MM-SS (достаточно для имени).
    let ts = format_unix(secs);
    let id = format!("{ts}_{}", rand_suffix());
    let session_dir = root.join(&id);
    fs::create_dir_all(&session_dir)?;
    fs::create_dir_all(session_dir.join(SCREENSHOTS_DIR))?;
    fs::create_dir_all(session_dir.join(STATE_DIR))?;
    let mut actions = File::create(session_dir.join(ACTIONS_FILE))?;
    actions.flush()?;
    fs::write(current_marker_path(cwd), &id)?;
    // ТЗ 0.16.1, задача 3: сохраняем точное время начала сессии в
    // `state/session.json`, чтобы `summary.md` имел `Started:` даже при
    // пустых/аварийных сессиях (раньше писалось `?`).
    let started_at = now_rfc3339();
    let meta = serde_json::json!({ "started_at": started_at, "ended_at": Value::Null });
    fs::write(
        session_dir.join("state").join("session.json"),
        serde_json::to_string(&meta)?,
    )?;
    Ok(id)
}

/// Глубоко-существующий путь к файлу действий текущей сессии.
fn actions_path(cwd: &Path, id: &str) -> PathBuf {
    sessions_dir(cwd).join(id).join(ACTIONS_FILE)
}

/// Финализирует сессию `id` идемпотентно:
/// * каталога сессии нет → `Ok(None)`;
/// * `summary.md` уже есть → вернуть существующий путь без перезаписи (маркер
///   `current` снимается, если он указывает на `id`);
/// * иначе снять `current` (если совпадает), обновить `state/session.json`
///   (`ended_at`), записать `summary.md`, вернуть путь.
///
/// ТЗ 0.25.0 S1.5 (BUG-11): используется во всех точках остановки — `Drop`
/// [`SessionGuard`], `light dev --stop`, eviction в `DevInstance::acquire`,
/// повторный вызов не падает и не портит `summary.md`.
pub fn finalize_session(cwd: &Path, id: &str) -> Result<Option<PathBuf>> {
    let session_dir = sessions_dir(cwd).join(id);
    if !session_dir.is_dir() {
        return Ok(None);
    }
    // Снимаем маркер `current`, если он указывает на эту сессию.
    if let Ok(cur) = fs::read_to_string(current_marker_path(cwd))
        && cur.trim() == id
    {
        let _ = fs::remove_file(current_marker_path(cwd));
    }
    let summary_path = session_dir.join(SUMMARY_FILE);
    // Уже финализирована — не перезаписываем summary.
    if summary_path.is_file() {
        return Ok(Some(summary_path));
    }
    // ТЗ 0.16.1, задача 3: `Started:`/`Ended:` — из метаданных сессии
    // (`state/session.json`), а не из первого/последнего действия. Так даты
    // есть и у пустых сессий. `Started:` берётся из `started_at`; `Ended:` —
    // текущее время. Если метаданные отсутствуют (например, сессия создана
    // старой версией) — `?`.
    let now = now_rfc3339();
    let meta = read_session_meta(cwd, id).unwrap_or(Value::Null);
    let started = meta
        .get("started_at")
        .and_then(|t| t.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("?")
        .to_owned();
    // Фиксируем `ended_at` в метаданных на случай повторного чтения.
    let mut new_meta = meta.clone();
    if let Value::Object(m) = &mut new_meta {
        m.insert("ended_at".into(), Value::String(now.clone()));
    } else {
        new_meta = serde_json::json!({ "started_at": started.clone(), "ended_at": now.clone() });
    }
    write_session_meta(cwd, id, &new_meta);
    let lines = fs::read_to_string(actions_path(cwd, id)).unwrap_or_default();
    let mut entries: Vec<serde_json::Value> = Vec::new();
    for line in lines.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(line) {
            entries.push(v);
        }
    }
    let screenshots = entries
        .iter()
        .filter_map(|e| e.get("screenshot").and_then(|s| s.as_str()))
        .count();
    let mut md = String::new();
    md.push_str("# Agent Session Summary\n\n");
    md.push_str(&format!("- **Started:** {started}\n"));
    md.push_str(&format!("- **Ended:** {now}\n"));
    md.push_str(&format!("- **Actions:** {}\n", entries.len()));
    md.push_str(&format!("- **Screenshots:** {screenshots}\n\n"));
    md.push_str("## Sequence\n\n");
    for (i, e) in entries.iter().enumerate() {
        let ts = e.get("ts").and_then(|t| t.as_str()).unwrap_or("?");
        let cmd = e.get("cmd").and_then(|c| c.as_str()).unwrap_or("?");
        let shot = e
            .get("screenshot")
            .and_then(|s| s.as_str())
            .map(|s| format!(" (screenshot: `{s}`)").to_owned())
            .unwrap_or_default();
        md.push_str(&format!("{}) `{ts}` — **{cmd}**{shot}\n", i + 1));
    }
    fs::write(&summary_path, md)?;
    Ok(Some(summary_path))
}

/// Закрывает активную сессию: снимает маркер `current`, генерирует
/// `summary.md` (хронологию) и возвращает путь к нему.
///
/// Отсутствующий каталог сессии — ошибка `NoActiveSession` (контракт, на
/// который опираются тесты `crates/light-cli-core/tests/session.rs`).
pub fn stop_session(cwd: &Path, id: &str) -> Result<PathBuf> {
    if !sessions_dir(cwd).join(id).is_dir() {
        return Err(SessionError::NoActiveSession);
    }
    match finalize_session(cwd, id)? {
        Some(path) => Ok(path),
        None => Err(SessionError::NoActiveSession),
    }
}

/// RAII-guard agent-сессии: при выходе из области (любой путь — успешный,
/// ошибка, kill-сигнал в другом процессе) сессия финализируется
/// [`finalize_session`] (`summary.md` + снятие маркера `current`).
#[derive(Debug)]
pub struct SessionGuard {
    cwd: PathBuf,
    id: String,
    /// Завершена ли сессия явным [`SessionGuard::finish`]; [`Drop`] не
    /// дублирует финализацию.
    finished: bool,
}

impl SessionGuard {
    /// Создаёт новую сессию; если была активная `current` — сначала
    /// best-effort финализирует её ([`start_session_replacing_active`]), чтобы
    /// не оставлять сироту без `summary.md`.
    pub fn start_agent_session(cwd: &Path) -> Result<SessionGuard> {
        let id = start_session_replacing_active(cwd)?;
        Ok(Self {
            cwd: cwd.to_path_buf(),
            id,
            finished: false,
        })
    }

    /// Привязывает уже созданную сессию (например, родителем при
    /// `--detach --agent`): вторая сессия не создаётся, чужие не финализируются.
    ///
    /// `id` валидируется как простое имя каталога ([`is_valid_session_id`]):
    /// пустой, `.`/`..`, id с разделителями пути (`/`, `\`) →
    /// [`SessionError::NoActiveSession`] (не выход за `.light/agent-sessions`).
    /// Отсутствующий каталог — [`SessionError::NoActiveSession`].
    pub fn attach_agent_session(cwd: &Path, id: &str) -> Result<SessionGuard> {
        if !is_valid_session_id(id) || !sessions_dir(cwd).join(id).is_dir() {
            return Err(SessionError::NoActiveSession);
        }
        Ok(Self {
            cwd: cwd.to_path_buf(),
            id: id.to_owned(),
            finished: false,
        })
    }

    /// Финализирует сессию и возвращает путь к `summary.md` (или `None`, если
    /// каталога сессии нет). Повторный/последующий [`Drop`] не перезаписывает
    /// `summary.md` (флаг `finished` + идемпотентность [`finalize_session`]),
    /// без ошибок и паник.
    pub fn finish(mut self) -> Result<Option<PathBuf>> {
        let result = finalize_session(&self.cwd, &self.id);
        self.finished = true;
        result
    }

    /// ID сессии (имя каталога).
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Путь к каталогу сессии.
    pub fn dir(&self) -> PathBuf {
        sessions_dir(&self.cwd).join(&self.id)
    }
}

/// Идентификатор сессии — простое имя каталога: не пустой, не `.`/`..`, без
/// разделителей пути (`/`, `\`). См. FIX-TZ §1.2: защищает
/// [`SessionGuard::attach_agent_session`] от выхода за `.light/agent-sessions`
/// и парсинга относительных путей.
fn is_valid_session_id(id: &str) -> bool {
    !id.is_empty() && id != "." && id != ".." && !id.contains('/') && !id.contains('\\')
}

/// ТЗ 0.25.0 S1.5 (FIX-TZ §1.2): резолвит agent-сессию для `light dev`.
///
/// Непустой `env_id` — привязываемся к существующей сессии
/// ([`SessionGuard::attach_agent_session`]); пустой/отсутствующий/невалидный id
/// или несуществующий каталог — создаём новую (`start_agent_session`), чтобы
/// `--agent` всегда запускал приложение, а не упал на `Ok(1)`.
pub fn resolve_agent_session(cwd: &Path, env_id: Option<&str>) -> Result<SessionGuard> {
    match env_id {
        None | Some("") => SessionGuard::start_agent_session(cwd),
        Some(id) => SessionGuard::attach_agent_session(cwd, id)
            .or_else(|_| SessionGuard::start_agent_session(cwd)),
    }
}

/// ТЗ 0.25.0 S1.5 (FIX-TZ §1.1.5): создаёт новую сессию, прежде чем
/// best-effort финализирует предыдущую активную (`current`), чтобы не
/// оставлять сироту без `summary.md`. Возвращает id новой сессии.
///
/// Используется в [`SessionGuard::start_agent_session`] и в `run_detached`
/// перед созданием сессии при `--detach --agent`.
pub fn start_session_replacing_active(cwd: &Path) -> Result<String> {
    if let Some(id) = active_session_id(cwd) {
        let _ = finalize_session(cwd, &id);
    }
    start_session(cwd)
}

impl Drop for SessionGuard {
    fn drop(&mut self) {
        // Ошибки в Drop не паникуют. Если finish() уже финализировал — не
        // дублируем (идемпотентно, но избегаем лишней записи).
        if self.finished {
            return;
        }
        let _ = finalize_session(&self.cwd, &self.id);
    }
}

/// Записывает одно действие в actions.jsonl активной сессии (если она есть).
///
/// `cmd` — имя команды; `args` — аргументы (JSON-объект или null); `result`
/// — результат (JSON-объект или null, либо `true`/строка). Возвращает относительный
/// путь к скриншоту (если был сохранён), иначе `None`.
pub fn record_action(
    cwd: &Path,
    cmd: &str,
    args: &serde_json::Value,
    result: &serde_json::Value,
    screenshot_rel: Option<&str>,
) -> Result<Option<String>> {
    let Some(id) = active_session_id(cwd) else {
        return Ok(None);
    };
    let path = actions_path(cwd, &id);
    let ts = now_rfc3339();
    let mut obj = serde_json::Map::new();
    obj.insert("ts".into(), serde_json::Value::String(ts));
    obj.insert("cmd".into(), serde_json::Value::String(cmd.to_owned()));
    obj.insert("args".into(), args.clone());
    obj.insert("result".into(), result.clone());
    if let Some(s) = screenshot_rel {
        obj.insert("screenshot".into(), serde_json::Value::String(s.to_owned()));
    }
    append_line(&path, &serde_json::to_string(&obj)?)?;
    Ok(screenshot_rel.map(String::from))
}

/// Сохраняет base64-PNG (`"base64:<data>"`) в `screenshots/<counter>_<cmd>.png`
/// активной сессии и возвращает относительный путь (для записи в actions.jsonl).
///
/// Если активной сессии нет — `Ok(None)` (скриншот не сохраняется).
pub fn save_screenshot(cwd: &Path, base64_payload: &str, cmd: &str) -> Result<Option<String>> {
    use base64::Engine;
    let Some(id) = active_session_id(cwd) else {
        return Ok(None);
    };
    let dir = sessions_dir(cwd).join(&id).join(SCREENSHOTS_DIR);
    fs::create_dir_all(&dir)?;
    // Номер счётчика = количество файлов png в каталоге (просто и устойчиво).
    let counter = fs::read_dir(&dir).map(|rd| rd.count()).unwrap_or(0) + 1;
    let fname = format!("{counter:03}_{cmd}.png");
    let target = dir.join(&fname);
    let b64 = base64_payload
        .strip_prefix("base64:")
        .unwrap_or(base64_payload);
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .map_err(|e| SessionError::Decode(e.to_string()))?;
    fs::write(&target, &bytes)?;
    Ok(Some(format!("{SCREENSHOTS_DIR}/{fname}")))
}

/// Читает actions.jsonl активной сессии в вектор объектов (для тестов/отчётов).
pub fn read_actions(cwd: &Path, id: &str) -> Result<Vec<serde_json::Value>> {
    let path = actions_path(cwd, id);
    let text = fs::read_to_string(&path).unwrap_or_default();
    Ok(text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .collect())
}

fn append_line(path: &Path, line: &str) -> std::io::Result<()> {
    // Обеспечиваем наличие родительских каталогов: на macOS arm64 путь
    // temp_dir() может содержать симлинки, и промежуточные каталоги
    // могут быть удалены между start_session и record_action.
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut f = OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(f, "{line}")?;
    Ok(())
}

/// Текущее время в RFC3339 (UTC), например `2026-12-25T05:24:57Z`.
fn now_rfc3339() -> String {
    let d = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    format_rfc3339(d.as_secs())
}

/// Форматирует unix-секунды как валидный RFC3339 (UTC): `YYYY-MM-DDTHH:MM:SSZ`.
///
/// Используется для `started_at`/`ended_at` в `state/session.json` и `summary.md`
/// (docs обещает RFC3339). Для имён каталогов сессий используйте
/// [`format_unix`] (с разделителем `_`).
fn format_rfc3339(secs: u64) -> String {
    // Гражданская дата из unix-секунд (просто, без зависимостей).
    let days = (secs / 86400) as i64;
    let sod = (secs % 86400) as u32;
    let h = sod / 3600;
    let m = (sod % 3600) / 60;
    let s = sod % 60;
    let (y, mo, day) = civil_from_days(days);
    format!("{y:04}-{mo:02}-{day:02}T{h:02}:{m:02}:{s:02}Z")
}

fn format_unix(secs: u64) -> String {
    // Гражданская дата из unix-секунд (просто, без зависимостей).
    let days = (secs / 86400) as i64;
    let sod = (secs % 86400) as u32;
    let h = sod / 3600;
    let m = (sod % 3600) / 60;
    let s = sod % 60;
    let (y, mo, day) = civil_from_days(days);
    format!("{y:04}-{mo:02}-{day:02}_{h:02}-{m:02}-{s:02}")
}

// Алгоритм «civil from days» (Howard Hinnant), без зависимостей.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = if mo <= 2 { y + 1 } else { y };
    (y, mo, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Каталог под сессию рядом с исполняемым файлом (обходим `C:\Temp`, на
    /// который в этой среде нет прав записи — os error 5).
    fn scratch_dir() -> PathBuf {
        let base = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        base.join(format!("_session_test_{}", std::process::id()))
    }

    /// ТЗ 0.16.1, задача 3: у пустой сессии `Started:`/`Ended:` имеют даты
    /// (из метаданных), а не `?`; после `stop()` `ended_at` фиксируется.
    #[test]
    fn empty_session_has_timestamps_in_summary() {
        let dir = scratch_dir();
        let _ = std::fs::remove_dir_all(&dir);
        let id = start_session(&dir).expect("start");
        // До stop(): в метаданных `started_at`, `ended_at: null`.
        let meta_before = read_session_meta(&dir, &id).expect("meta");
        assert!(
            meta_before
                .get("started_at")
                .and_then(|v| v.as_str())
                .is_some(),
            "started_at задан"
        );
        assert!(meta_before.get("ended_at").is_none() || meta_before["ended_at"].is_null());
        let _summary = stop_session(&dir, &id).expect("stop");
        let summary = std::fs::read_to_string(sessions_dir(&dir).join(&id).join(SUMMARY_FILE))
            .expect("summary");
        // Обе строки содержат дату (RFC3339), а не "?".
        assert!(!summary.contains("Started:** ?"), "Started: {summary}");
        assert!(!summary.contains("Ended:** ?"), "Ended: {summary}");
        // После stop(): `ended_at` — строка с датой.
        let meta_after = read_session_meta(&dir, &id).expect("meta after");
        assert!(
            meta_after
                .get("ended_at")
                .and_then(|v| v.as_str())
                .is_some(),
            "ended_at задан после stop"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// FIX-TZ §1.5.3: `now_rfc3339` — валидный RFC3339 (`YYYY-MM-DDTHH:MM:SSZ`),
    /// а не `YYYY-MM-DDTHH-MM-SS:00Z` (до фикса тайм-часть была через `-`).
    #[test]
    fn now_rfc3339_is_valid_rfc3339() {
        let ts = now_rfc3339();
        // Паттерн: 4-2-2 цифры + T + 2-2-2 цифры + Z, ровно 20 символов.
        assert_eq!(ts.len(), 20, "длина RFC3339 без микросекунд: {ts:?}");
        assert!(
            ts.as_bytes()[4] == b'-' && ts.as_bytes()[7] == b'-',
            "даты в {ts:?}"
        );
        assert!(ts.as_bytes()[10] == b'T', "T в {ts:?}");
        assert!(
            ts.as_bytes()[13] == b':' && ts.as_bytes()[16] == b':',
            "':' в {ts:?}"
        );
        assert!(ts.as_bytes()[19] == b'Z', "Z в {ts:?}");
        assert!(
            ts.chars().enumerate().all(|(i, c)| match i {
                4 | 7 | 10 | 13 | 16 | 19 => c == '-' || c == 'T' || c == ':' || c == 'Z',
                _ => c.is_ascii_digit(),
            }),
            "цифры и сепараторы в правильных местах: {ts:?}"
        );
    }

    /// FIX-TZ §1.5.3: чистая функция `format_rfc3339` — epoch 0 →
    /// `1970-01-01T00:00:00Z`.
    #[test]
    fn format_rfc3339_epoch_zero() {
        assert_eq!(format_rfc3339(0), "1970-01-01T00:00:00Z");
    }

    /// FIX-TZ §1.5.3: чистая функция `format_rfc3339` — известная точка.
    #[test]
    fn format_rfc3339_known_point() {
        // 2026-12-25T05:24:57Z = 1798176297 с от epoch (проверка алгоритма).
        assert_eq!(format_rfc3339(1_798_176_297), "2026-12-25T05:24:57Z");
    }

    /// `finalize_session`: каталога сессии нет → `Ok(None)` (без ошибки).
    #[test]
    fn finalize_session_missing_dir_returns_none() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(
            matches!(finalize_session(dir.path(), "no-such-session"), Ok(None)),
            "expected Ok(None)"
        );
    }

    /// `finalize_session`: финализация → `summary.md`, `current` снят,
    /// `ended_at` зафиксирован; второй вызов — идемпотентен (тот же путь,
    /// summary не перезаписан).
    #[test]
    fn finalize_session_idempotent() {
        let dir = tempfile::tempdir().expect("tempdir");
        let id = start_session(dir.path()).expect("start");
        record_action(dir.path(), "find", &Value::Null, &Value::Null, None).expect("record");
        let summary = finalize_session(dir.path(), &id).expect("finalize");
        let summary = summary.expect("путь к summary");
        assert!(summary.is_file(), "summary.md существует");
        assert!(!current_marker_path(dir.path()).exists(), "current снят");
        let text = std::fs::read_to_string(&summary).expect("read summary");
        assert!(text.contains("**Actions:** 1"), "счётчик действий: {text}");
        // Вторая финализация — идемпотентна: тот же путь, без перезаписи.
        let before = std::fs::metadata(&summary).expect("metadata before");
        let again = finalize_session(dir.path(), &id).expect("finalize again");
        assert_eq!(
            again,
            Some(summary.clone()),
            "второй финализар возвращает тот же путь"
        );
        assert_eq!(
            std::fs::metadata(&summary).expect("metadata after").len(),
            before.len(),
            "summary не перезаписан"
        );
    }

    /// `finalize_session`: summary уже есть, `current` указывает на другую
    /// сессию — summary не трогаем, чужой маркер не снимаем.
    #[test]
    fn finalize_session_existing_summary_keeps_other_current() {
        let dir = tempfile::tempdir().expect("tempdir");
        let id_a = start_session(dir.path()).expect("start A");
        let id_b = start_session(dir.path()).expect("start B"); // current → B
        let summary_a = finalize_session(dir.path(), &id_a).expect("finalize A");
        assert!(summary_a.expect("path A").is_file(), "summary A существует");
        assert_eq!(
            active_session_id(dir.path()),
            Some(id_b.clone()),
            "current всё ещё на B"
        );
    }

    /// `SessionGuard`: `start_agent_session` создаёт сессию, `Drop` её
    /// финализирует; `attach_agent_session` привязывает существующую и
    /// отдаёт `NoActiveSession` для несуществующего id.
    #[test]
    fn session_guard_start_attach_and_drop() {
        let dir = tempfile::tempdir().expect("tempdir");
        let id = start_session(dir.path()).expect("start");
        // Attach на существующую сессию.
        let guard = SessionGuard::attach_agent_session(dir.path(), &id).expect("attach");
        assert_eq!(guard.id(), id);
        assert_eq!(guard.dir(), sessions_dir(dir.path()).join(&id));
        drop(guard);
        assert!(
            sessions_dir(dir.path())
                .join(&id)
                .join(SUMMARY_FILE)
                .is_file(),
            "Drop финализирует сессию"
        );
        // Attach на несуществующую сессию — NoActiveSession.
        let err = SessionGuard::attach_agent_session(dir.path(), "no-such")
            .expect_err("no active session");
        assert!(matches!(err, SessionError::NoActiveSession));
        // start_agent_session: новая сессия, active-маркер обновлён.
        let guard = SessionGuard::start_agent_session(dir.path()).expect("start_agent");
        let new_id = guard.id().to_owned();
        assert_ne!(new_id, id, "создан новый id");
        assert_eq!(active_session_id(dir.path()), Some(new_id.clone()));
        drop(guard);
        assert!(
            sessions_dir(dir.path())
                .join(&new_id)
                .join(SUMMARY_FILE)
                .is_file(),
            "Drop финализирует (start)"
        );
        // start_agent_session финализирует предыдущую активную сессию.
        let id_prev = start_session(dir.path()).expect("start prev");
        let guard = SessionGuard::start_agent_session(dir.path()).expect("start_agent prev");
        assert!(
            sessions_dir(dir.path())
                .join(&id_prev)
                .join(SUMMARY_FILE)
                .is_file(),
            "предыдущая сессия финализирована"
        );
        drop(guard);
    }

    /// FIX-TZ §1.2: `resolve_agent_session` — пустой/отсутствующий/невалидный/
    /// несуществующий id создаёт новую сессию (fallback), а валидный id
    /// привязывает существующую (не создаёт вторую).
    #[test]
    fn resolve_agent_session_fallback_and_attach() {
        let dir = tempfile::tempdir().expect("tempdir");

        // None → новая сессия.
        let guard = resolve_agent_session(dir.path(), None).expect("none");
        assert_eq!(active_session_id(dir.path()), Some(guard.id().to_owned()));
        drop(guard);

        // Some("") → новая сессия.
        let guard = resolve_agent_session(dir.path(), Some("")).expect("empty");
        assert_eq!(active_session_id(dir.path()), Some(guard.id().to_owned()));
        drop(guard);

        // Some("missing") → fallback: каталога нет, создаём новый id; «missing»
        // не создаётся.
        let guard = resolve_agent_session(dir.path(), Some("missing")).expect("missing");
        assert_ne!(guard.id(), "missing", "fallback создаёт новый id");
        assert!(
            !sessions_dir(dir.path()).join("missing").is_dir(),
            "missing не создаётся"
        );
        let id = guard.id().to_owned();
        drop(guard);
        assert!(
            sessions_dir(dir.path())
                .join(&id)
                .join(SUMMARY_FILE)
                .is_file(),
            "fallback-сессия финализирована"
        );

        // Some("../x") → fallback: невалидный id (не выход за agent-sessions).
        let guard = resolve_agent_session(dir.path(), Some("../x")).expect("../x");
        assert_ne!(guard.id(), "../x", "fallback создаёт новый id");
        let id = guard.id().to_owned();
        drop(guard);
        assert!(
            sessions_dir(dir.path())
                .join(&id)
                .join(SUMMARY_FILE)
                .is_file(),
            "fallback-сессия финализирована"
        );

        // Валидный созданный id → attach: второй каталог не создаётся.
        let id = start_session(dir.path()).expect("start");
        let before = fs::read_dir(sessions_dir(dir.path()))
            .expect("read dir")
            .count();
        let guard = resolve_agent_session(dir.path(), Some(&id)).expect("valid");
        assert_eq!(guard.id(), id);
        let after = fs::read_dir(sessions_dir(dir.path()))
            .expect("read dir")
            .count();
        assert_eq!(before, after, "attach не создаёт вторую сессию");
        drop(guard);
    }

    /// FIX-TZ §1.2/§1.5.2: `attach_agent_session` валидирует id как простое
    /// имя каталога — пустой, `.`, `..`, id с `/` или `\` → `NoActiveSession`
    /// (не выход за `.light/agent-sessions`).
    #[test]
    fn attach_agent_session_rejects_invalid_ids() {
        let dir = tempfile::tempdir().expect("tempdir");
        for bad in ["", ".", "..", "../x", "a/b", "a\\b", "../a/b"] {
            let err = SessionGuard::attach_agent_session(dir.path(), bad)
                .expect_err(&format!("{bad:?} должен быть отклонён"));
            assert!(
                matches!(err, SessionError::NoActiveSession),
                "для {bad:?} ожидается NoActiveSession"
            );
        }
        // Валидный id: используется без создания второго каталога.
        let id = start_session(dir.path()).expect("start");
        let before = fs::read_dir(sessions_dir(dir.path()))
            .expect("read dir")
            .count();
        let guard = SessionGuard::attach_agent_session(dir.path(), &id).expect("attach");
        assert_eq!(guard.id(), id);
        let after = fs::read_dir(sessions_dir(dir.path()))
            .expect("read dir")
            .count();
        assert_eq!(before, after, "attach не создаёт вторую сессию");
        drop(guard);
    }

    /// FIX-TZ §1.5.1: `finish()` финализирует сессию (`summary.md` + снятие
    /// `current`) и возвращает путь; последующий `Drop` не перезаписывает
    /// `summary.md` (без паник).
    #[test]
    fn session_guard_finish_idempotent() {
        let dir = tempfile::tempdir().expect("tempdir");
        let guard = SessionGuard::start_agent_session(dir.path()).expect("start");
        let id = guard.id().to_owned();
        let summary = guard.finish().expect("finish").expect("путь к summary");
        assert!(summary.is_file(), "summary.md существует");
        assert!(!current_marker_path(dir.path()).exists(), "current снят");
        // guard потреблён finish(); его Drop уже прошёл безопасно. Повторная
        // финализация — тот же путь, без перезаписи.
        let before = std::fs::metadata(&summary).expect("metadata before");
        let again = finalize_session(dir.path(), &id).expect("finalize again");
        assert_eq!(
            again,
            Some(summary.clone()),
            "второй финализар возвращает тот же путь"
        );
        assert_eq!(
            std::fs::metadata(&summary).expect("metadata after").len(),
            before.len(),
            "summary не перезаписан"
        );
    }

    /// FIX-TZ §1.1.5: `start_session_replacing_active` финализирует предыдущую
    /// активную сессию (у неё появляется `summary.md`) и создаёт новую;
    /// `current` указывает на новую.
    #[test]
    fn start_session_replacing_active_finalizes_previous() {
        let dir = tempfile::tempdir().expect("tempdir");
        let id_a = start_session(dir.path()).expect("start A");
        let id_b = start_session_replacing_active(dir.path()).expect("start B");
        assert_ne!(id_a, id_b, "создан новый id");
        assert!(
            sessions_dir(dir.path())
                .join(&id_a)
                .join(SUMMARY_FILE)
                .is_file(),
            "A финализирована (есть summary.md)"
        );
        assert_eq!(
            active_session_id(dir.path()),
            Some(id_b.clone()),
            "current → B"
        );
    }
}
