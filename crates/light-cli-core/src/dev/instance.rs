//! ТЗ PHASE3-04: единственный экземпляр `light dev` на проект.
//!
//! Одновременно может жить **один** супервизор `light dev` на проект:
//! * `.light/dev.lock` — файл-лок (только `std::fs::File::try_lock`/`lock`,
//!   без `fs2`/`sysinfo`);
//! * `.light/dev-instance.json` — sidecar со состоянием (PID, порты, флаг
//!   готовности).
//!
//! Идентификация Light на порту — **только** по протоколу DevTools:
//! `PING\n` → `PONG\n`. Простой `is_port_open` для этого не годится (порт
//! может держать чужой процесс).
//!
//! Файлы, которые создаёт модуль:
//! ```text
//! .light/dev.lock            # пустой; нужен только для flock / LockFileEx
//! .light/dev-instance.json   # sidecar состояния (schema 1)
//! ```

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::lifecycle::{BuildStatus, DevEvent, DevPhase, DevState, transition};

/// Схемная версия sidecar-файла `.light/dev-instance.json`.
pub const SIDECAR_SCHEMA: u32 = 1;
/// Env-флаг: процесс является дочерним `light dev --detach`. Родитель передаёт
/// его, чтобы при провале (выходе до `Ready`) child оставлял sidecar с финальным
/// снимком (`Failed/Failed`) — родитель прочитает его для честного failure-JSON
/// и сам удалит файл при уборке (FIX-TZ §1.1).
pub const ENV_DETACH_CHILD: &str = "LIGHT_DEV_DETACH_CHILD";
/// Сколько ждать sidecar, пока владелец lock его не запишет.
const SIDECAR_RETRY: Duration = Duration::from_secs(2);
/// Сколько ждать освобождения lock после остановки предыдущего экземпляра.
const LOCK_WAIT: Duration = Duration::from_secs(10);
/// Сколько ждать освобождения lock после kill супервизора.
const LOCK_WAIT_AFTER_KILL: Duration = Duration::from_secs(5);
/// Сколько ждать закрытия порта после SHUTDOWN (до kill PID).
const PORT_CLOSE_WAIT: Duration = Duration::from_secs(5);
/// Сколько ждать закрытия порта после kill PID.
const PORT_CLOSE_WAIT_AFTER_KILL: Duration = Duration::from_secs(3);
/// Период опроса lock.
const LOCK_POLL: Duration = Duration::from_millis(200);
/// Период опроса порта.
const PORT_POLL: Duration = Duration::from_millis(100);

/// Результат остановки экземпляра `light dev`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopOutcome {
    /// Экземпляра нет: ни sidecar, ни живой процесс на порту.
    NoInstance,
    /// Экземпляр остановлен.
    Stopped {
        /// PID супервизора (если был известен из sidecar).
        supervisor_pid: Option<u32>,
        /// PID приложения (если был известен из sidecar).
        app_pid: Option<u32>,
    },
}

/// Ошибка работы с экземпляром `light dev`.
#[derive(Debug, Error)]
pub enum InstanceError {
    /// Порт занят процессом, который не отвечает как Light DevTools.
    #[error("порт {port} занят процессом, который не отвечает как Light DevTools (pid {pid:?})")]
    ForeignPort {
        /// Занятый порт DevTools.
        port: u16,
        /// PID процесса, занимающего порт (если удалось определить).
        pid: Option<u32>,
    },
    /// Не удалось освободить ресурс (lock / порт) за отведённое время.
    #[error("не удалось освободить {resource} за {timeout:?}")]
    Timeout {
        /// Имя ресурса (например, `"lock"` или `"port 9229"`).
        resource: &'static str,
        /// Выделенное время ожидания.
        timeout: Duration,
    },
    /// Системная ошибка.
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

/// Состояние экземпляра, записываемое в sidecar `.light/dev-instance.json`.
///
/// Schema 1:
/// ```json
/// {
///   "schema": 1,
///   "supervisor_pid": 1234,
///   "app_pid": 5678,
///   "devtools_port": 9229,
///   "web_port": 9228,
///   "ready": true,
///   "phase": "ready",
///   "build_status": "succeeded",
///   "session_id": "2026-12-05_12-00-00_a1b2c",
///   "workspace_root": "C:\\...",
///   "package_root": "C:\\...",
///   "binary": "C:\\...\\target\\hot-run\\app-....exe",
///   "started_at": "2026-12-05T12:00:00Z"
/// }
/// ```
///
/// Поля `phase`, `build_status` и `session_id` добавлены аддитивно и читаются
/// старыми версиями с `#[serde(default)]` (не сериализуются, если `None`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Sidecar {
    /// Схемная версия.
    pub schema: u32,
    /// PID супервизора (`light dev`).
    pub supervisor_pid: u32,
    /// PID приложения (или `None`, пока оно не запущено / после выхода).
    pub app_pid: Option<u32>,
    /// Порт TCP DevTools.
    pub devtools_port: u16,
    /// Порт Web UI (или `None` при `--no-web`).
    pub web_port: Option<u16>,
    /// Готов ли экземпляр (Web UI поднялся) для работы.
    pub ready: bool,
    /// Фаза жизненного цикла (см. [`crate::dev::lifecycle::DevPhase`]).
    #[serde(default)]
    pub phase: DevPhase,
    /// Статус сборки (см. [`crate::dev::lifecycle::BuildStatus`]).
    #[serde(default)]
    pub build_status: BuildStatus,
    /// ID agent-сессии (`--agent`; `None`, если сессия нет).
    /// Сериализуется только при `Some` (не `null`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// Корень воркспейса.
    pub workspace_root: Option<PathBuf>,
    /// Корень пакета.
    pub package_root: Option<PathBuf>,
    /// Путь к бинарнику приложения (если известно).
    pub binary: Option<PathBuf>,
    /// Момент старта в RFC3339 (UTC).
    pub started_at: String,
}

/// Экземпляр `light dev`: владеет файлом-локом и sidecar'ом состояния.
///
/// При завершении (через `Drop`) sidecar удаляется, а lock отпускается.
/// Сам файл `dev.lock` **не** удаляется (на Windows открытый файл нельзя
/// удалить, на Unix unlink ломает flock).
pub struct DevInstance {
    lock_file: File,
    sidecar_path: PathBuf,
    state: Sidecar,
    /// FIX-TZ §1.1 (B): это дочерний процесс `light dev --detach`. При выходе
    /// до готовности (`phase != Ready`) оставляет sidecar, чтобы родитель
    /// прочитал финальный снимок и сам его удалил при уборке.
    detach_child: bool,
}

impl DevInstance {
    /// Захватывает lock, останавливает предыдущий экземпляр (если есть) и
    /// проверяет порт DevTools.
    ///
    /// Порядок:
    /// 1. Создаёт `.light`, открывает `dev.lock`.
    /// 2. `try_lock`: занят → читает sidecar (с retry до 2 с), останавливает
    ///    предыдущий экземпляр (через sidecar или через порт), ждёт
    ///    освобождения lock; если всё ещё занят — kill супервизора (tree).
    /// 3. Проверяет порт: свободен → ок; PING/PONG → Light (SHUTDOWN, kill
    ///    PID, если нужно); иначе → [`InstanceError::ForeignPort`].
    /// 4. Пишет sidecar (`supervisor_pid = process::id()`, `app_pid = null`,
    ///    `ready = false`).
    pub fn acquire(
        project_root: &Path,
        devtools_port: u16,
        web_port: Option<u16>,
    ) -> Result<Self, InstanceError> {
        let light_dir = project_root.join(".light");
        std::fs::create_dir_all(&light_dir).map_err(InstanceError::from)?;
        let lock_path = light_dir.join("dev.lock");
        let sidecar_path = light_dir.join("dev-instance.json");

        let lock_file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&lock_path)
            .map_err(InstanceError::from)?;

        // 1) Попробовать занять lock.
        match lock_file.try_lock() {
            Ok(()) => {
                // Свободен — переходим к проверке порта.
            }
            Err(e) if is_lock_busy(&e) => {
                // 2) Занято. Читаем sidecar с retry (владелец мог не успеть).
                let sidecar = read_sidecar_with_retry(&sidecar_path, SIDECAR_RETRY);
                if let Some(sc) = &sidecar {
                    eprintln!(
                        "light dev: найден запущенный экземпляр (supervisor {}, app {}) — останавливаю",
                        sc.supervisor_pid,
                        sc.app_pid
                            .map(|p| p.to_string())
                            .unwrap_or_else(|| "-".to_owned())
                    );
                    stop_light_on_port(devtools_port, sc.app_pid)?;
                } else {
                    // Sidecar нет — останавливаем по порту (может быть
                    // чужой процесс или осиротевший экземпляр).
                    stop_by_port(devtools_port)?;
                }
                // Ждём освобождения lock.
                if !wait_lock(&lock_file, LOCK_WAIT) {
                    // Всё ещё занят: убиваем супервизора (tree), если известен.
                    if let Some(sc) = &sidecar
                        && sc.supervisor_pid > 0
                    {
                        let _ = kill_pid(sc.supervisor_pid, true);
                    }
                    if !wait_lock(&lock_file, LOCK_WAIT_AFTER_KILL) {
                        return Err(InstanceError::Timeout {
                            resource: "lock",
                            timeout: LOCK_WAIT_AFTER_KILL,
                        });
                    }
                }
                // FIX-TZ §1.6: финализируем сессию вытесненного экземпляра
                // **после** успешного освобождения lock (best effort,
                // summary.md), до записи нового sidecar. ID берём из sidecar,
                // прочитанного на шаге 2 (старый экземпляр мог удалить его
                // сам при своём остановке). При Timeout выше мы возвращаемся
                // раньше — сессию живого экземпляра не финализируем.
                if let Some(sc) = &sidecar
                    && let Some(session_id) = &sc.session_id
                {
                    let _ = super::super::session::finalize_session(project_root, session_id);
                }
            }
            Err(e) => return Err(InstanceError::from(std::io::Error::from(e))),
        }

        // 3) Проверка порта (после lock).
        if is_port_open(devtools_port) {
            if !ping(devtools_port) {
                eprintln!(
                    "light dev: порт {devtools_port} занят не-Light процессом (pid {:?}) — остановите его вручную",
                    pid_on_port(devtools_port)
                );
                return Err(InstanceError::ForeignPort {
                    port: devtools_port,
                    pid: pid_on_port(devtools_port),
                });
            }
            // Это Light — останавливаем.
            let sidecar = read_sidecar(&sidecar_path);
            let app_pid = sidecar
                .as_ref()
                .and_then(|sc| sc.app_pid)
                .or_else(|| pid_on_port(devtools_port));
            stop_light_on_port(devtools_port, app_pid)?;
        }

        // 3.5) FIX-TZ §1.6: stale-sidecar с `session_id` и без живого
        // экземпляра (порт свободен): старый экземпляр умер нечисто и не
        // успел очиститься — best-effort финалируем его сессию до перезаписи
        // sidecar. Идемпотентно: для живого экземпляра сессия уже
        // финализована (занятый lock / порт-ветка).
        if let Some(sc) = read_sidecar(&sidecar_path)
            && let Some(session_id) = &sc.session_id
        {
            let _ = super::super::session::finalize_session(project_root, session_id);
        }

        // 4) Пишем sidecar.
        let state = Sidecar {
            schema: SIDECAR_SCHEMA,
            supervisor_pid: std::process::id(),
            app_pid: None,
            devtools_port,
            web_port,
            ready: false,
            phase: DevPhase::Starting,
            build_status: BuildStatus::Pending,
            session_id: None,
            workspace_root: super::watch::resolve_workspace_root(project_root),
            package_root: Some(project_root.to_path_buf()),
            binary: None,
            started_at: now_rfc3339(),
        };
        write_sidecar(&sidecar_path, &state)?;

        Ok(DevInstance {
            lock_file,
            sidecar_path,
            state,
            detach_child: std::env::var(ENV_DETACH_CHILD)
                .map(|v| v == "1")
                .unwrap_or(false),
        })
    }

    /// Пишет `ready = true` и фактический web_port (`None` при `--no-web`).
    ///
    /// Совместимость: тонкая обёртка над [`Self::set_web_port`] +
    /// [`DevEvent::AppReady`]. Не вызывается из `cmd_dev::run` до готовности
    /// приложения (см. ТЗ 0.25.0 S1.6): готовность ставится только после
    /// DevTools handshake.
    pub fn mark_ready(&mut self, web_port: Option<u16>) -> std::io::Result<()> {
        self.set_web_port(web_port)?;
        self.apply_event(DevEvent::AppReady)
    }

    /// Применяет событие жизненного цикла из [`lifecycle`] и сохраняет sidecar.
    pub fn apply_event(&mut self, event: DevEvent) -> std::io::Result<()> {
        let state = DevState {
            phase: self.state.phase,
            build_status: self.state.build_status,
            ready: self.state.ready,
            app_pid: self.state.app_pid,
        };
        let next = transition(state, event);
        self.state.phase = next.phase;
        self.state.build_status = next.build_status;
        self.state.ready = next.ready;
        self.state.app_pid = next.app_pid;
        self.persist()
    }

    /// Записывает фактический web-порт после бинда (не выставляет `ready`).
    pub fn set_web_port(&mut self, web_port: Option<u16>) -> std::io::Result<()> {
        self.state.web_port = web_port;
        self.persist()
    }

    /// Записывает PID приложения (после первого spawn и после swap-spawn).
    pub fn set_app_pid(&mut self, pid: u32) -> std::io::Result<()> {
        self.state.app_pid = Some(pid);
        self.persist()
    }

    /// Сбрасывает PID приложения (при `Ev::Exited`).
    pub fn clear_app_pid(&mut self) -> std::io::Result<()> {
        self.state.app_pid = None;
        self.persist()
    }

    /// Записывает ID agent-сессии в sidecar (`--agent`, best effort).
    ///
    /// Нужна для остановки по sidecar (`stop`, eviction): сессия финализируется
    /// даже если `SessionGuard` не успел выполнить `Drop`.
    pub fn set_session_id(&mut self, session_id: Option<String>) -> std::io::Result<()> {
        self.state.session_id = session_id;
        self.persist()
    }

    /// FIX-TZ §1.1 (B): помечает экземпляр как дочерний `light dev --detach`.
    /// При этом `Drop` оставляет sidecar при выходе до `Ready`, чтобы родитель
    /// прочитал финальный снимок. Публично — для тестов (в производстве флаг
    /// читается из env в [`Self::acquire`]).
    pub fn set_detach_child(&mut self, v: bool) {
        self.detach_child = v;
    }

    /// PID супервизора (этого процесса).
    pub fn supervisor_pid(&self) -> u32 {
        self.state.supervisor_pid
    }

    /// Путь к sidecar-файлу.
    pub fn sidecar_path(&self) -> &Path {
        &self.sidecar_path
    }

    /// Пишет текущее состояние в sidecar (через tmp-файл + rename).
    fn persist(&mut self) -> std::io::Result<()> {
        write_sidecar(&self.sidecar_path, &self.state)
    }
}

impl Drop for DevInstance {
    fn drop(&mut self) {
        // FIX-TZ §1.1 (B): дочерний `light dev --detach` (флаг `detach_child`),
        // вышедший до готовности (`phase != Ready`), оставляет sidecar — родителю
        // нужен финальный снимок (`Failed/Failed`) для честного failure-JSON;
        // родитель удалит файл при уборке. Во всех остальных случаях (обычный
        // `light dev`, или выход в `Ready`) sidecar удаляется как раньше.
        // Lock в любом случае отпускаем.
        let keep_sidecar = self.detach_child && self.state.phase != DevPhase::Ready;
        if !keep_sidecar {
            let _ = std::fs::remove_file(&self.sidecar_path);
        }
        let _ = self.lock_file.unlock();
    }
}

/// Останавливает запущенный экземпляр `light dev` в `project_root` и возвращает
/// [`StopOutcome`].
///
/// Если экземпляра нет (нет sidecar, порт свободен **или занят чужим
/// процессом**) — [`StopOutcome::NoInstance`]: чужой процесс не трогаем и не
/// возвращаем [`InstanceError::ForeignPort`] — `stop` успешен (exit 0), даже
/// если порт после остановки занят.
///
/// Единственная ошибка кроме I/O: [`InstanceError::Timeout`] (lock не
/// освобождён за отведённое время после убийства супервизора).
///
/// ТЗ 0.25.0 S1.5 (BUG-13): остановка идёт по sidecar + lock, не по порту;
/// session из sidecar финализируется best-effort (`summary.md`).
pub fn stop(project_root: &Path, devtools_port: u16) -> Result<StopOutcome, InstanceError> {
    let light_dir = project_root.join(".light");
    let lock_path = light_dir.join("dev.lock");
    let sidecar_path = light_dir.join("dev-instance.json");

    // 1) Читаем sidecar (может отсутствовать).
    let sidecar = read_sidecar(&sidecar_path);

    // 2) Нет sidecar: решение по порту.
    if sidecar.is_none() {
        if !is_port_open(devtools_port) || !ping(devtools_port) {
            // Порт свободен либо занят чужим процессом (не отвечает как
            // Light): не трогаем, экземпляра нет.
            return Ok(StopOutcome::NoInstance);
        }
        // Light на порту без sidecar (осиротевший экземпляр) — останавливаем по порту.
        let pid = pid_on_port(devtools_port);
        send_shutdown(devtools_port);
        if !wait_port_free(devtools_port, PORT_CLOSE_WAIT) {
            if let Some(p) = pid {
                let _ = kill_pid(p, false);
            }
            if !wait_port_free(devtools_port, PORT_CLOSE_WAIT_AFTER_KILL) {
                return Err(InstanceError::Timeout {
                    resource: "port 9229",
                    timeout: PORT_CLOSE_WAIT_AFTER_KILL,
                });
            }
        }
        return Ok(StopOutcome::Stopped {
            supervisor_pid: None,
            app_pid: pid,
        });
    }

    let sidecar = sidecar.unwrap();
    let supervisor_pid = sidecar.supervisor_pid;
    let app_pid = sidecar.app_pid;
    let session_id = sidecar.session_id.clone();

    // 3) Sidecar есть. Пытаемся занять lock: если супервизор жив, он его держит.
    let lock_file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock_path)
        .map_err(InstanceError::from)?;
    let locked = match lock_file.try_lock() {
        Ok(()) => true,
        Err(e) if is_lock_busy(&e) => false,
        Err(e) => return Err(InstanceError::from(std::io::Error::from(e))),
    };

    if !locked {
        // Супервизор держит lock. Сначала мягко останавливаем приложение
        // (SHUTDOWN) — только если порт отвечает как Light; чужой порт не
        // трогаем. Затем убиваем дерево супервизора.
        if is_port_open(devtools_port) && ping(devtools_port) {
            let _ = send_shutdown(devtools_port);
        }
        if supervisor_pid > 0 && supervisor_pid != std::process::id() {
            let _ = kill_pid(supervisor_pid, true);
            // На Unix tree-kill не реализован — убиваем app дополнительно.
            #[cfg(unix)]
            if let Some(p) = app_pid {
                let _ = kill_pid(p, false);
            }
        }
        if !wait_lock(&lock_file, LOCK_WAIT) {
            // Всё ещё занят — убиваем app напрямую.
            if let Some(p) = app_pid {
                let _ = kill_pid(p, false);
            }
            if !wait_lock(&lock_file, LOCK_WAIT_AFTER_KILL) {
                return Err(InstanceError::Timeout {
                    resource: "lock",
                    timeout: LOCK_WAIT_AFTER_KILL,
                });
            }
        }
    } else {
        // Lock свободен: протухший sidecar. Не убиваем `supervisor_pid` — PID
        // мог быть переиспользован. Приложение останавливаем best-effort:
        // SHUTDOWN, если отвечает как Light, иначе kill app_pid (ошибку
        // «процесса нет» игнорируем).
        if is_port_open(devtools_port) && ping(devtools_port) {
            let _ = send_shutdown(devtools_port);
        } else if let Some(p) = app_pid {
            let _ = kill_pid(p, false);
        }
    }

    // 4) Удаляем sidecar, отпускаем lock.
    let _ = std::fs::remove_file(&sidecar_path);
    let _ = lock_file.unlock();

    // 5) Best-effort финализация session из sidecar (summary.md, снятие
    //    current). Идемпотентно: повторный вызов не портит summary.
    if let Some(id) = session_id {
        let _ = super::super::session::finalize_session(project_root, &id);
    }

    Ok(StopOutcome::Stopped {
        supervisor_pid: Some(supervisor_pid),
        app_pid,
    })
}

// ===================== Помощники =========================================

/// Проверяет, отвечает ли порт как Light DevTools: handshake v1
/// (`HELLO\n` → `LIGHT-DEVTOOLS <version>\n`; legacy-пир 0.24.x подтверждается
/// `PING` → `PONG`). См. [`crate::devtools::probe_peer`].
pub(super) fn ping(port: u16) -> bool {
    crate::devtools::probe_peer(port).is_ok()
}

/// Отправляет `SAVE_ALL\n` (best-effort, ждёт ответ до 500 мс), затем
/// `SHUTDOWN\n`. Возвращает `true`, если SHUTDOWN был отправлен.
pub(super) fn send_shutdown(port: u16) -> bool {
    let mut stream = match TcpStream::connect(("127.0.0.1", port)) {
        Ok(s) => s,
        Err(_) => return false,
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
    if stream.write_all(b"SAVE_ALL\n").is_err() {
        return false;
    }
    let _ = stream.flush();
    // Ждём ответа `ok` (best-effort, чтобы дать UI-потоку сохранить state).
    let mut reader = BufReader::new(&stream);
    let mut line = String::new();
    let _ = reader.read_line(&mut line);
    if stream.write_all(b"SHUTDOWN\n").is_err() {
        return false;
    }
    stream.flush().is_ok()
}

/// Ищет PID процесса, слушающего порт `port`.
///
/// Windows: `netstat -ano -p tcp` + [`parse_netstat_listener_pid`].
/// Unix: `lsof -nP -iTCP:<port> -sTCP:LISTEN -t`; fallback `ss -ltnp` +
/// regex `pid=(\d+)`.
///
/// Не найден → `None` (не гадать).
pub(super) fn pid_on_port(port: u16) -> Option<u32> {
    #[cfg(windows)]
    {
        let output = Command::new("netstat")
            .args(["-ano", "-p", "tcp"])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&output.stdout);
        parse_netstat_listener_pid(&text, port)
    }
    #[cfg(unix)]
    {
        // lsof: каждое PID в отдельной строке.
        let output = Command::new("lsof")
            .args(["-nP", "-iTCP", &format!("-{port}"), "-sTCP:LISTEN", "-t"])
            .output()
            .ok()?;
        if output.status.success() {
            for line in String::from_utf8_lossy(&output.stdout).lines() {
                if let Ok(pid) = line.trim().parse::<u32>() {
                    return Some(pid);
                }
            }
        }
        // Fallback: ss -ltnp + pid=(\d+).
        let output = Command::new("ss").args(["-ltnp"]).output().ok()?;
        if !output.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&output.stdout);
        parse_ss_listener_pid(&text, port)
    }
}

/// Разбирает PID процесса, слушающего `port`, из вывода
/// `netstat -ano -p tcp`.
///
/// Совпадением считается строка в состоянии `LISTENING`, содержащая `:<port>`,
/// у которой последнее поле — числовой PID.
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn parse_netstat_listener_pid(text: &str, port: u16) -> Option<u32> {
    let needle = format!(":{port}");
    for line in text.lines() {
        if !line.contains("LISTENING") || !line.contains(&needle) {
            continue;
        }
        let pid = line.split_whitespace().next_back()?.parse::<u32>().ok()?;
        return Some(pid);
    }
    None
}

/// Разбирает PID процесса, слушающего `port`, из вывода `ss -ltnp`.
///
/// Строка должна содержать `:<port>` и `pid=(\d+)`.
#[cfg_attr(not(unix), allow(dead_code))]
pub(super) fn parse_ss_listener_pid(text: &str, port: u16) -> Option<u32> {
    let needle = format!(":{port}");
    for line in text.lines() {
        if !line.contains(&needle) {
            continue;
        }
        if let Some(idx) = line.find("pid=") {
            let rest = &line[idx + "pid=".len()..];
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if !digits.is_empty() {
                return digits.parse::<u32>().ok();
            }
        }
    }
    None
}

/// Убивает процесс:
/// * Windows — `taskkill /PID <p> /F` (+`/T` для дерева процесса);
/// * Unix — `TERM`, пауза 500 мс, затем `KILL`.
///
/// Отказывает в `pid == 0` и в текущем процессе.
pub(super) fn kill_pid(pid: u32, tree: bool) -> std::io::Result<()> {
    if pid == 0 || pid == std::process::id() {
        return Err(std::io::Error::new(
            ErrorKind::InvalidInput,
            "отказ в остановке pid 0 или текущего процесса",
        ));
    }
    #[cfg(windows)]
    {
        let mut cmd = Command::new("taskkill");
        cmd.arg("/PID").arg(pid.to_string());
        cmd.arg("/F");
        if tree {
            cmd.arg("/T");
        }
        let output = cmd.output()?;
        if !output.status.success() {
            return Err(std::io::Error::other(format!(
                "taskkill не удалось остановить pid {pid}: {}",
                String::from_utf8_lossy(&output.stderr)
            )));
        }
        Ok(())
    }
    #[cfg(unix)]
    {
        // TERM, пауза, затем KILL (если жив).
        // `tree` используется только на Windows (`taskkill /T`): на Unix
        // killing процессного дерева без дополнительных зависимостей не делается.
        let _ = tree;
        // `.output()` (не `.status()`): дочерний stderr не наследуется, иначе
        // GNU `kill` при уже завершившемся процессе (`kill -0`/`-TERM`) пишет
        // "No such process" в stderr CLI и ломает `--stop --json` (stderr пуст).
        let _ = Command::new("kill")
            .arg("-TERM")
            .arg(pid.to_string())
            .output();
        std::thread::sleep(Duration::from_millis(500));
        let still_alive = Command::new("kill")
            .arg("-0")
            .arg(pid.to_string())
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if still_alive {
            let _ = Command::new("kill")
                .arg("-KILL")
                .arg(pid.to_string())
                .output();
        }
        Ok(())
    }
}

/// Останавливает Light-приложение на порту: SHUTDOWN, ожидает закрытия; если
/// не закрылось — kill PID (из sidecar или по порту).
fn stop_light_on_port(devtools_port: u16, app_pid: Option<u32>) -> Result<(), InstanceError> {
    send_shutdown(devtools_port);
    if !wait_port_free(devtools_port, PORT_CLOSE_WAIT) {
        if let Some(p) = app_pid {
            let _ = kill_pid(p, false);
        }
        if !wait_port_free(devtools_port, PORT_CLOSE_WAIT_AFTER_KILL) {
            return Err(InstanceError::Timeout {
                resource: "port 9229",
                timeout: PORT_CLOSE_WAIT_AFTER_KILL,
            });
        }
    }
    eprintln!("light dev: предыдущий экземпляр остановлен, порт {devtools_port} свободен");
    Ok(())
}

/// Останавливает процесс на порту (без проверки, что это Light). Возвращает
/// ошибку, если порт занят чужим процессом.
fn stop_by_port(devtools_port: u16) -> Result<(), InstanceError> {
    if !is_port_open(devtools_port) {
        return Ok(());
    }
    if !ping(devtools_port) {
        eprintln!(
            "light dev: порт {devtools_port} занят не-Light процессом (pid {:?}) — остановите его вручную",
            pid_on_port(devtools_port)
        );
        return Err(InstanceError::ForeignPort {
            port: devtools_port,
            pid: pid_on_port(devtools_port),
        });
    }
    stop_light_on_port(devtools_port, pid_on_port(devtools_port))?;
    Ok(())
}

/// Проверяет, открыт ли TCP-порт (транспортная проверка).
fn is_port_open(port: u16) -> bool {
    super::watch::is_port_open(port)
}

/// Ждёт освобождения lock в течение `timeout`. Возвращает `true`, если lock
/// занят успешно (и остаётся занятым).
fn wait_lock(file: &File, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        match file.try_lock() {
            Ok(()) => return true,
            Err(e) if is_lock_busy(&e) => {
                if Instant::now() >= deadline {
                    return false;
                }
                std::thread::sleep(LOCK_POLL);
            }
            Err(_) => return false,
        }
    }
}

/// Ждёт, пока порт перестанет принимать соединения (в течение `timeout`).
fn wait_port_free(port: u16, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if !is_port_open(port) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(PORT_POLL);
    }
}

/// Читает текущий sidecar из `<project_root>/.light/dev-instance.json`.
///
/// Публичный доступ для родителя `--detach` и остальных компонентов: битый или
/// отсутствующий sidecar → `None`.
pub fn current_sidecar(project_root: &Path) -> Option<Sidecar> {
    read_sidecar(&project_root.join(".light").join("dev-instance.json"))
}

/// ТЗ 0.25.0 S2.4: sidecar живого экземпляра `light dev`.
///
/// Читает sidecar и проверяет liveness по lock: супервизор жив, только если
/// `.light/dev.lock` занят (`try_lock` → busy). Свободный lock (протухший
/// sidecar), отсутствие lock или sidecar → `None`. Ничего не убивает; если
/// lock удалось занять (он был свободен) — сразу отпускает.
pub fn live_sidecar(project_root: &Path) -> Option<Sidecar> {
    let sidecar = read_sidecar(&project_root.join(".light").join("dev-instance.json"))?;
    let lock_path = project_root.join(".light").join("dev.lock");
    let lock_file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&lock_path)
        .ok()?;
    match lock_file.try_lock() {
        Ok(()) => {
            let _ = lock_file.unlock();
            None
        }
        Err(e) if is_lock_busy(&e) => Some(sidecar),
        Err(_) => None,
    }
}

/// Читает sidecar из `path`; `None` при отсутствии файла или ошибке разбора.
fn read_sidecar(path: &Path) -> Option<Sidecar> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// Читает sidecar с retry до `timeout` (владелец lock мог не успеть записать).
fn read_sidecar_with_retry(path: &Path, timeout: Duration) -> Option<Sidecar> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(sc) = read_sidecar(path) {
            return Some(sc);
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(PORT_POLL);
    }
}

/// Пишет sidecar атомарно (tmp-файл + rename).
fn write_sidecar(path: &Path, state: &Sidecar) -> std::io::Result<()> {
    let json = serde_json::to_string_pretty(state)?;
    let dir = path.parent().unwrap_or_else(|| Path::new(""));
    let tmp = dir.join(".dev-instance.json.tmp");
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Проверяет, является ли ошибка занятым локом: `TryLockError::WouldBlock`
/// (на Windows — `ERROR_LOCK_VIOLATION`, на Unix — `EWOULDBLOCK`).
fn is_lock_busy(err: &TryLockError) -> bool {
    matches!(err, TryLockError::WouldBlock)
}

/// Текущее время в RFC3339 (UTC), например `2026-12-05T12:00:00Z`.
fn now_rfc3339() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    // Civil-from-days (алгоритм Хоарда Хинанта).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mo <= 2 { y + 1 } else { y };
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", y, mo, d, h, m, s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, Write};
    use std::net::TcpListener;

    /// Sidecar: запись → чтение → тождество по полям; битый JSON → `None`.
    #[test]
    fn sidecar_roundtrip() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("dev-instance.json");
        let state = Sidecar {
            schema: SIDECAR_SCHEMA,
            supervisor_pid: 1234,
            app_pid: Some(5678),
            devtools_port: 9229,
            web_port: Some(9228),
            ready: true,
            phase: DevPhase::Ready,
            build_status: BuildStatus::Succeeded,
            session_id: Some("2026-12-05_12-00-00_a1b2c".to_owned()),
            workspace_root: Some(PathBuf::from("/ws")),
            package_root: Some(PathBuf::from("/pkg")),
            binary: Some(PathBuf::from("/target/hot-run/app.exe")),
            started_at: "2026-12-05T12:00:00Z".to_owned(),
        };
        write_sidecar(&path, &state).expect("write");
        let read = read_sidecar(&path).expect("read");
        assert_eq!(read, state);
        // Битый JSON → None, без паники.
        std::fs::write(&path, "это не json").expect("write bad");
        assert!(read_sidecar(&path).is_none());
    }

    /// Старый sidecar без полей `phase`/`build_status` (schema 1)
    /// десериализуется с дефолтами: `Starting`/`Pending`.
    #[test]
    fn legacy_sidecar_without_new_fields() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("dev-instance.json");
        let legacy = r#"{
            "schema": 1,
            "supervisor_pid": 1234,
            "app_pid": null,
            "devtools_port": 9229,
            "web_port": null,
            "ready": false,
            "workspace_root": "/ws",
            "package_root": "/pkg",
            "binary": null,
            "started_at": "2026-12-05T12:00:00Z"
        }"#;
        std::fs::write(&path, legacy).expect("write");
        let read = read_sidecar(&path).expect("read");
        assert_eq!(read.phase, DevPhase::Starting);
        assert_eq!(read.build_status, BuildStatus::Pending);
        assert_eq!(read.supervisor_pid, 1234);
        assert!(!read.ready);
    }

    /// Lock занят → после освобождения можно занять.
    #[test]
    fn lock_busy_then_free() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("dev.lock");
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&path)
            .expect("open");
        file.try_lock().expect("lock");
        // Второй файл на том же пути — lock занят.
        let other = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&path)
            .expect("open other");
        let err = other.try_lock().expect_err("oжидался busy lock");
        assert!(is_lock_busy(&err), "ожидался busy lock");
        // Освобождаем.
        file.unlock().expect("unlock");
        assert!(other.try_lock().is_ok(), "lock должен быть свободен");
    }

    /// `parse_netstat_listener_pid`: IPv4/IPv6, несколько строк, нет совпадений.
    #[test]
    fn test_parse_netstat_listener_pid() {
        // IPv4 LISTENING;_ESTABLISHED-строка с тем же портом не должна
        // совпасть (PID клиента — не listener).
        let text = "netstat -ano -p tcp\n\
                     Active Connection:\n\
                     Proto Local Address Foreign Address State PID\n\
                     TCP 127.0.0.1:9229 0.0.0.0:0 LISTENING 1234\n\
                     TCP 127.0.0.1:50000 127.0.0.1:9229 ESTABLISHED 5678\n";
        assert_eq!(super::parse_netstat_listener_pid(text, 9229), Some(1234));
        // IPv6.
        let text6 = "TCP [::1]:9229 [::]:0 LISTENING 4321\n";
        assert_eq!(super::parse_netstat_listener_pid(text6, 9229), Some(4321));
        // Совпадений нет → None.
        assert_eq!(super::parse_netstat_listener_pid(text, 12345), None);
        // Только ESTABLISHED — listener нет → None.
        let established_only = "TCP 127.0.0.1:50000 127.0.0.1:9229 ESTABLISHED 5678\n";
        assert_eq!(
            super::parse_netstat_listener_pid(established_only, 9229),
            None
        );
    }

    /// `parse_ss_listener_pid`: строка с `:<port>` и `pid=(\d+)`.
    #[test]
    fn test_parse_ss_listener_pid() {
        let text = "Netid State Recv-Q Send-Q Local Address:Port Peer Address:Port Process\n\
                     tcp LISTEN 0 128 127.0.0.1:9229 0.0.0.0:* users:((\"light-fw\",pid=1234,fd=3))\n";
        assert_eq!(super::parse_ss_listener_pid(text, 9229), Some(1234));
        // Без pid → None.
        let no_pid = "tcp LISTEN 0 128 127.0.0.1:9229 0.0.0.0:* \n";
        assert_eq!(super::parse_ss_listener_pid(no_pid, 9229), None);
    }

    /// `ping`: handshake v1 (fake-сервер отвечает `LIGHT-DEVTOOLS 1` на
    /// `HELLO`).
    #[test]
    fn ping_pong() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("accept");
            let mut stream = stream;
            let mut line = String::new();
            let _ = std::io::BufReader::new(&mut stream).read_line(&mut line);
            assert_eq!(line.trim(), "HELLO");
            let _ = stream.write_all(b"LIGHT-DEVTOOLS 1\n");
        });
        assert!(ping(port), "ожидалась версия протокола");
        let _ = handle.join();
    }

    /// `ping`: чужой ответ (не PONG) → false.
    #[test]
    fn ping_foreign() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("accept");
            let mut stream = stream;
            let mut line = String::new();
            let _ = std::io::BufReader::new(&mut stream).read_line(&mut line);
            // Чужой процесс не отвечает PONG.
            let _ = stream.write_all(b"hello\n");
        });
        assert!(!ping(port), "ожидался не-PONG");
        let _ = handle.join();
    }

    /// ТЗ 0.25.0 S2.1 (BUG-12): пир, отвечающий `PONG` на любую строку,
    /// больше не проходит handshake → false.
    #[test]
    fn ping_foreign_pong_only() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("accept");
            let mut stream = stream;
            let mut line = String::new();
            let _ = std::io::BufReader::new(&mut stream).read_line(&mut line);
            let _ = stream.write_all(b"PONG\n");
        });
        assert!(!ping(port), "PONG-только пир должен быть отклонён");
        let _ = handle.join();
    }

    /// ТЗ 0.25.0 S2.1 (BUG-12): чужой текст ответа → false.
    #[test]
    fn ping_foreign_hello() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("accept");
            let mut stream = stream;
            let mut line = String::new();
            let _ = std::io::BufReader::new(&mut stream).read_line(&mut line);
            let _ = stream.write_all(b"hello from foreign\n");
        });
        assert!(!ping(port), "чужой текст должен быть отклонён");
        let _ = handle.join();
    }

    /// ТЗ 0.25.0 S2.1: legacy-пир 0.24.x (`unknown command` на `HELLO`,
    /// `PONG` на `PING`) проходит handshake → true.
    #[test]
    fn ping_legacy_peer() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("accept");
            let mut stream = stream;
            let mut line = String::new();
            let _ = std::io::BufReader::new(&mut stream).read_line(&mut line);
            assert_eq!(line.trim(), "HELLO");
            let _ = stream.write_all(b"unknown command\n");
            line.clear();
            let _ = std::io::BufReader::new(&mut stream).read_line(&mut line);
            assert_eq!(line.trim(), "PING");
            let _ = stream.write_all(b"PONG\n");
        });
        assert!(ping(port), "legacy-пир должен пройти handshake");
        let _ = handle.join();
    }

    /// ТЗ 0.25.0 S2.1: пир с другой версией протокола → false.
    #[test]
    fn ping_protocol_mismatch() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("accept");
            let mut stream = stream;
            let mut line = String::new();
            let _ = std::io::BufReader::new(&mut stream).read_line(&mut line);
            let _ = stream.write_all(b"LIGHT-DEVTOOLS 999\n");
        });
        assert!(!ping(port), "несовместимая версия должна быть отклонена");
        let _ = handle.join();
    }

    /// `send_shutdown`: fake-сервер должен получить `SAVE_ALL\n` и `SHUTDOWN\n`.
    #[test]
    fn shutdown_wire() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("accept");
            let mut stream = stream;
            let mut lines: Vec<String> = Vec::new();
            for _ in 0..2 {
                let mut line = String::new();
                let _ = std::io::BufReader::new(&mut stream).read_line(&mut line);
                lines.push(line.trim().to_owned());
            }
            let _ = stream.write_all(b"ok\n");
            lines
        });
        assert!(send_shutdown(port), "SHUTDOWN должен быть отправлен");
        let lines = handle.join().unwrap();
        assert_eq!(lines[0], "SAVE_ALL");
        assert_eq!(lines[1], "SHUTDOWN");
    }

    /// `stop` без экземпляра → `NoInstance`.
    #[test]
    fn stop_outcome_no_instance() {
        let dir = tempfile::tempdir().expect("tempdir");
        // Свободный порт (TcpListener → drop) — чтобы тест не зависит от 9229.
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let outcome = stop(dir.path(), port).expect("stop");
        assert!(
            matches!(outcome, StopOutcome::NoInstance),
            "ожидался NoInstance, получили {outcome:?}"
        );
    }

    /// `stop` с чужим листенером на порту (без sidecar) → `NoInstance`,
    /// листенер не трогается (BUG-13).
    #[test]
    fn stop_ignores_foreign_listener() {
        let dir = tempfile::tempdir().expect("tempdir");
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        // Чужой процесс не отвечает PONG — держим коннектор в фоне.
        let handle = std::thread::spawn(move || {
            while let Ok((stream, _)) = listener.accept() {
                let _ = stream;
            }
        });
        let outcome = stop(dir.path(), port).expect("stop");
        assert!(
            matches!(outcome, StopOutcome::NoInstance),
            "ожидался NoInstance, получили {outcome:?}"
        );
        // Листенер жив.
        assert!(
            std::net::TcpStream::connect(("127.0.0.1", port)).is_ok(),
            "чужой листенер должен продолжить слушать"
        );
        drop(handle);
    }

    /// `stop` с протухшим sidecar (lock свободен, мёртвые PID): не убивает
    /// `supervisor_pid` (PID может быть переиспользован), удаляет sidecar,
    /// возвращает `Stopped`.
    #[test]
    fn stop_stale_sidecar() {
        let dir = tempfile::tempdir().expect("tempdir");
        // Свободный порт (TcpListener → drop) — чтобы тест не зависит от 9229.
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let sidecar = Sidecar {
            schema: SIDECAR_SCHEMA,
            supervisor_pid: 4242,
            // `app_pid: None` — чтобы тест не пытался убить чужой процесс
            // (PID 5454 мог быть переиспользован); kill app_pid по sidecar —
            // E2E-покрытие.
            app_pid: None,
            devtools_port: port,
            web_port: None,
            ready: false,
            phase: DevPhase::Ready,
            build_status: BuildStatus::Succeeded,
            session_id: None,
            workspace_root: None,
            package_root: None,
            binary: None,
            started_at: "2026-12-05T12:00:00Z".to_owned(),
        };
        std::fs::create_dir_all(dir.path().join(".light")).expect("create .light");
        write_sidecar(
            &dir.path().join(".light").join("dev-instance.json"),
            &sidecar,
        )
        .expect("write sidecar");
        let outcome = stop(dir.path(), port).expect("stop");
        assert!(
            matches!(
                outcome,
                StopOutcome::Stopped {
                    supervisor_pid: Some(4242),
                    app_pid: None
                }
            ),
            "ожидался Stopped, получили {outcome:?}"
        );
        assert!(
            !dir.path().join(".light").join("dev-instance.json").exists(),
            "sidecar удалён"
        );
    }

    /// `stop` финализирует session из sidecar (`session_id`): `summary.md`
    /// появляется, маркер `current` снимается (BUG-11).
    #[test]
    fn stop_finalizes_session_from_sidecar() {
        let dir = tempfile::tempdir().expect("tempdir");
        let session_id = crate::session::start_session(dir.path()).expect("start session");
        // Свободный порт (TcpListener → drop) — чтобы тест не зависит от 9229.
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let sidecar = Sidecar {
            schema: SIDECAR_SCHEMA,
            supervisor_pid: 4242,
            app_pid: None,
            devtools_port: port,
            web_port: None,
            ready: false,
            phase: DevPhase::Ready,
            build_status: BuildStatus::Succeeded,
            session_id: Some(session_id.clone()),
            workspace_root: None,
            package_root: None,
            binary: None,
            started_at: "2026-12-05T12:00:00Z".to_owned(),
        };
        std::fs::create_dir_all(dir.path().join(".light")).expect("create .light");
        write_sidecar(
            &dir.path().join(".light").join("dev-instance.json"),
            &sidecar,
        )
        .expect("write sidecar");
        let outcome = stop(dir.path(), port).expect("stop");
        assert!(
            matches!(outcome, StopOutcome::Stopped { .. }),
            "ожидался Stopped, получили {outcome:?}"
        );
        let session_dir = dir
            .path()
            .join(".light")
            .join("agent-sessions")
            .join(&session_id);
        assert!(
            session_dir.join("summary.md").is_file(),
            "summary.md сгенерирован"
        );
        assert!(
            !dir.path()
                .join(".light")
                .join("agent-sessions")
                .join("current")
                .exists(),
            "current снят"
        );
    }

    /// FIX-TZ §1.6: `session_id` в sidecar сериализуется только при `Some`
    /// (ключ отсутствует при `None`, не `null`); legacy JSON без новых полей
    /// десериализуется в `Starting`/`Pending`/`None`.
    #[test]
    fn sidecar_session_id_serde() {
        let base = Sidecar {
            schema: SIDECAR_SCHEMA,
            supervisor_pid: 1234,
            app_pid: None,
            devtools_port: 9229,
            web_port: None,
            ready: false,
            phase: DevPhase::Starting,
            build_status: BuildStatus::Pending,
            session_id: None,
            workspace_root: None,
            package_root: None,
            binary: None,
            started_at: "2026-12-05T12:00:00Z".to_owned(),
        };
        // `None` → ключ `session_id` в JSON отсутствует (не `null`).
        let v = serde_json::to_value(&base).expect("to_value");
        assert!(
            !v.as_object().unwrap().contains_key("session_id"),
            "при None ключ session_id отсутствует"
        );
        // `Some(id)` → ключ присутствует.
        let with_id = Sidecar {
            session_id: Some("2026-12-05_12-00-00_a1b2c".to_owned()),
            ..base
        };
        let v = serde_json::to_value(&with_id).expect("to_value");
        assert_eq!(
            v.get("session_id").and_then(|x| x.as_str()),
            Some("2026-12-05_12-00-00_a1b2c"),
            "при Some ключ session_id присутствует"
        );
        // Legacy JSON без `phase`/`build_status`/`session_id` → дефолты.
        let legacy = r#"{
            "schema": 1,
            "supervisor_pid": 1234,
            "app_pid": null,
            "devtools_port": 9229,
            "web_port": null,
            "ready": false,
            "workspace_root": "/ws",
            "package_root": "/pkg",
            "binary": null,
            "started_at": "2026-12-05T12:00:00Z"
        }"#;
        let read: Sidecar = serde_json::from_str(legacy).expect("from_str");
        assert_eq!(read.phase, DevPhase::Starting);
        assert_eq!(read.build_status, BuildStatus::Pending);
        assert_eq!(read.session_id, None);
    }

    /// FIX-TZ §1.6: `acquire` с свободным lock + свободным портом + stale
    /// sidecar с `session_id` финализирует сессию (summary.md, current снят)
    /// и пишет новый sidecar с `session_id=None`.
    #[test]
    fn acquire_finalizes_stale_sidecar_session() {
        let dir = tempfile::tempdir().expect("tempdir");
        // Свободный порт (TcpListener → drop) — чтобы тест не зависел от 9229.
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        // Создаём сессию, на которую указывает stale sidecar.
        let session_id = crate::session::start_session(dir.path()).expect("start session");
        std::fs::create_dir_all(dir.path().join(".light")).expect("create .light");
        let sidecar = Sidecar {
            schema: SIDECAR_SCHEMA,
            supervisor_pid: 4242,
            app_pid: None,
            devtools_port: port,
            web_port: None,
            ready: false,
            phase: DevPhase::Ready,
            build_status: BuildStatus::Succeeded,
            session_id: Some(session_id.clone()),
            workspace_root: None,
            package_root: None,
            binary: None,
            started_at: "2026-12-05T12:00:00Z".to_owned(),
        };
        write_sidecar(
            &dir.path().join(".light").join("dev-instance.json"),
            &sidecar,
        )
        .expect("write sidecar");
        let instance = DevInstance::acquire(dir.path(), port, None).expect("acquire");
        // Сессия stale sidecar финализирована.
        let session_dir = dir
            .path()
            .join(".light")
            .join("agent-sessions")
            .join(&session_id);
        assert!(
            session_dir.join("summary.md").is_file(),
            "summary.md сгенерирован"
        );
        assert!(
            !dir.path()
                .join(".light")
                .join("agent-sessions")
                .join("current")
                .exists(),
            "current снят"
        );
        // Новый sidecar: session_id == None (ключ отсутствует в JSON).
        let new_sidecar = current_sidecar(dir.path()).expect("read new sidecar");
        assert_eq!(
            new_sidecar.session_id, None,
            "новый sidecar имеет session_id=None"
        );
        drop(instance);
    }

    /// `InstanceError::ForeignPort` в выводе упоминает PID.
    #[test]
    fn instance_error_display_mentions_pid() {
        let err = InstanceError::ForeignPort {
            port: 9229,
            pid: Some(9999),
        };
        let msg = err.to_string();
        assert!(msg.contains("9229"), "не хватает порта: {msg}");
        assert!(msg.contains("9999"), "не хватает PID: {msg}");
    }

    /// FIX-TZ §1.1 (B): дочерний `light dev --detach` (`detach_child`), вышедший
    /// до готовности (`Failed`), оставляет sidecar — родитель читает финальный
    /// снимок и удаляет файл при уборке. Падает на коде до B (там sidecar всегда
    /// удалялся в `Drop`).
    #[test]
    fn detach_child_keeps_sidecar_on_failure() {
        let dir = tempfile::tempdir().expect("tempdir");
        // Свободный порт (TcpListener → drop) — чтобы тест не зависел от 9229.
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let mut instance = DevInstance::acquire(dir.path(), port, None).expect("acquire");
        instance.set_detach_child(true);
        // Starting → Building → Failed.
        instance
            .apply_event(DevEvent::BuildStarted)
            .expect("build started");
        instance
            .apply_event(DevEvent::BuildFailed)
            .expect("build failed");
        drop(instance);
        assert!(
            dir.path().join(".light").join("dev-instance.json").exists(),
            "sidecar должен остаться (detach_child + Failed)"
        );
    }

    /// FIX-TZ §1.1 (B): без флага `detach_child` sidecar удаляется при выходе —
    /// поведение обычного `light dev` не меняется.
    #[test]
    fn non_detach_child_removes_sidecar_on_failure() {
        let dir = tempfile::tempdir().expect("tempdir");
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let mut instance = DevInstance::acquire(dir.path(), port, None).expect("acquire");
        // `detach_child` = false (env `LIGHT_DEV_DETACH_CHILD` не установлен).
        instance
            .apply_event(DevEvent::BuildStarted)
            .expect("build started");
        instance
            .apply_event(DevEvent::BuildFailed)
            .expect("build failed");
        drop(instance);
        assert!(
            !dir.path().join(".light").join("dev-instance.json").exists(),
            "sidecar должен быть удалён (без detach_child)"
        );
    }

    /// ТЗ 0.25.0 S2.4: `live_sidecar` — sidecar с занятым lock живой, со
    /// свободным lock/без lock — протухший (`None`), без sidecar — `None`.
    #[test]
    fn live_sidecar_checks_lock() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(live_sidecar(dir.path()).is_none(), "пустой каталог → None");
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        std::fs::create_dir_all(dir.path().join(".light")).expect("create .light");
        let sidecar = Sidecar {
            schema: SIDECAR_SCHEMA,
            supervisor_pid: 4242,
            app_pid: Some(5454),
            devtools_port: port,
            web_port: None,
            ready: true,
            phase: DevPhase::Ready,
            build_status: BuildStatus::Succeeded,
            session_id: None,
            workspace_root: None,
            package_root: None,
            binary: None,
            started_at: "2026-12-05T12:00:00Z".to_owned(),
        };
        write_sidecar(
            &dir.path().join(".light").join("dev-instance.json"),
            &sidecar,
        )
        .expect("write sidecar");
        assert!(
            live_sidecar(dir.path()).is_none(),
            "sidecar без lock-файла → None"
        );
        let lock_path = dir.path().join(".light").join("dev.lock");
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&lock_path)
            .expect("open lock");
        // Lock свободен → протухший sidecar.
        assert!(live_sidecar(dir.path()).is_none(), "свободный lock → None");
        // Lock занят (как живым супервизором) → sidecar живой.
        lock.try_lock().expect("lock");
        assert_eq!(
            live_sidecar(dir.path()).expect("live"),
            sidecar,
            "занятый lock → Some(sidecar)"
        );
        lock.unlock().expect("unlock");
        assert!(live_sidecar(dir.path()).is_none(), "после unlock → None");
    }

    /// FIX-TZ §1.1 (B): даже с флагом `detach_child`, выход в `Ready` удаляет
    /// sidecar (нормальный последующий выход готового экземпляра).
    #[test]
    fn detach_child_removes_sidecar_on_ready() {
        let dir = tempfile::tempdir().expect("tempdir");
        // Ephemeral port race: after dropping the probe listener, another
        // process may claim the port before acquire's check. Retry with a
        // fresh ephemeral port on ForeignPort only (production semantics
        // unchanged); assertions below stay intact.
        let mut instance = None;
        for _ in 0..10 {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
            let port = listener.local_addr().unwrap().port();
            drop(listener);
            match DevInstance::acquire(dir.path(), port, None) {
                Ok(inst) => {
                    instance = Some(inst);
                    break;
                }
                Err(InstanceError::ForeignPort { .. }) => continue,
                Err(e) => panic!("acquire: {e:?}"),
            }
        }
        let mut instance = instance.expect("acquire after retries");
        instance.set_detach_child(true);
        // Starting → Building → (Succeeded) → StartingApp → Ready.
        instance
            .apply_event(DevEvent::BuildStarted)
            .expect("build started");
        instance
            .apply_event(DevEvent::BuildSucceeded)
            .expect("build succeeded");
        instance
            .apply_event(DevEvent::AppSpawned(1234))
            .expect("app spawned");
        instance.apply_event(DevEvent::AppReady).expect("app ready");
        drop(instance);
        assert!(
            !dir.path().join(".light").join("dev-instance.json").exists(),
            "sidecar должен быть удалён (detach_child + Ready)"
        );
    }
}
