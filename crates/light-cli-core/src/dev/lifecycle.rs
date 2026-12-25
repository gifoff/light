//! ТЗ 0.25.0 S1.5/S1.6: чистая машина состояний жизненного цикла `light dev`.
//!
//! [`DevState`] — фаза и статус сборки, материализованные в sidecar
//! (единственный источник фактов для родителя `--detach` и `--stop`).
//! [`transition`] — чистая таблица переходов (покрыта юнит-тестами).
//! [`DetachTracker`] — по снимку sidecar + выхожу дочернего процесса +
//! дедлайну возвращает [`DetachDecision`]; используется в `run_detached`
//! вместо ad-hoc цикла `if supervisor_pid == pid && ready`.
//!
//! Это «State»-паттерн на `enum` (закрытый набор событий, горячий путь без
//! боксинга): новый вариант поведения добавляется в таблицу переходов, а не
//! в `match` в трёх местах.

use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::dev::instance::Sidecar;

/// Фаза жизненного цикла `light dev`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DevPhase {
    /// Ничего ещё не начато.
    #[default]
    Starting,
    /// Warm-up / фоновая сборка идёт.
    Building,
    /// Приложение запущено, ждём DevTools handshake.
    StartingApp,
    /// Приложение готово (сборка ок + handshake получен).
    Ready,
    /// Остановка (best-effort).
    Stopping,
    /// Терминальный провал.
    Failed,
}

/// Статус сборки.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BuildStatus {
    /// Сборка не начиналась.
    #[default]
    Pending,
    /// Сборка идёт.
    Running,
    /// Сборка завершилась успешно.
    Succeeded,
    /// Сборка завершилась с ошибкой.
    Failed,
}

/// Событие жизненного цикла.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DevEvent {
    /// Запущена сборка (warm-up или фоновая пересборка).
    BuildStarted,
    /// Сборка завершилась успешно.
    BuildSucceeded,
    /// Сборка завершилась с ошибкой.
    BuildFailed,
    /// Приложение запущено с pid.
    AppSpawned(u32),
    /// Handshake DevTools получен (app ready).
    AppReady,
    /// Handshake не получен (тайм-аут / ранний выход приложения).
    HandshakeFailed,
    /// Приложение не удалось запустить (сборка успешна, child spawn упал).
    ///
    /// ТЗ 0.25.0 S1.5 (FIX-TZ §1.3): переводит фазу в `Failed` **без** смены
    /// `build_status` (оно остаётся `Succeeded`) — иначе `DetachTracker`
    /// классифицировал бы провал приложения как `build_failed`.
    AppSpawnFailed,
    /// Экземпляр останавливается.
    Stopping,
}

/// Состояние жизненного цикла (`phase` + `build_status` + `ready` + `app_pid`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevState {
    /// Фаза жизненного цикла.
    pub phase: DevPhase,
    /// Статус сборки.
    pub build_status: BuildStatus,
    /// Готов ли экземпляр (истина только в [`DevPhase::Ready`]).
    pub ready: bool,
    /// PID приложения (или `None`, пока оно не запущено / после выхода).
    pub app_pid: Option<u32>,
}

impl DevState {
    /// Начальное состояние: ничего не начато.
    pub fn initial() -> Self {
        Self {
            phase: DevPhase::Starting,
            build_status: BuildStatus::Pending,
            ready: false,
            app_pid: None,
        }
    }
}

/// Чистая таблица переходов жизненного цикла.
///
/// Недопустимые события возвращают состояние без изменений (побайтно
/// равное). Каждый вариант поведения добавляется в таблицу — а не в
/// `match` в других местах (паттерн State на `enum`).
///
/// ТЗ 0.25.0 S1.5 (FIX-TZ §1.4): строгая таблица по ТЗ §3.1:
/// * `BuildStarted` — только из `Starting` (→ `Building` + `Running`) и из
///   `Ready` (→ `Ready` + `Running`, фоновая пересборка);
/// * `BuildSucceeded` — только из `Building` (→ `Building` + `Succeeded`) и из
///   `Ready` (→ `Ready` + `Succeeded`);
/// * `BuildFailed` — только из `Building` (→ `Failed` + `Failed`) и из `Ready`
///   (→ `Ready` + `Failed`, старый app жив);
/// * `AppSpawned(pid)` — только из `Building`/`StartingApp` (→ `StartingApp`,
///   `app_pid = Some(pid)`, `build_status` не меняется);
/// * `AppReady` — только из `StartingApp` (→ `Ready`, `ready = true`);
/// * `HandshakeFailed` — только из `StartingApp` (→ `Failed`, `ready = false`);
/// * `AppSpawnFailed` — только из `Building` (→ `Failed`, `ready = false`,
///   `build_status` не меняется);
/// * `Stopping` — из любой фазы (→ `Stopping`, `ready = false`).
///
/// Инварианты:
/// * `ready` — `true` только в `Ready`;
/// * `Failed` — никогда `ready`;
/// * `app_pid` сохраняется после spawn и сбрасывается явным вызовом.
pub fn transition(state: DevState, event: DevEvent) -> DevState {
    let mut s = state;
    match event {
        DevEvent::BuildStarted => {
            if s.phase == DevPhase::Starting {
                s.phase = DevPhase::Building;
                s.build_status = BuildStatus::Running;
            } else if s.phase == DevPhase::Ready {
                // Фоновая пересборка: старый app жив, фаза остаётся `Ready`.
                s.build_status = BuildStatus::Running;
            }
        }
        DevEvent::BuildSucceeded => {
            if s.phase == DevPhase::Building || s.phase == DevPhase::Ready {
                s.build_status = BuildStatus::Succeeded;
            }
        }
        DevEvent::BuildFailed => {
            if s.phase == DevPhase::Building {
                s.phase = DevPhase::Failed;
                s.build_status = BuildStatus::Failed;
            } else if s.phase == DevPhase::Ready {
                // Пересборка упала: старый app жив, готовность не снимаем.
                s.build_status = BuildStatus::Failed;
            }
        }
        DevEvent::AppSpawned(pid) => {
            if s.phase == DevPhase::Building || s.phase == DevPhase::StartingApp {
                s.phase = DevPhase::StartingApp;
                s.app_pid = Some(pid);
            }
        }
        DevEvent::AppReady => {
            if s.phase == DevPhase::StartingApp {
                s.phase = DevPhase::Ready;
                s.ready = true;
            }
        }
        DevEvent::HandshakeFailed => {
            if s.phase == DevPhase::StartingApp {
                s.phase = DevPhase::Failed;
                s.ready = false;
            }
        }
        DevEvent::AppSpawnFailed => {
            if s.phase == DevPhase::Building {
                s.phase = DevPhase::Failed;
                s.ready = false;
            }
        }
        DevEvent::Stopping => {
            s.phase = DevPhase::Stopping;
            s.ready = false;
        }
    }
    s
}

/// Причина провала `light dev --detach`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetachFailure {
    /// Сборка упала.
    BuildFailed,
    /// Сборка успешна, но приложение не готово / упало.
    AppFailed,
    /// Тайм-аут ожидания готовности.
    Timeout,
    /// Дочерний процесс завершился до готовности.
    ChildExited,
}

impl DetachFailure {
    /// Строка для JSON-поля `error`.
    pub fn as_str(&self) -> &'static str {
        match self {
            DetachFailure::BuildFailed => "build_failed",
            DetachFailure::AppFailed => "app_failed",
            DetachFailure::Timeout => "timeout",
            DetachFailure::ChildExited => "child_exited",
        }
    }
}

/// Информация об успешно запущенном экземпляре.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetachInfo {
    /// PID супервизора (`light dev`).
    pub supervisor_pid: u32,
    /// PID приложения (или `None`).
    pub app_pid: Option<u32>,
    /// Порт TCP DevTools.
    pub devtools_port: u16,
    /// Порт Web UI (или `None` при `--no-web`).
    pub web_port: Option<u16>,
    /// Фаза жизненного цикла.
    pub phase: DevPhase,
    /// Статус сборки.
    pub build_status: BuildStatus,
}

/// Решение по состоянию `light dev --detach` по одному снимку.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetachDecision {
    /// Готовность не определена; продолжить ожидание.
    Pending,
    /// Экземпляр готов.
    Ready(DetachInfo),
    /// Экземпляр упал / тайм-аут.
    Failed(DetachFailure),
}

/// Определяет готовность `light dev --detach` по снимкам sidecar и выхожу
/// дочернего процесса.
///
/// Чистая: сам диск не читает — снимок sidecar и результат `try_wait` передаёт
/// вызователь. Последний виденный снимок кэшируется в [`Self::last`], чтобы
/// не потерять факт `build_status`/`phase`, если `Drop` дочернего удалил
/// sidecar до следующего опроса.
#[derive(Debug)]
pub struct DetachTracker {
    child_pid: u32,
    deadline: Instant,
    last: Option<Sidecar>,
}

impl DetachTracker {
    /// Создаёт трекер для ожидания готовности дочернего процесса с PID
    /// `child_pid` и дедлайном `deadline`.
    pub fn new(child_pid: u32, deadline: Instant) -> Self {
        Self {
            child_pid,
            deadline,
            last: None,
        }
    }

    /// Последний увиденный снимок sidecar (или `None`, если не было).
    ///
    /// Используется для формирования JSON провала, когда sidecar уже удалён
    /// `Drop` дочернего процесса и свежий снимок недоступен.
    pub fn last(&self) -> Option<&Sidecar> {
        self.last.as_ref()
    }

    /// Один шаг опроса.
    ///
    /// `sidecar` — текущий снимок (может быть `None`, если sidecar уже удалён
    /// `Drop`); `child_exit` — результат `try_wait` (`Some(status)`, если
    /// дочерний завершился).
    pub fn poll(
        &mut self,
        sidecar: Option<Sidecar>,
        child_exit: Option<std::process::ExitStatus>,
    ) -> DetachDecision {
        if let Some(sc) = sidecar {
            self.last = Some(sc);
        }

        // Успех: наш супервизор, готов, есть app_pid. Проверяем ДО выхожу
        // ребёнка, чтобы «успех, увиденный до try_wait» считался успехом.
        if let Some(sc) = &self.last {
            if sc.supervisor_pid == self.child_pid
                && sc.phase == DevPhase::Ready
                && sc.ready
                && sc.app_pid.is_some()
            {
                return DetachDecision::Ready(DetachInfo {
                    supervisor_pid: sc.supervisor_pid,
                    app_pid: sc.app_pid,
                    devtools_port: sc.devtools_port,
                    web_port: sc.web_port,
                    phase: sc.phase,
                    build_status: sc.build_status,
                });
            }
            // Провал: наш супервизор в состоянии Failed.
            if sc.supervisor_pid == self.child_pid && sc.phase == DevPhase::Failed {
                return DetachDecision::Failed(Self::classify_failure(sc));
            }
        }

        // Дочерний завершился без успеха.
        if let Some(_status) = child_exit {
            if let Some(sc) = &self.last
                && sc.supervisor_pid == self.child_pid
                && sc.build_status == BuildStatus::Failed
            {
                return DetachDecision::Failed(DetachFailure::BuildFailed);
            }
            return DetachDecision::Failed(DetachFailure::ChildExited);
        }

        // Тайм-аут ожидания готовности.
        if Instant::now() >= self.deadline {
            return DetachDecision::Failed(DetachFailure::Timeout);
        }

        DetachDecision::Pending
    }

    /// Классификация провала по снимку: провал сборки vs. провал приложения.
    fn classify_failure(sc: &Sidecar) -> DetachFailure {
        if sc.build_status == BuildStatus::Failed {
            DetachFailure::BuildFailed
        } else {
            DetachFailure::AppFailed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::ExitStatus;
    // `ExitStatus::from_raw` lives behind a platform-specific trait.
    #[cfg(unix)]
    use std::os::unix::process::ExitStatusExt;
    #[cfg(windows)]
    use std::os::windows::process::ExitStatusExt;

    /// Собирает тестовый sidecar.
    fn sidecar(
        phase: DevPhase,
        build_status: BuildStatus,
        ready: bool,
        app_pid: Option<u32>,
    ) -> Sidecar {
        Sidecar {
            schema: 1,
            supervisor_pid: 1234,
            app_pid,
            devtools_port: 9229,
            web_port: Some(9228),
            ready,
            workspace_root: Some(std::path::PathBuf::from("/ws")),
            package_root: Some(std::path::PathBuf::from("/pkg")),
            binary: None,
            started_at: "2026-12-05T12:00:00Z".to_owned(),
            phase,
            build_status,
            session_id: None,
        }
    }

    // ===================== transition =====================

    /// Начальное состояние: `Starting`/`Pending`, не готов, без app_pid.
    #[test]
    fn initial_state() {
        let s = DevState::initial();
        assert_eq!(s.phase, DevPhase::Starting);
        assert_eq!(s.build_status, BuildStatus::Pending);
        assert!(!s.ready);
        assert!(s.app_pid.is_none());
    }

    /// BuildStarted из Starting → Building + Running.
    #[test]
    fn build_started_from_starting() {
        let s = transition(DevState::initial(), DevEvent::BuildStarted);
        assert_eq!(s.phase, DevPhase::Building);
        assert_eq!(s.build_status, BuildStatus::Running);
        assert!(!s.ready);
        assert!(s.app_pid.is_none());
    }

    /// BuildStarted из Ready (фоновая пересборка) → Ready + Running.
    #[test]
    fn build_started_from_ready() {
        let s = transition(
            DevState {
                phase: DevPhase::Ready,
                build_status: BuildStatus::Succeeded,
                ready: true,
                app_pid: Some(5678),
            },
            DevEvent::BuildStarted,
        );
        assert_eq!(s.phase, DevPhase::Ready);
        assert_eq!(s.build_status, BuildStatus::Running);
        assert!(s.ready);
        assert_eq!(s.app_pid, Some(5678));
    }

    /// BuildSucceeded из Building → build_status Succeeded, фаза Building.
    #[test]
    fn build_succeeded_from_building() {
        let s = transition(
            DevState {
                phase: DevPhase::Building,
                build_status: BuildStatus::Running,
                ready: false,
                app_pid: None,
            },
            DevEvent::BuildSucceeded,
        );
        assert_eq!(s.phase, DevPhase::Building);
        assert_eq!(s.build_status, BuildStatus::Succeeded);
        assert!(!s.ready);
    }

    /// BuildSucceeded из Ready → Ready + Succeeded.
    #[test]
    fn build_succeeded_from_ready() {
        let s = transition(
            DevState {
                phase: DevPhase::Ready,
                build_status: BuildStatus::Running,
                ready: true,
                app_pid: Some(5678),
            },
            DevEvent::BuildSucceeded,
        );
        assert_eq!(s.phase, DevPhase::Ready);
        assert_eq!(s.build_status, BuildStatus::Succeeded);
        assert!(s.ready);
    }

    /// BuildFailed из Building → Failed + Failed.
    #[test]
    fn build_failed_from_building() {
        let s = transition(
            DevState {
                phase: DevPhase::Building,
                build_status: BuildStatus::Running,
                ready: false,
                app_pid: None,
            },
            DevEvent::BuildFailed,
        );
        assert_eq!(s.phase, DevPhase::Failed);
        assert_eq!(s.build_status, BuildStatus::Failed);
        assert!(!s.ready);
    }

    /// BuildFailed из Ready → Ready + Failed (старый app жив).
    #[test]
    fn build_failed_from_ready() {
        let s = transition(
            DevState {
                phase: DevPhase::Ready,
                build_status: BuildStatus::Succeeded,
                ready: true,
                app_pid: Some(5678),
            },
            DevEvent::BuildFailed,
        );
        assert_eq!(s.phase, DevPhase::Ready);
        assert_eq!(s.build_status, BuildStatus::Failed);
        assert!(s.ready);
        assert_eq!(s.app_pid, Some(5678));
    }

    /// AppSpawned из Building → StartingApp, app_pid=Some, build_status не меняется.
    #[test]
    fn app_spawned_from_building() {
        let s = transition(
            DevState {
                phase: DevPhase::Building,
                build_status: BuildStatus::Succeeded,
                ready: false,
                app_pid: None,
            },
            DevEvent::AppSpawned(5678),
        );
        assert_eq!(s.phase, DevPhase::StartingApp);
        assert_eq!(s.build_status, BuildStatus::Succeeded);
        assert_eq!(s.app_pid, Some(5678));
        assert!(!s.ready);
    }

    /// AppReady из StartingApp → Ready, ready = true.
    #[test]
    fn app_ready_from_starting_app() {
        let s = transition(
            DevState {
                phase: DevPhase::StartingApp,
                build_status: BuildStatus::Succeeded,
                ready: false,
                app_pid: Some(5678),
            },
            DevEvent::AppReady,
        );
        assert_eq!(s.phase, DevPhase::Ready);
        assert!(s.ready);
        assert_eq!(s.app_pid, Some(5678));
    }

    /// AppReady из другого состояния — не ломает инварианты (ready только в Ready).
    #[test]
    fn app_ready_from_non_starting_app_is_noop() {
        let s = transition(
            DevState {
                phase: DevPhase::Building,
                build_status: BuildStatus::Succeeded,
                ready: false,
                app_pid: None,
            },
            DevEvent::AppReady,
        );
        assert_eq!(s.phase, DevPhase::Building);
        assert!(!s.ready, "ready нельзя ставить вне Ready");
    }

    /// HandshakeFailed из StartingApp → Failed, ready = false.
    #[test]
    fn handshake_failed_from_starting_app() {
        let s = transition(
            DevState {
                phase: DevPhase::StartingApp,
                build_status: BuildStatus::Succeeded,
                ready: false,
                app_pid: Some(5678),
            },
            DevEvent::HandshakeFailed,
        );
        assert_eq!(s.phase, DevPhase::Failed);
        assert!(!s.ready);
        assert_eq!(s.app_pid, Some(5678));
    }

    /// Stopping из любой → Stopping, ready = false.
    #[test]
    fn stopping_from_any() {
        let s = transition(
            DevState {
                phase: DevPhase::Ready,
                build_status: BuildStatus::Succeeded,
                ready: true,
                app_pid: Some(5678),
            },
            DevEvent::Stopping,
        );
        assert_eq!(s.phase, DevPhase::Stopping);
        assert!(!s.ready);
        assert_eq!(s.app_pid, Some(5678));
    }

    /// Полная цепочка: Starting → Building → StartingApp → Ready.
    #[test]
    fn full_happy_path() {
        let s = DevState::initial();
        let s = transition(s, DevEvent::BuildStarted);
        let s = transition(s, DevEvent::BuildSucceeded);
        let s = transition(s, DevEvent::AppSpawned(5678));
        let s = transition(s, DevEvent::AppReady);
        assert_eq!(s.phase, DevPhase::Ready);
        assert_eq!(s.build_status, BuildStatus::Succeeded);
        assert!(s.ready);
        assert_eq!(s.app_pid, Some(5678));
    }

    // ===================== transition: недопустимые комбинации =====================

    /// BuildStarted из Building/StartingApp/Stopping/Failed — состояние не
    /// меняется (побайтно).
    #[test]
    fn build_started_from_invalid_phases_is_noop() {
        for phase in [
            DevPhase::Building,
            DevPhase::StartingApp,
            DevPhase::Stopping,
            DevPhase::Failed,
        ] {
            let s = DevState {
                phase,
                build_status: BuildStatus::Running,
                ready: false,
                app_pid: None,
            };
            assert_eq!(
                transition(s.clone(), DevEvent::BuildStarted),
                s,
                "BuildStarted из {phase:?} не должен менять состояние"
            );
        }
    }

    /// BuildSucceeded/BuildFailed из Starting/StartingApp/Stopping/Failed —
    /// состояние не меняется (побайтно).
    #[test]
    fn build_ended_from_invalid_phases_is_noop() {
        for phase in [
            DevPhase::Starting,
            DevPhase::StartingApp,
            DevPhase::Stopping,
            DevPhase::Failed,
        ] {
            for event in [DevEvent::BuildSucceeded, DevEvent::BuildFailed] {
                let s = DevState {
                    phase,
                    build_status: BuildStatus::Pending,
                    ready: false,
                    app_pid: None,
                };
                assert_eq!(
                    transition(s.clone(), event),
                    s,
                    "{:?} из {phase:?} не должен менять состояние",
                    event
                );
            }
        }
    }

    /// AppSpawned из Starting/Ready/Stopping/Failed — `app_pid` не пишется,
    /// состояние не меняется (побайтно).
    #[test]
    fn app_spawned_from_invalid_phases_is_noop() {
        for phase in [
            DevPhase::Starting,
            DevPhase::Ready,
            DevPhase::Stopping,
            DevPhase::Failed,
        ] {
            let s = DevState {
                phase,
                build_status: BuildStatus::Succeeded,
                ready: phase == DevPhase::Ready,
                app_pid: None,
            };
            assert_eq!(
                transition(s.clone(), DevEvent::AppSpawned(5678)),
                s,
                "AppSpawned из {phase:?} не должен менять состояние"
            );
        }
    }

    /// HandshakeFailed из Ready/Starting/Building/Stopping/Failed — состояние
    /// не меняется (в частности, из `Ready` не сбрасывается `ready`).
    #[test]
    fn handshake_failed_from_invalid_phases_is_noop() {
        for phase in [
            DevPhase::Ready,
            DevPhase::Starting,
            DevPhase::Building,
            DevPhase::Stopping,
            DevPhase::Failed,
        ] {
            let s = DevState {
                phase,
                build_status: BuildStatus::Succeeded,
                ready: phase == DevPhase::Ready,
                app_pid: Some(5678),
            };
            assert_eq!(
                transition(s.clone(), DevEvent::HandshakeFailed),
                s,
                "HandshakeFailed из {phase:?} не должен менять состояние"
            );
        }
    }

    /// AppReady из Starting/Building/Ready/Stopping/Failed — состояние не
    /// меняется (побайтно).
    #[test]
    fn app_ready_from_invalid_phases_is_noop() {
        for phase in [
            DevPhase::Starting,
            DevPhase::Building,
            DevPhase::Ready,
            DevPhase::Stopping,
            DevPhase::Failed,
        ] {
            let s = DevState {
                phase,
                build_status: BuildStatus::Succeeded,
                ready: phase == DevPhase::Ready,
                app_pid: Some(5678),
            };
            assert_eq!(
                transition(s.clone(), DevEvent::AppReady),
                s,
                "AppReady из {phase:?} не должен менять состояние"
            );
        }
    }

    /// AppSpawnFailed из Building (build_status Succeeded) → Failed,
    /// ready = false, build_status **не меняется**.
    #[test]
    fn app_spawn_failed_from_building() {
        let s = DevState {
            phase: DevPhase::Building,
            build_status: BuildStatus::Succeeded,
            ready: false,
            app_pid: None,
        };
        let s = transition(s, DevEvent::AppSpawnFailed);
        assert_eq!(s.phase, DevPhase::Failed);
        assert_eq!(
            s.build_status,
            BuildStatus::Succeeded,
            "build_status не меняется при AppSpawnFailed"
        );
        assert!(!s.ready);
        assert!(s.app_pid.is_none());
    }

    /// AppSpawnFailed из Starting/StartingApp/Ready/Stopping/Failed — состояние
    /// не меняется (побайтно).
    #[test]
    fn app_spawn_failed_from_invalid_phases_is_noop() {
        for phase in [
            DevPhase::Starting,
            DevPhase::StartingApp,
            DevPhase::Ready,
            DevPhase::Stopping,
            DevPhase::Failed,
        ] {
            let s = DevState {
                phase,
                build_status: BuildStatus::Succeeded,
                ready: phase == DevPhase::Ready,
                app_pid: Some(5678),
            };
            assert_eq!(
                transition(s.clone(), DevEvent::AppSpawnFailed),
                s,
                "AppSpawnFailed из {phase:?} не должен менять состояние"
            );
        }
    }

    /// Инварианты: `ready == true` только при `phase == Ready`; `Failed`
    /// никогда не `ready`; для всех достижимых состояний и событий.
    #[test]
    fn invariants_ready_and_failed() {
        // Только достижимые состояния (все удовлетворяют ready == (phase == Ready)).
        let states = [
            DevState::initial(),
            DevState {
                phase: DevPhase::Building,
                build_status: BuildStatus::Running,
                ready: false,
                app_pid: None,
            },
            DevState {
                phase: DevPhase::Building,
                build_status: BuildStatus::Succeeded,
                ready: false,
                app_pid: None,
            },
            DevState {
                phase: DevPhase::StartingApp,
                build_status: BuildStatus::Succeeded,
                ready: false,
                app_pid: Some(5678),
            },
            DevState {
                phase: DevPhase::Ready,
                build_status: BuildStatus::Running,
                ready: true,
                app_pid: Some(5678),
            },
            DevState {
                phase: DevPhase::Ready,
                build_status: BuildStatus::Succeeded,
                ready: true,
                app_pid: Some(5678),
            },
            DevState {
                phase: DevPhase::Ready,
                build_status: BuildStatus::Failed,
                ready: true,
                app_pid: Some(5678),
            },
            DevState {
                phase: DevPhase::Stopping,
                build_status: BuildStatus::Succeeded,
                ready: false,
                app_pid: Some(5678),
            },
            DevState {
                phase: DevPhase::Failed,
                build_status: BuildStatus::Failed,
                ready: false,
                app_pid: None,
            },
            DevState {
                phase: DevPhase::Failed,
                build_status: BuildStatus::Succeeded,
                ready: false,
                app_pid: None,
            },
        ];
        let events = [
            DevEvent::BuildStarted,
            DevEvent::BuildSucceeded,
            DevEvent::BuildFailed,
            DevEvent::AppSpawned(5678),
            DevEvent::AppReady,
            DevEvent::HandshakeFailed,
            DevEvent::AppSpawnFailed,
            DevEvent::Stopping,
        ];
        for s in &states {
            for e in events {
                let next = transition(s.clone(), e);
                assert!(
                    next.ready == (next.phase == DevPhase::Ready),
                    "ready == true только при phase == Ready \
                     (из {s:?} по {e:?}) → {next:?}"
                );
                assert!(
                    next.phase != DevPhase::Failed || !next.ready,
                    "Failed никогда не ready (из {s:?} по {e:?}) → {next:?}"
                );
            }
        }
    }

    // ===================== DetachTracker =====================

    /// Успех только при supervisor_pid == child_pid && Ready && ready && app_pid.
    #[test]
    fn tracker_success() {
        let mut t = DetachTracker::new(
            1234,
            std::time::Instant::now() + std::time::Duration::from_secs(30),
        );
        let sc = sidecar(DevPhase::Ready, BuildStatus::Succeeded, true, Some(5678));
        let d = t.poll(Some(sc), None);
        assert_eq!(
            d,
            DetachDecision::Ready(DetachInfo {
                supervisor_pid: 1234,
                app_pid: Some(5678),
                devtools_port: 9229,
                web_port: Some(9228),
                phase: DevPhase::Ready,
                build_status: BuildStatus::Succeeded,
            })
        );
    }

    /// Снимок от другого supervisor_pid не даёт успех.
    #[test]
    fn tracker_other_supervisor_is_pending() {
        let mut t = DetachTracker::new(
            1234,
            std::time::Instant::now() + std::time::Duration::from_secs(30),
        );
        let mut sc = sidecar(DevPhase::Ready, BuildStatus::Succeeded, true, Some(5678));
        sc.supervisor_pid = 9999;
        let d = t.poll(Some(sc), None);
        assert_eq!(d, DetachDecision::Pending);
    }

    /// Провал при phase == Failed (build_status failed) → BuildFailed.
    #[test]
    fn tracker_failed_build() {
        let mut t = DetachTracker::new(
            1234,
            std::time::Instant::now() + std::time::Duration::from_secs(30),
        );
        let sc = sidecar(DevPhase::Failed, BuildStatus::Failed, false, None);
        let d = t.poll(Some(sc), None);
        assert_eq!(d, DetachDecision::Failed(DetachFailure::BuildFailed));
    }

    /// Провал при phase == Failed (build ok, но app не готов) → AppFailed.
    #[test]
    fn tracker_failed_app() {
        let mut t = DetachTracker::new(
            1234,
            std::time::Instant::now() + std::time::Duration::from_secs(30),
        );
        let sc = sidecar(DevPhase::Failed, BuildStatus::Succeeded, false, Some(5678));
        let d = t.poll(Some(sc), None);
        assert_eq!(d, DetachDecision::Failed(DetachFailure::AppFailed));
    }

    /// Снимок после `AppSpawnFailed` (phase Failed, build_status Succeeded) →
    /// AppFailed, а не BuildFailed (FIX-TZ §1.3).
    #[test]
    fn tracker_failed_app_spawn() {
        let mut t = DetachTracker::new(
            1234,
            std::time::Instant::now() + std::time::Duration::from_secs(30),
        );
        let sc = sidecar(DevPhase::Failed, BuildStatus::Succeeded, false, None);
        let d = t.poll(Some(sc), None);
        assert_eq!(d, DetachDecision::Failed(DetachFailure::AppFailed));
    }

    /// Ранний выход дочернего без sidecar → ChildExited.
    #[test]
    fn tracker_child_exited() {
        let mut t = DetachTracker::new(
            1234,
            std::time::Instant::now() + std::time::Duration::from_secs(30),
        );
        let status = ExitStatus::from_raw(1);
        let d = t.poll(None, Some(status));
        assert_eq!(d, DetachDecision::Failed(DetachFailure::ChildExited));
    }

    /// Ранний выход дочернего + снимок с build_status failed → BuildFailed.
    #[test]
    fn tracker_child_exited_with_build_failed_snapshot() {
        let mut t = DetachTracker::new(
            1234,
            std::time::Instant::now() + std::time::Duration::from_secs(30),
        );
        let sc = sidecar(DevPhase::Building, BuildStatus::Failed, false, None);
        let status = ExitStatus::from_raw(1);
        let d = t.poll(Some(sc), Some(status));
        assert_eq!(d, DetachDecision::Failed(DetachFailure::BuildFailed));
    }

    /// Тайм-аут → Timeout.
    #[test]
    fn tracker_timeout() {
        // Дедлайн в прошлом.
        let mut t = DetachTracker::new(
            1234,
            std::time::Instant::now() - std::time::Duration::from_secs(1),
        );
        let d = t.poll(None, None);
        assert_eq!(d, DetachDecision::Failed(DetachFailure::Timeout));
    }

    /// Успех, увиденный до try_wait: sidecar готов + child_exit → всё равно Ready.
    #[test]
    fn tracker_success_seen_before_child_exit() {
        let mut t = DetachTracker::new(
            1234,
            std::time::Instant::now() + std::time::Duration::from_secs(30),
        );
        let sc = sidecar(DevPhase::Ready, BuildStatus::Succeeded, true, Some(5678));
        let status = ExitStatus::from_raw(0);
        let d = t.poll(Some(sc), Some(status));
        assert!(
            matches!(d, DetachDecision::Ready(_)),
            "успех виден до try_wait"
        );
    }
}
