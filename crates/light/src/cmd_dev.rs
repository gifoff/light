//! Подкоманда `light dev`: горячая перезагрузка приложения Light.
//!
//! Запускает приложение (`cargo run -p <пакет> --features dev-mode`) и
//! перезапускает его при изменении исходников, сохраняя состояние через
//! DevTools (см. [`light_fw_cli_core::dev`]).

use std::io::IsTerminal;
use std::path::Path;

use light_fw_cli_core::check::{
    AutoInstallMode, InteractionDecision, InteractionPolicy, PromptAnswer, build_check_report,
    decide_interaction, ensure_components_present_with_policy, env_noninteractive,
};
use light_fw_cli_core::dev::{
    BuildStatus, DEFAULT_READY_TIMEOUT, DEVTOOLS_PORT, DetachDecision, DetachFailure,
    DetachTracker, DevInstance, StopOutcome, instance::Sidecar, parse_dev_command,
    run_with_instance,
};
use light_fw_devtools_web::{config, server};

use crate::interaction;

/// Аргументы подкоманды `dev`.
///
/// Первый свободный аргумент (не начинающийся с `-`) — имя пакета; `--verbose`
/// включает подробные логи; всё остальное передаётся в `cargo run` как есть
/// (например, `--release`).
#[derive(clap::Args, Debug)]
pub struct DevArgs {
    /// Пакет воркспейса, который запускается.
    ///
    /// Если не указан, `cargo run` запустит пакет по умолчанию (из текущего
    /// каталога).
    pub package: Option<String>,
    /// Включить подробные логи (debounce, hash-dedup, notify events).
    #[arg(long, default_value_t = false)]
    pub verbose: bool,
    /// Полный сброс кэша dev-сборки перед стартом (hot-build, hot-run, state
    /// и артефакты deps текущего пакета). Смысл — при смене версии фреймворка,
    /// когда auto-invalidation уже не помогает (например, переезд между ветками
    /// или ручная замена исходников light-fw-core).
    #[arg(long, default_value_t = false)]
    pub clean: bool,
    /// Сохранять state.json между ВСЕМИ запусками (в т.ч. cold start).
    /// Эквивалент LIGHT_PRESERVE_STATE=1. По умолчанию false.
    #[arg(long, default_value_t = false)]
    pub preserve_state: bool,
    /// ТЗ 0.16.0: режим агента — автоматически создавать session recorder,
    /// логировать все DevTools-команды и генерировать summary.md при выходе.
    #[arg(long, default_value_t = false)]
    pub agent: bool,
    /// Установить недостающие компоненты автоматически, не спрашивая.
    #[arg(long, conflicts_with = "no")]
    pub yes: bool,
    /// Не устанавливать недостающие компоненты автоматически: показать список
    /// и инструкции `light add`. Альтернативное имя: `--no-auto-install`.
    #[arg(long, alias = "no-auto-install", conflicts_with = "yes")]
    pub no: bool,
    /// ТЗ 0.18.0: не запускать web UI DevTools (по умолчанию включён).
    #[arg(long, default_value_t = false)]
    pub no_web: bool,
    /// ТЗ 0.18.0: порт web UI DevTools (по умолчанию 9228; при указании
    /// web-сервер включается даже если в конфиге `enabled: false`).
    #[arg(long)]
    pub web_port: Option<u16>,
    /// ТЗ 0.25.0 S1.6: тайм-аут ожидания готовности приложения/сборки, сек
    /// (по умолчанию 120). Не передаётся в cargo.
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..=3600))]
    pub timeout: Option<u64>,
    /// ТЗ 0.21.0: фоновый запуск — CLI спавнит полный процесс `light dev`
    /// (супервизор + приложение + web UI) через `std::process::Command`,
    /// печатает его PID и порты DevTools в stdout и сразу возвращает управление
    /// терминалу (exit 0). AI-агентам больше не нужен PowerShell/Start-Process.
    /// Остановка: `light dev --stop` (также работает `light devtools session
    /// stop` или `taskkill /PID <pid>` на Windows).
    #[arg(long, default_value_t = false)]
    pub detach: bool,
    /// Остановить запущенный экземпляр light dev в текущем проекте и выйти.
    #[arg(long, default_value_t = false)]
    pub stop: bool,
    /// Дополнительные флаги cargo (включая `--`, если нужно передать аргументы
    /// самому приложению). Пример: `--release`.
    #[arg(trailing_var_arg = true)]
    pub extra_cargo_args: Vec<String>,
}

/// Точка входа подкоманды `light dev`.
pub fn run(args: DevArgs) -> anyhow::Result<i32> {
    let project_root = Path::new(".").to_path_buf();
    // ТЗ PHASE3-04: `--stop` — останавливаем запущенный экземпляр `light dev`
    // в текущем проекте и выходим. Проверяем ДО auto-check, чтобы не ставить
    // компоненты, если задача — просто остановить.
    if args.stop {
        return stop_dev(&project_root);
    }
    // Автоматическая проверка компонентов перед запуском (C2: явная политика).
    if project_root.join("Cargo.toml").exists() {
        let mut install_fn = |name: &str| -> light_fw_cli_core::Result<()> {
            // ТЗ 0.17.2: автоподгрузка явно уважает дефолтные фичи `light-fw`
            // (не отключает их); опция прописана в обоих вызовах.
            // `no_verify: true` — автоустановка из `light dev` **не** запускает
            // отдельный `cargo check` (регрессия 0.20.2: бесконечный `cargo check`
            // без таймаута «замораживал» `light dev` в non-TTY/CI). Корректность
            // добавленной зависимости тут же проверяет сама последующая сборка
            // приложения — `run_dev` сразу делает `cargo run --features dev-mode`.
            let opts = light_fw_cli_core::add::AddOptions {
                default_features: true,
                no_verify: true,
                ..Default::default()
            };
            let plan = light_fw_cli_core::add::plan_add(&project_root, name, &opts)?;
            let _ = light_fw_cli_core::add::apply_add(
                &project_root,
                &light_fw_cli_core::process::SystemRunner,
                &plan,
                &opts,
            )?;
            Ok(())
        };
        // Политика (C2): явные флаги `--yes`/`--no`, TTY, `LIGHT_NONINTERACTIVE`,
        // `--agent`.
        let mode = if args.yes {
            AutoInstallMode::Yes
        } else if args.no {
            AutoInstallMode::No
        } else {
            AutoInstallMode::Ask
        };
        let policy = InteractionPolicy {
            mode,
            stdin_is_tty: std::io::stdin().is_terminal(),
            env_noninteractive: env_noninteractive(
                std::env::var("LIGHT_NONINTERACTIVE").ok().as_deref(),
            ),
            agent: args.agent,
            prompt_timeout: std::time::Duration::from_secs(30),
        };
        let ready = ensure_components_present_with_policy(
            &project_root,
            &mut install_fn,
            &policy,
            &mut |names, timeout| interaction::prompt_install(names, timeout),
        )?;
        if !ready {
            return Ok(1);
        }

        // Этап 6 Plugin API: авто-детект кастомных тегов (`<datepicker />` и
        // прочие «неизвестные стандартному HTML» теги из шаблонов проекта).
        // `ensure_components_present_with_policy` выше смотрит ТОЛЬКО
        // standard-component зависимости; здесь — теги, которые должен
        // предоставлять плагин.
        //
        //   * `available` (тег в bundled/remote реестре, плагин не установлен)
        //     → C2-политика: `--yes` ставит все; TTY — единый вопрос с тайм-аутом
        //     (N/тайм-аут → warn и продолжить, сборка может упасть); `--no` или
        //     неинтерактивный режим → список + инструкции и exit 1;
        //   * `unknown` (тега нет ни в ядре, ни в реестре) → error +
        //     подсказка `light search <tag>` и выход с кодом 1.
        //
        let check_report = match build_check_report(&project_root) {
            Ok(report) => report,
            Err(e) => {
                eprintln!("light dev: не удалось построить отчёт `light check`: {e}");
                return Ok(1);
            }
        };
        if !check_report.available.is_empty() || !check_report.unknown.is_empty() {
            eprintln!("\n🔍 Light: обнаружены кастомные теги в шаблонах проекта:\n");
            for a in &check_report.available {
                eprintln!(
                    "   🟡 <{}> — доступно (не установлено): {}",
                    a.tag, a.requirement
                );
            }
            for t in &check_report.unknown {
                eprintln!(
                    "   🔴 <{t}> — неизвестно (нет ни в ядре (light-fw-core), ни в реестре Light"
                );
            }
        }
        // C2: единая политика автоустановки для кастомных тегов.
        //   * `InstallNow` (`--yes`) → устанавливаем все сразу;
        //   * `Prompt` (TTY) → единый агрегированный вопрос с тайм-аутом;
        //     да → устанавливаем все; нет/тайм-аут → предупреждаем и продолжаем
        //     (сборка может не пройти, это на совести пользователя);
        //   * `ManualOnly` (`--no` или неинтерактивный режим) → ничего не
        //     устанавливаем, показываем список и инструкции `light add`,
        //     выходим с кодом 1 (stdin не читается).
        if !check_report.available.is_empty() {
            let decision = decide_interaction(&policy);
            let install_all = match decision {
                InteractionDecision::InstallNow => true,
                InteractionDecision::Prompt { timeout } => {
                    let names: Vec<String> = check_report
                        .available
                        .iter()
                        .map(|a| a.crate_name.clone())
                        .collect();
                    let answer = interaction::prompt_install(&names, timeout);
                    match answer {
                        PromptAnswer::Yes => true,
                        PromptAnswer::No | PromptAnswer::Timeout | PromptAnswer::Eof => false,
                    }
                }
                InteractionDecision::ManualOnly { .. } => {
                    for a in &check_report.available {
                        eprintln!("   light add {}", a.crate_name);
                    }
                    eprintln!(
                        "Для автоматической установки добавьте флаг --yes (или установите вручную)."
                    );
                    return Ok(1);
                }
            };
            if install_all {
                for a in &check_report.available {
                    eprintln!("⏳ Устанавливаю {} …", a.crate_name);
                    if let Err(e) = (install_fn)(&a.crate_name) {
                        eprintln!(
                            "❌ Не удалось установить {}: {e}\n   Попробуйте вручную: light add {}",
                            a.crate_name, a.crate_name
                        );
                        return Ok(1);
                    }
                    eprintln!("✅ {} установлен", a.crate_name);
                }
            } else {
                for a in &check_report.available {
                    eprintln!(
                        "   ⚠️ Отказано. Сборка может не пройти, пока <{}> не подключён.",
                        a.tag
                    );
                }
            }
        }
        if !check_report.unknown.is_empty() {
            eprintln!();
            for t in &check_report.unknown {
                eprintln!(
                    "   ❌ <{t}> — неизвестный тег. Проверьте опечатку или найдите плагин: `light search {t}`"
                );
            }
            eprintln!();
            return Ok(1);
        }
    }

    // TЗ 0.21.0: `--detach` — фоновый запуск: респавним **себя** с теми же
    // аргументами (кроме самого `--detach`) как отдельный процесс, накрываем
    // stdout/stderr файлами-лечами (чтобы дочерний не перехватывал TTY),
    // печатаем PID и порты в stdout и возвращаем управление терминалу (exit 0).
    // Так агенту не нужен PowerShell/Start-Process/Win32 API, и весь
    // функционал (hot-reload, web UI, agent session, hot-restart) работает
    // без изменений — это ровно тот же бинарник, только спавнутый.
    // Важно: проверяем ДО перемещения полей `args` (иначе partial-move error).
    if args.detach {
        return run_detached(&args, &project_root);
    }

    let verbose = args.verbose;
    let mut raw: Vec<String> = Vec::new();
    if let Some(package) = &args.package {
        raw.push(package.clone());
    }
    if verbose {
        raw.push("--verbose".into());
    }
    if args.clean {
        raw.push("--clean".into());
    }
    if args.preserve_state {
        raw.push("--preserve-state".into());
    }
    if args.agent {
        raw.push("--agent".into());
    }
    if args.no_web {
        raw.push("--no-web".into());
    }
    if let Some(port) = args.web_port {
        raw.push(format!("--web-port={port}"));
    }
    if let Some(secs) = args.timeout {
        // ТЗ 0.25.0 S1.6: тайм-аут готовности — не в cargo, только в парсинге.
        raw.push(format!("--timeout={secs}"));
    }
    raw.extend(args.extra_cargo_args);

    // Повторно разбираем через чистую функцию `parse_dev_command`, чтобы
    // поведение CLI полностью соответствовало логике библиотеки (и чтобы
    // тесты могли покрывать именно её).
    let parsed = parse_dev_command(&raw);
    eprintln!(
        "⏳ Запуск (cargo run{} --features dev-mode {})",
        parsed
            .package
            .as_ref()
            .map(|p| format!(" -p {p}"))
            .unwrap_or_default(),
        parsed.extra_cargo_args.join(" "),
    );
    // ТЗ PHASE3-04: единственный экземпляр `light dev` на проект. Захватываем
    // lock + sidecar ДО Web UI: если предыдущий экземпляр есть — останавливаем
    // его; если порт DevTools занят чужим процессом — выходим с ошибкой
    // (порты не подбираются, чужое не убиваем).
    let cfg_json = std::fs::read_to_string("light.config.json").unwrap_or_default();
    let web_cfg = config::parse(&cfg_json);
    // ТЗ 0.18.0: приоритет: --no-web > --web-port (implies enabled) >
    // config `dev.devtools.web.enabled:false` > default (enabled, port 9228).
    let web_enabled = args.web_port.is_some() || web_cfg.enabled;
    let web_port: Option<u16> = if args.no_web || !web_enabled {
        None
    } else {
        Some(args.web_port.unwrap_or(web_cfg.port))
    };

    let mut instance = match DevInstance::acquire(&project_root, DEVTOOLS_PORT, web_port) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("light dev: {}", e);
            eprintln!("light dev: остановите предыдущий экземпляр: `light dev --stop`");
            return Ok(1);
        }
    };

    // ТЗ 0.18.0: web UI DevTools — запускаем ДО `run_dev()`, чтобы сервер был
    // готов, когда приложение откроет TCP 9229.
    // ТЗ PHASE3-04: ждём результат бинда (2 с) — порт фиксированный, без
    // fallback'а. Сервер запускаем всегда (кроме `--no-web`), даже если в
    // конфиге `enabled: false` — он сам сообщит `BindOutcome::Disabled`.
    let web = if !args.no_web {
        let opts = server::ServeOptions {
            config: light_fw_devtools_web::config::WebConfig {
                enabled: web_enabled,
                port: args.web_port.unwrap_or(web_cfg.port),
            },
            devtools_port: DEVTOOLS_PORT,
        };
        Some(server::serve(opts, args.web_port))
    } else {
        None
    };
    let web_port_effective = if let Some(w) = &web {
        match w.wait_bound(std::time::Duration::from_secs(2)) {
            Some(server::BindOutcome::Bound(p)) => Some(p),
            Some(server::BindOutcome::Disabled) => None,
            Some(server::BindOutcome::Failed(msg)) => {
                let p = args.web_port.unwrap_or(web_cfg.port);
                eprintln!("light dev: web UI порт {p} занят: {msg}");
                eprintln!("light dev: освободите порт, укажите --web-port <p> или --no-web");
                return Ok(1);
            }
            None => {
                eprintln!("light dev: web UI не стартовал за 2 с — продолжаю без Web UI");
                None
            }
        }
    } else {
        None
    };
    // ТЗ 0.25.0 S1.6: фиксируем только фактический web-порт в sidecar.
    // Готовность (`ready`) ставится только после DevTools handshake в
    // `run_with_instance` — ранее `mark_ready` здесь делал `--detach` честным.
    if let Err(e) = instance.set_web_port(web_port_effective) {
        eprintln!("light dev: не удалось записать web-порт в sidecar: {e}");
    }

    // Ядро CLI не тянет anyhow; здесь, в бинарном слое, переводим в anyhow.
    let code = match run_with_instance(&parsed, &mut instance) {
        Ok(code) => code,
        Err(e) => return Err(anyhow::anyhow!("{e}")),
    };

    // ТЗ 0.18.0: останавливаем web UI DevTools (блокирующее join до 3 c).
    if let Some(w) = web {
        w.stop();
    }
    // ТЗ PHASE3-04: удаляем sidecar и отпускаем lock (через Drop).
    drop(instance);

    Ok(code)
}

/// ТЗ PHASE3-04: `light dev --stop` — останавливает запущенный экземпляр
/// `light dev` в текущем проекте и выходит.
///
/// Порядок:
/// 1. запоминаем id активной agent-сессии **до** остановки;
/// 2. [`light_fw_cli_core::dev::instance::stop`] (sidecar + lock; порт 9229
///    не проверяется, чужие процессы не трогаются);
/// 3. после остановки (`Stopped` / `NoInstance` / `Err`) — best-effort
///    финализуем сессию (идемпотентно: `stop` уже мог финализировать
///    sidecar-сессию) и печатаем
///    `Session stopped. Summary: .light/agent-sessions/<id>/summary.md`
///    (без debug-кавычек, с `/`);
/// 4. `NoInstance` → «нет запущенного экземпляра light dev», exit 0;
/// 5. `Stopped` → «остановлен supervisor <pid>, app <pid>», exit 0 (текст
///    не утверждает, что порты свободны — они могут быть заняты чужим
///    процессом);
/// 6. `Err` → eprintln + exit 1.
fn stop_dev(project_root: &Path) -> anyhow::Result<i32> {
    // 1) Запоминаем активную agent-сессию до остановки.
    let active_id = light_fw_cli_core::session::active_session_id(project_root);

    // 2) Останавливаем экземпляр (sidecar + lock; даже если порт 9229 занят
    //    чужим процессом — не трогаем его).
    let outcome = light_fw_cli_core::dev::instance::stop(project_root, DEVTOOLS_PORT);

    // При ошибке сначала фиксируем её в stderr.
    if let Err(e) = &outcome {
        eprintln!("light dev: {}", e);
    }

    // 3) Best-effort финализуем активную сессию (идемпотентно: `stop` уже мог
    //    финализировать sidecar-сессию) и печатаем путь к summary.md.
    if let Some(id) = active_id {
        if let Ok(Some(summary)) =
            light_fw_cli_core::session::finalize_session(project_root, &id)
        {
            println!(
                "Session stopped. Summary: {}",
                relative_summary_path(&summary, project_root)
            );
        }
    }

    // 4) / 5) / 6)
    match outcome {
        Ok(StopOutcome::NoInstance) => {
            println!("нет запущенного экземпляра light dev");
            Ok(0)
        }
        Ok(StopOutcome::Stopped {
            supervisor_pid,
            app_pid,
        }) => {
            println!(
                "остановлен supervisor {}, app {}",
                supervisor_pid
                    .map(|p| p.to_string())
                    .unwrap_or_else(|| "-".to_owned()),
                app_pid
                    .map(|p| p.to_string())
                    .unwrap_or_else(|| "-".to_owned()),
            );
            Ok(0)
        }
        Err(_) => Ok(1),
    }
}

/// Нормализует путь к summary.md в относительный (от корневого каталога
/// проекта) с разделителем `/`: `.light/agent-sessions/<id>/summary.md`.
pub fn relative_summary_path(summary: &Path, project_root: &Path) -> String {
    let rel = summary.strip_prefix(project_root).unwrap_or(summary);
    rel.to_string_lossy().replace('\\', "/")
}

/// Чистая функция: строит аргументы для дочернего `light dev` при `--detach`.
///
/// Возвращает `dev` + все аргументы родительского процесса, кроме `--detach`
/// (иначе был бы рекурсивный detach). C2-флаги `--yes`/`--no` передаются
/// как есть — дочерний процесс non-TTY, поэтому без явного `--yes` он ничего
/// не установит автоматически (см. [`InteractionPolicy`]). Флаг `--timeout`
/// тоже передаётся дочернему (не в cargo).
fn build_detached_child_args(args: &DevArgs) -> Vec<String> {
    let mut child_args: Vec<String> = vec!["dev".into()];
    if let Some(p) = &args.package {
        child_args.push(p.clone());
    }
    if args.verbose {
        child_args.push("--verbose".into());
    }
    if args.clean {
        child_args.push("--clean".into());
    }
    if args.preserve_state {
        child_args.push("--preserve-state".into());
    }
    if args.agent {
        child_args.push("--agent".into());
    }
    if args.yes {
        child_args.push("--yes".into());
    }
    if args.no {
        child_args.push("--no".into());
    }
    if args.no_web {
        child_args.push("--no-web".into());
    }
    if let Some(port) = args.web_port {
        child_args.push(format!("--web-port={port}"));
    }
    if let Some(secs) = args.timeout {
        // ТЗ 0.25.0 S1.6: тайм-аут готовности — передаём дочернему, не в cargo.
        child_args.push(format!("--timeout={secs}"));
    }
    child_args.extend(args.extra_cargo_args.clone());
    child_args
}

/// ТЗ 0.25.0 S1.6 (BUG-08): фоновый запуск `light dev --detach`.
///
/// Спавнит **себя** (те же аргументы, но без `--detach`) как отдельный процесс
/// с stdout/stderr, перенаправленными в файл-лог `.light/agent-sessions/dev-detach.log`
/// (создаётся каталог при необходимости — он уже используется для
/// `--agent`). Родитель ждёт, пока дочерний пройдёт жизненный цикл
/// `Starting → Building → StartingApp → Ready` (warm-up build + DevTools
/// handshake), и только тогда печатает JSON-ответ с PID, портами и фактическим
/// статусом: `Ok(0)` — готово, `Ok(1)` — провал (сборка, приложение, тайм-аут
/// или ранний выход дочернего).
///
/// Готовность определяет [`DetachTracker`]: sidecar `.light/dev-instance.json`
/// опрашивается каждые 100 мс до дедлайна (`--timeout`, по умолчанию
/// [`DEFAULT_READY_TIMEOUT`]); `ok:true` разрешён только когда
/// `phase == Ready`, `ready == true` и есть `app_pid`.
///
/// Возврат через `Ok(0)`/`Ok(1)` вместо `std::process::exit`: родитель должен
/// дожить до вывода JSON (и до flush stdout), а код процесса даёт `main`.
fn run_detached(args: &DevArgs, project_root: &Path) -> anyhow::Result<i32> {
    use std::fs::OpenOptions;
    use std::process::{Command, Stdio};

    // Путь к текущему бинарнику (родительский процесс `light`).
    let self_path = std::env::current_exe()?;

    // Файл-лежачек для stdout+stderr дочернего: `.light/agent-sessions/dev-detach.log`.
    // Каталог `.light/agent-sessions/` уже создаётся при `--agent`; при отсутствии
    // `--agent` мы создаём его сами. Имя файла фиксированное (один dev-detach.log),
    // т.к. одновременно может быть только один живой `light dev --detach` на порт 9229.
    let sessions_dir = project_root.join(".light").join("agent-sessions");
    std::fs::create_dir_all(&sessions_dir)?;
    let log_path = sessions_dir.join("dev-detach.log");
    // Дочерний пишет и stdout, и stderr в один и тот же файл (append-режим):
    // открываем два отдельных ручья (file handles) на один путь — stdio не
    // позволяет использовать один `File` для двух потоков одновременно.
    let stdout_handle = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)?;
    let stderr_handle = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)?;

    // ТЗ 0.25.0 S1.5 (BUG-11): `--agent` — родитель создаёт сессию ДО spawn
    // и передаёт id дочернему через `LIGHT_DEV_AGENT_SESSION` (дочерний
    // `attach_agent_session`, не создаёт вторую сессию). Без `--agent` —
    // сессия не создаётся.
    let session_id: Option<String> = if args.agent {
        let id = light_fw_cli_core::session::start_session(project_root)?;
        Some(id)
    } else {
        None
    };
    // Путь к сессии относительно корня проекта для JSON-ответа.
    let session_dir: Option<String> = session_id
        .as_ref()
        .map(|id| format!(".light/agent-sessions/{id}"));

    // Аргументы дочернего: `dev` + все те же аргументы, кроме `--detach`.
    // `--detach` исключён из argv (иначе рекурсивный detach); C2-флаги
    // `--yes`/`--no` передаются явно (дочерний — non-TTY, поэтому без `--yes`
    // он не установит ничего автоматически).
    let child_args = build_detached_child_args(args);

    eprintln!(
        "light dev: --detach — запускаю в фоне: {:?} (лог → {})",
        child_args,
        log_path.display()
    );

    // Запускаем. `kill_on_drop` не нужен: дочерний переживёт родителя
    // (не привязан к его жизненному циклу), на Windows и Unix.
    let mut cmd = Command::new(&self_path);
    cmd.args(&child_args);
    // Передаём id сессии дочернему (`--detach --agent`).
    if let Some(id) = &session_id {
        cmd.env("LIGHT_DEV_AGENT_SESSION", id);
    }
    cmd.stdout(Stdio::from(stdout_handle));
    cmd.stderr(Stdio::from(stderr_handle));
    // Не наследуем stdin (чтобы дочерний не блокировался на prompt):
    cmd.stdin(Stdio::null());
    // Явно указываем cwd (родитель мог быть запущен из другого места).
    cmd.current_dir(project_root);

    // Windows: дочерний `light dev` не должен открывать консольное окно —
    // иначе `--detach` в терминале агента (или в CI) поднимает второе окно
    // наверх и засоряет вывод. `CREATE_NO_WINDOW` (0x08000000) запрещает
    // создание console window у дочернего; stdout/stderr уже перенаправлены
    // в лог, так что ничего не теряется.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    // Windows: не давайте дочернему (и его потомкам) наследовать write-энды
    // parent-стандартных потоков. В тесте (и в CI) `light dev --detach` запущен
    // через pipe; их write-энды наследуемы по умолчанию, поэтому дочерний
    // супервизор и приложение, которое он поднимает (`Stdio::inherit()`),
    // держат pipe открытым: когда родитель завершается, read-энд в тесте не
    // видит EOF и `.output()` зависает. Снятие флага наследуемости на
    // stdout/stderr до `spawn` оставляет pipe только у родителя — child не
    // получает его, и после выхода родителя pipe закрывается.
    #[cfg(windows)]
    {
        use std::os::windows::io::{AsRawHandle, RawHandle};
        unsafe extern "C" {
            fn SetHandleInformation(hObject: RawHandle, dwMask: u32, dwFlags: u32) -> u32;
        }
        const HANDLE_INHERIT: u32 = 0x0000_0001;
        // Ошибки не фатальны: в реальном использовании stdout — консоль/файл,
        // в тесте — pipe; в обоих случаях флаг снимается без последствий.
        let _ =
            unsafe { SetHandleInformation(std::io::stdout().as_raw_handle(), HANDLE_INHERIT, 0) };
        let _ =
            unsafe { SetHandleInformation(std::io::stderr().as_raw_handle(), HANDLE_INHERIT, 0) };
    }

    let mut child = cmd.spawn()?;
    let pid = child.id();

    // ТЗ 0.25.0 S1.6: честный статус фоновых запусков. [`DetachTracker`]
    // опрашивает sidecar `.light/dev-instance.json` каждые 100 мс до дедлайна
    // (`--timeout`, по умолчанию [`DEFAULT_READY_TIMEOUT`]):
    // - успех: `supervisor_pid == child.id() && phase == Ready && ready`
    //   (дочерний сам прошёл warm-up build и DevTools handshake);
    // - провал: дочерний завершился (код доступен), sidecar в phase Failed
    //   или таймаут.
    let sidecar_path = project_root.join(".light").join("dev-instance.json");
    // `args.timeout` — секунд (`u64`); переводим в `Duration` и применяем дефолт.
    let timeout = args
        .timeout
        .map(std::time::Duration::from_secs)
        .unwrap_or(DEFAULT_READY_TIMEOUT);
    let deadline = std::time::Instant::now() + timeout;
    let mut tracker = DetachTracker::new(pid, deadline);

    let decision = loop {
        let child_exit = match child.try_wait() {
            Ok(status) => status,
            Err(e) => {
                eprintln!("light dev: --detach: ошибка try_wait: {e}");
                None
            }
        };
        // Снимок sidecar (может быть None: `Drop` дочернего удаляет файл до
        // следующего опроса — [`DetachTracker`] помнит последний).
        let sidecar = std::fs::read_to_string(&sidecar_path)
            .ok()
            .and_then(|text| serde_json::from_str::<Sidecar>(&text).ok());
        match tracker.poll(sidecar, child_exit) {
            DetachDecision::Pending => std::thread::sleep(std::time::Duration::from_millis(100)),
            decision => break decision,
        }
    };

    // Вывод JSON и уборка при провале (с учётом гонки удаления sidecar).
    // `Pending` теоретически недостижим после цикла (он ломится только по
    // `Ready`/`Failed`); обрабатываем его как тайм-аут для безопасности.
    let mut emit_failure = |failure: DetachFailure| {
        // Гонка: `Drop` дочернего удаляет sidecar до следующего опроса, поэтому
        // факты берём из последнего снимка (`tracker.last()`).
        let last = tracker.last();
        // `build_status`: факт из последнего снимка; если дочерний вышел до
        // готовности, а снимок не успели прочитать — `failed` (fallback для
        // гонки удаления sidecar).
        let build_status = match last {
            Some(sc) if sc.build_status == BuildStatus::Succeeded => BuildStatus::Succeeded,
            _ => BuildStatus::Failed,
        };
        let out = serde_json::json!({
            "ok": false,
            "pid": pid,
            "supervisor_pid": pid,
            "app_pid": last.and_then(|sc| sc.app_pid),
            "devtools_port": DEVTOOLS_PORT,
            "web_port": last.and_then(|sc| sc.web_port),
            "phase": "failed",
            "build_status": build_status,
            "app_ready": false,
            // ТЗ 0.25.0 S1.5: `null` без `--agent`; иначе путь к каталогу
            // созданной сессии (относительно корня проекта).
            "session_dir": session_dir.as_deref(),
            "log": log_path.display().to_string(),
            "log_path": log_path.display().to_string(),
            "error": failure.as_str(),
        });
        if let Ok(s) = serde_json::to_string(&out) {
            println!("{s}");
        }
        // Хвост лога (последние 20 строк) в stderr — как раньше.
        let text = std::fs::read_to_string(&log_path).unwrap_or_default();
        let last_20: Vec<&str> = text.lines().rev().take(20).collect();
        for line in last_20.iter().rev() {
            eprintln!("light dev: --detach: {line}");
        }
        // Финализируем сессию (best effort, идемпотентно): дочерний мог уже
        // закрыть её через `SessionGuard::Drop` — либо был убит до Drop.
        if let Some(id) = &session_id {
            let _ = light_fw_cli_core::session::finalize_session(project_root, id);
        }
        // Уборка (ТЗ 4.4.5): не оставлять живой supervisor/приложение и sidecar
        // текущего дочернего экземпляра. `instance::stop` работает по sidecar
        // и не трогает чужие процессы на 9229.
        if let Err(e) = light_fw_cli_core::dev::instance::stop(project_root, DEVTOOLS_PORT) {
            eprintln!("light dev: --detach: не удалось остановить дочерний экземпляр: {e}");
        }
        // Страховка: если `instance::stop` не смог убить супервизора, а он всё ещё
        // жив — убиваем напрямую (дочерний не должен переживать parent-проверку).
        if let Ok(None) = child.try_wait() {
            let _ = child.kill();
        }
    };

    match decision {
        DetachDecision::Ready(info) => {
            // Вывод для агента: JSON с PID и фактическими портами (из sidecar).
            // Это stdout (по ТЗ), stderr остаётся пустым (мы уже ничего там не
            // печатали после eprintln выше — тот ушёл в TTY родителя).
            let out = serde_json::json!({
                "ok": true,
                "pid": pid,
                "supervisor_pid": info.supervisor_pid,
                "app_pid": info.app_pid,
                "devtools_port": info.devtools_port,
                "web_port": info.web_port,
                "phase": info.phase,
                "build_status": info.build_status,
                "app_ready": true,
                // ТЗ 0.25.0 S1.5: `null` без `--agent`; иначе путь к каталогу
                // созданной сессии (относительно корня проекта).
                "session_dir": session_dir.as_deref(),
                "log": log_path.display().to_string(),
                "log_path": log_path.display().to_string(),
            });
            if let Ok(s) = serde_json::to_string(&out) {
                println!("{s}");
            }
            println!("PID: {pid}");
            println!("DevTools port: {}", info.devtools_port);
            match info.web_port {
                Some(p) => println!("Web UI: http://127.0.0.1:{p}/"),
                None => println!("Web UI: disabled"),
            }
            println!("Log: {}", log_path.display());
            println!("Остановка: light dev --stop   (также работает: light devtools session stop)");
            // Не ждём дочернего: агент должен получить управление терминалом
            // сразу. Дочерний переживёт родителя (не привязан к его жизненному
            // циклу).
            Ok(0)
        }
        DetachDecision::Failed(failure) => {
            emit_failure(failure);
            Ok(1)
        }
        DetachDecision::Pending => {
            // Недостижимо: цикл ломится только по `Ready`/`Failed`.
            // Для безопасности — как тайм-аут.
            emit_failure(DetachFailure::Timeout);
            Ok(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev_args() -> DevArgs {
        DevArgs {
            package: None,
            verbose: false,
            clean: false,
            preserve_state: false,
            agent: false,
            yes: false,
            no: false,
            no_web: false,
            web_port: None,
            timeout: None,
            detach: true,
            stop: false,
            extra_cargo_args: vec![],
        }
    }

    #[test]
    fn build_detached_child_args_baseline() {
        let args = dev_args();
        assert_eq!(build_detached_child_args(&args), vec!["dev"]);
    }

    #[test]
    fn build_detached_child_args_excludes_detach() {
        let args = dev_args();
        // `--detach` сам в аргументах не присутствует и в результате не
        // появляется (иначе был бы рекурсивный detach).
        let child_args = build_detached_child_args(&args);
        assert!(
            !child_args.iter().any(|a| a == "--detach"),
            "child_args не должен содержать --detach: {:?}",
            child_args
        );
    }

    #[test]
    fn build_detached_child_args_forwards_yes() {
        let mut args = dev_args();
        args.yes = true;
        let child_args = build_detached_child_args(&args);
        assert_eq!(child_args, vec!["dev", "--yes"]);
    }

    #[test]
    fn build_detached_child_args_forwards_no() {
        let mut args = dev_args();
        args.no = true;
        let child_args = build_detached_child_args(&args);
        assert_eq!(child_args, vec!["dev", "--no"]);
    }

    #[test]
    fn build_detached_child_args_forwards_other_args() {
        let mut args = dev_args();
        args.package = Some("app".into());
        args.verbose = true;
        args.clean = true;
        args.preserve_state = true;
        args.agent = true;
        args.no_web = true;
        args.web_port = Some(9228);
        args.extra_cargo_args = vec!["--release".into()];
        let child_args = build_detached_child_args(&args);
        assert_eq!(
            child_args,
            vec![
                "dev",
                "app",
                "--verbose",
                "--clean",
                "--preserve-state",
                "--agent",
                "--no-web",
                "--web-port=9228",
                "--release",
            ]
        );
    }

    /// `build_detached_child_args`: совместный набор флагов S1.4 + S1.6:
    /// `--yes`/`--no` и `--timeout` переданы дочернему, `--detach` отсутствует.
    #[test]
    fn build_detached_child_args_forwards_all_flags() {
        let mut args = dev_args();
        args.package = Some("my-app".to_string());
        args.verbose = true;
        args.clean = true;
        args.preserve_state = true;
        args.agent = true;
        args.no = true;
        args.no_web = true;
        args.web_port = Some(9328);
        args.timeout = Some(60);
        args.extra_cargo_args = vec!["--release".to_string()];
        let child_args = build_detached_child_args(&args);
        assert_eq!(
            child_args,
            vec![
                "dev",
                "my-app",
                "--verbose",
                "--clean",
                "--preserve-state",
                "--agent",
                "--no",
                "--no-web",
                "--web-port=9328",
                "--timeout=60",
                "--release",
            ]
        );
        assert!(!child_args.contains(&"--detach".to_string()));
    }

    /// `build_detached_child_args`: без `--timeout` флаг не появляется.
    #[test]
    fn build_detached_child_args_without_timeout() {
        let args = dev_args();
        let child_args = build_detached_child_args(&args);
        assert_eq!(child_args, vec!["dev"]);
    }
}
