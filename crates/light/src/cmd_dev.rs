//! Подкоманда `light dev`: горячая перезагрузка приложения Light.
//!
//! Запускает приложение (`cargo run -p <пакет> --features dev-mode`) и
//! перезапускает его при изменении исходников, сохраняя состояние через
//! DevTools (см. [`light_fw_cli_core::dev`]).

use std::io::IsTerminal;
use std::path::Path;

use light_fw_cli_core::check::{
    AutoInstallMode, InteractionDecision, InteractionPolicy, PromptAnswer, build_check_report,
    decide_interaction, ensure_components_present_with_policy_quiet, env_noninteractive,
};
use light_fw_cli_core::dev::events::error_event_json;
use light_fw_cli_core::dev::{
    BuildStatus, DEFAULT_READY_TIMEOUT, DEVTOOLS_PORT, DetachDecision, DetachFailure,
    DetachTracker, DevInstance, DevPhase, ENV_DETACH_CHILD, ReadyDecision, StopOutcome,
    current_sidecar, instance::Sidecar, live_sidecar, not_ready_json, parse_dev_command,
    run_with_instance, session_dir as sidecar_session_dir, status_json, wait_ready_step,
};
use light_fw_cli_core::diagnostics::Diagnostic;
use light_fw_cli_core::output::{EXIT_NOT_READY, error_json};
#[cfg(feature = "devtools-web")]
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
    /// ТЗ 0.25.0 S2.4: машиночитаемый вывод — ровно один JSON-объект в stdout
    /// (для `--detach`, `--status`, `--stop`, `--wait-ready`).
    #[arg(long, default_value_t = false)]
    pub json: bool,
    /// ТЗ 0.25.0 S2.4: показать статус экземпляра `light dev` и выйти (не
    /// запускает и не останавливает приложение).
    #[arg(long, default_value_t = false, conflicts_with_all = ["detach", "stop"])]
    pub status: bool,
    /// ТЗ 0.25.0 S2.4: ждать готовности (`--status`: опрос sidecar; для
    /// `--detach` — явное намерение, поведение уже ждёт готовность).
    #[arg(long, default_value_t = false)]
    pub wait_ready: bool,
    /// ТЗ 0.25.0 S2.4: с `--agent` не создавать и не финализировать
    /// agent-сессию (`session_dir:null`, sidecar без `session_id`). Без
    /// `--agent` — no-op.
    #[arg(long, default_value_t = false)]
    pub no_session: bool,
    /// ТЗ 0.25.0 S2.6a: подавить спиннер/прогресс/человекочитаемые статусные
    /// строки (ошибки остаются в stderr; JSON-контракт `--detach`/`--status`/
    /// `--stop` сохраняется).
    #[arg(long, default_value_t = false)]
    pub quiet: bool,
    /// Не обращаться к сети при автоустановке компонентов.
    #[arg(long)]
    pub offline: bool,
    /// Обращаться к сети при автоустановке (переопределяет --offline/LIGHT_OFFLINE).
    #[arg(long)]
    pub online: bool,
    /// Дополнительные флаги cargo (включая `--`, если нужно передать аргументы
    /// самому приложению). Пример: `--release`.
    #[arg(trailing_var_arg = true)]
    pub extra_cargo_args: Vec<String>,
}

/// Точка входа подкоманды `light dev`.
pub fn run(args: DevArgs) -> anyhow::Result<i32> {
    let offline = light_fw_cli_core::fetch::resolve_offline(
        args.offline,
        args.online,
        light_fw_cli_core::fetch::env_offline(),
    )
    .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    let project_root = Path::new(".").to_path_buf();
    // ТЗ PHASE3-04: `--stop` — останавливаем запущенный экземпляр `light dev`
    // в текущем проекте и выходим. Проверяем ДО auto-check, чтобы не ставить
    // компоненты, если задача — просто остановить.
    if args.stop {
        return stop_dev(&project_root, &args);
    }
    // ТЗ 0.25.0 S2.4: `--status` — только чтение sidecar + проверка liveness,
    // без auto-check/установки компонентов и без запуска приложения.
    if args.status {
        return status_dev(&project_root, &args);
    }
    let human = !args.quiet && !args.json;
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
                offline,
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
        let ready = ensure_components_present_with_policy_quiet(
            &project_root,
            &mut install_fn,
            &policy,
            &mut |names, timeout| interaction::prompt_install(names, timeout),
            args.quiet || args.json,
        )?;
        if !ready {
            if args.json {
                println!(
                    "{}",
                    error_event_json(&Diagnostic::new(
                        "missing_components",
                        "light dev: недостающие компоненты не установлены",
                        "в проекте используются компоненты, которых нет в зависимостях",
                        "установите вручную (`light add <компонент>`) или запустите с `--yes`",
                    ))
                );
            }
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
                if args.json {
                    println!(
                        "{}",
                        error_event_json(&Diagnostic::new(
                            "check_failed",
                            format!("light dev: не удалось построить отчёт `light check`: {e}"),
                            "ошибка проверки проекта перед запуском",
                            "запустите `light check` и исправьте ошибки",
                        ))
                    );
                }
                return Ok(1);
            }
        };
        if human && (!check_report.available.is_empty() || !check_report.unknown.is_empty()) {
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
                    if args.json {
                        let names: Vec<String> = check_report
                            .available
                            .iter()
                            .map(|a| a.crate_name.clone())
                            .collect();
                        println!(
                            "{}",
                            error_event_json(&Diagnostic::new(
                                "missing_components",
                                format!(
                                    "light dev: не установлены компоненты: {}",
                                    names.join(", ")
                                ),
                                "кастомные теги требуют плагинов, которых нет в зависимостях",
                                format!(
                                    "выполните `light add {}` или запустите с `--yes`",
                                    names.first().cloned().unwrap_or_default()
                                ),
                            ))
                        );
                    }
                    return Ok(1);
                }
            };
            if install_all {
                for a in &check_report.available {
                    if human {
                        eprintln!("⏳ Устанавливаю {} …", a.crate_name);
                    }
                    if let Err(e) = (install_fn)(&a.crate_name) {
                        eprintln!(
                            "❌ Не удалось установить {}: {e}\n   Попробуйте вручную: light add {}",
                            a.crate_name, a.crate_name
                        );
                        return Ok(1);
                    }
                    if human {
                        eprintln!("✅ {} установлен", a.crate_name);
                    }
                }
            } else if human {
                for a in &check_report.available {
                    eprintln!(
                        "   ⚠️ Отказано. Сборка может не пройти, пока <{}> не подключён.",
                        a.tag
                    );
                }
            }
        }
        if !check_report.unknown.is_empty() {
            if human {
                eprintln!();
            }
            for t in &check_report.unknown {
                eprintln!(
                    "   ❌ <{t}> — неизвестный тег. Проверьте опечатку или найдите плагин: `light search {t}`"
                );
            }
            if human {
                eprintln!();
            }
            if args.json {
                let tags = check_report.unknown.join(", ");
                println!(
                    "{}",
                    error_event_json(&Diagnostic::new(
                        "unknown_tags",
                        format!("light dev: неизвестные теги: {tags}"),
                        "теги не входят в ядро и отсутствуют в реестре компонентов",
                        format!(
                            "проверьте опечатку или найдите плагин: `light search {}`",
                            check_report.unknown[0]
                        ),
                    ))
                );
            }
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
    if args.no_session {
        raw.push("--no-session".into());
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
    let mut parsed = parse_dev_command(&raw);
    // ТЗ 0.25.0 S2.6a: quiet/json — не аргументы cargo, а режим вывода dev.
    parsed.quiet = args.quiet;
    parsed.json = args.json;
    if human {
        eprintln!(
            "⏳ Запуск (cargo run{} --features dev-mode {})",
            parsed
                .package
                .as_ref()
                .map(|p| format!(" -p {p}"))
                .unwrap_or_default(),
            parsed.extra_cargo_args.join(" "),
        );
    }
    // ТЗ PHASE3-04: единственный экземпляр `light dev` на проект. Захватываем
    // lock + sidecar ДО Web UI: если предыдущий экземпляр есть — останавливаем
    // его; если порт DevTools занят чужим процессом — выходим с ошибкой
    // (порты не подбираются, чужое не убиваем).
    #[cfg(feature = "devtools-web")]
    let cfg_json = std::fs::read_to_string("light.config.json").unwrap_or_default();
    #[cfg(feature = "devtools-web")]
    let web_cfg = config::parse(&cfg_json);
    #[cfg(feature = "devtools-web")]
    // ТЗ 0.18.0: приоритет: --no-web > --web-port (implies enabled) >
    // config `dev.devtools.web.enabled:false` > default (enabled, port 9228).
    let web_enabled = args.web_port.is_some() || web_cfg.enabled;
    #[cfg(feature = "devtools-web")]
    let web_port: Option<u16> = if args.no_web || !web_enabled {
        None
    } else {
        Some(args.web_port.unwrap_or(web_cfg.port))
    };
    #[cfg(not(feature = "devtools-web"))]
    let web_port: Option<u16> = None;
    #[cfg(not(feature = "devtools-web"))]
    eprintln!(
        "light dev: web UI отключён в этой сборке (нет фичи devtools-web); продолжаю без Web UI"
    );

    let mut instance = match DevInstance::acquire(&project_root, DEVTOOLS_PORT, web_port) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("light dev: {}", e);
            eprintln!("light dev: остановите предыдущий экземпляр: `light dev --stop`");
            if args.json {
                println!(
                    "{}",
                    error_event_json(&Diagnostic::new(
                        "dev_instance_failed",
                        format!("light dev: {e}"),
                        "не удалось занять единственный экземпляр light dev / порт DevTools",
                        "остановите предыдущий экземпляр: `light dev --stop`",
                    ))
                );
            }
            return Ok(1);
        }
    };

    // ТЗ 0.18.0: web UI DevTools — запускаем ДО `run_dev()`, чтобы сервер был
    // готов, когда приложение откроет TCP 9229.
    // ТЗ PHASE3-04: ждём результат бинда (2 с) — порт фиксированный, без
    // fallback'а. Сервер запускаем всегда (кроме `--no-web`), даже если в
    // конфиге `enabled: false` — он сам сообщит `BindOutcome::Disabled`.
    #[cfg(feature = "devtools-web")]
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
    #[cfg(not(feature = "devtools-web"))]
    let _web: Option<()> = None;
    #[cfg(feature = "devtools-web")]
    let web_port_effective = if let Some(w) = &web {
        match w.wait_bound(std::time::Duration::from_secs(2)) {
            Some(server::BindOutcome::Bound(p)) => Some(p),
            Some(server::BindOutcome::Disabled) => None,
            Some(server::BindOutcome::Failed(msg)) => {
                let p = args.web_port.unwrap_or(web_cfg.port);
                eprintln!("light dev: web UI порт {p} занят: {msg}");
                eprintln!("light dev: освободите порт, укажите --web-port <p> или --no-web");
                if args.json {
                    println!(
                        "{}",
                        error_event_json(&Diagnostic::new(
                            "dev_web_port_busy",
                            format!("light dev: web UI порт {p} занят: {msg}"),
                            format!("порт {p} уже занят другим процессом"),
                            "освободите порт, укажите `--web-port <p>` или `--no-web`",
                        ))
                    );
                }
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
    #[cfg(not(feature = "devtools-web"))]
    let web_port_effective: Option<u16> = None;
    // ТЗ 0.25.0 S1.6: фиксируем только фактический web-порт в sidecar.
    // Готовность (`ready`) ставится только после DevTools handshake в
    // `run_with_instance` — ранее `mark_ready` здесь делал `--detach` честным.
    if let Err(e) = instance.set_web_port(web_port_effective) {
        eprintln!("light dev: не удалось записать web-порт в sidecar: {e}");
    }

    // Ядро CLI не тянет anyhow; здесь, в бинарном слое, переводим в anyhow.
    let code = match run_with_instance(&parsed, &mut instance) {
        Ok(code) => code,
        Err(e) => {
            if args.json {
                println!(
                    "{}",
                    error_event_json(&Diagnostic::new(
                        "dev_run_failed",
                        format!("light dev: {e}"),
                        "ошибка выполнения супервизора light dev",
                        "проверьте лог и повторите `light dev --verbose`",
                    ))
                );
                return Ok(1);
            }
            return Err(anyhow::anyhow!("{e}"));
        }
    };

    // ТЗ 0.18.0: останавливаем web UI DevTools (блокирующее join до 3 c).
    #[cfg(feature = "devtools-web")]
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
fn stop_dev(project_root: &Path, args: &DevArgs) -> anyhow::Result<i32> {
    // 1) Запоминаем активную agent-сессию и sidecar до остановки (для JSON:
    //    `session_dir` из sidecar/session).
    let active_id = light_fw_cli_core::session::active_session_id(project_root);
    let sidecar_before = current_sidecar(project_root);
    let active_session_dir: Option<String> = active_id
        .as_ref()
        .map(|id| format!(".light/agent-sessions/{id}"));

    // 2) Останавливаем экземпляр (sidecar + lock; даже если порт 9229 занят
    //    чужим процессом — не трогаем его).
    let outcome = light_fw_cli_core::dev::instance::stop(project_root, DEVTOOLS_PORT);

    // При ошибке сначала фиксируем её в stderr (или JSON-ошибкой в stdout).
    if let Err(e) = &outcome {
        if args.json {
            println!("{}", error_json("dev_stop_failed", &e.to_string()));
        } else {
            eprintln!("light dev: {}", e);
        }
    }

    // 3) Best-effort финализуем активную сессию (идемпотентно: `stop` уже мог
    //    финализировать sidecar-сессию) и печатаем путь к summary.md.
    if let Some(id) = &active_id
        && let Ok(Some(summary)) = light_fw_cli_core::session::finalize_session(project_root, id)
        && !args.json
    {
        println!(
            "Session stopped. Summary: {}",
            relative_summary_path(&summary, project_root)
        );
    }

    // 4) / 5) / 6)
    match outcome {
        Ok(StopOutcome::NoInstance) => {
            if args.json {
                let out = serde_json::json!({
                    "ok": true,
                    "status": "not_running",
                    "supervisor_pid": null,
                    "app_pid": null,
                    "session_dir": active_session_dir,
                });
                if let Ok(s) = serde_json::to_string(&out) {
                    println!("{s}");
                }
            } else {
                println!("нет запущенного экземпляра light dev");
            }
            Ok(0)
        }
        Ok(StopOutcome::Stopped {
            supervisor_pid,
            app_pid,
        }) => {
            if args.json {
                let session_dir = sidecar_before
                    .as_ref()
                    .and_then(sidecar_session_dir)
                    .or_else(|| active_session_dir.clone());
                let out = serde_json::json!({
                    "ok": true,
                    "status": "stopped",
                    "supervisor_pid": supervisor_pid,
                    "app_pid": app_pid,
                    "session_dir": session_dir,
                });
                if let Ok(s) = serde_json::to_string(&out) {
                    println!("{s}");
                }
            } else {
                println!(
                    "остановлен supervisor {}, app {}",
                    supervisor_pid
                        .map(|p| p.to_string())
                        .unwrap_or_else(|| "-".to_owned()),
                    app_pid
                        .map(|p| p.to_string())
                        .unwrap_or_else(|| "-".to_owned()),
                );
            }
            Ok(0)
        }
        Err(_) => Ok(1),
    }
}

/// ТЗ 0.25.0 S2.4: `light dev --status [--json] [--wait-ready] [--timeout N]`.
///
/// Читает sidecar `.light/dev-instance.json` и проверяет liveness по lock
/// ([`live_sidecar`]); процессы не убивает. Без `--wait-ready` — один снимок и
/// exit 0 всегда (даже если не запущен). С `--wait-ready` — опрос каждые
/// 250 мс до `running && phase == ready && app_ready`; по тайм-ауту (`--timeout`
/// сек, по умолчанию [`DEFAULT_READY_TIMEOUT`]) — exit 3 (`dev_not_ready`):
/// JSON в stdout при `--json`, текст в stderr иначе.
fn status_dev(project_root: &Path, args: &DevArgs) -> anyhow::Result<i32> {
    let sidecar = if args.wait_ready {
        let timeout = args
            .timeout
            .map(std::time::Duration::from_secs)
            .unwrap_or(DEFAULT_READY_TIMEOUT);
        let deadline = std::time::Instant::now() + timeout;
        loop {
            match wait_ready_step(
                live_sidecar(project_root),
                std::time::Instant::now(),
                deadline,
            ) {
                ReadyDecision::Ready(sc) => break Some(sc),
                ReadyDecision::Pending => std::thread::sleep(std::time::Duration::from_millis(250)),
                ReadyDecision::Timeout => {
                    let secs = timeout.as_secs();
                    if args.json {
                        println!("{}", not_ready_json(secs));
                    } else {
                        eprintln!("light dev: не готов за {secs} с (--wait-ready)");
                    }
                    return Ok(EXIT_NOT_READY);
                }
            }
        }
    } else {
        live_sidecar(project_root)
    };

    if args.json {
        let out = status_json(sidecar.as_ref());
        if let Ok(s) = serde_json::to_string(&out) {
            println!("{s}");
        }
    } else {
        print_status_text(sidecar.as_ref());
    }
    Ok(0)
}

/// Человекочитаемый вывод `light dev --status` (без `--json`).
fn print_status_text(sidecar: Option<&Sidecar>) {
    let Some(sc) = sidecar else {
        println!("light dev: не запущен");
        return;
    };
    let phase = serde_json::to_value(sc.phase)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default();
    let build_status = serde_json::to_value(sc.build_status)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default();
    println!("light dev: запущен");
    println!("  phase: {phase}");
    println!("  build_status: {build_status}");
    println!("  app_ready: {}", light_fw_cli_core::dev::is_ready(sc));
    println!("  supervisor_pid: {}", sc.supervisor_pid);
    println!(
        "  app_pid: {}",
        sc.app_pid
            .map(|p| p.to_string())
            .unwrap_or_else(|| "-".to_owned())
    );
    println!("  devtools_port: {}", sc.devtools_port);
    println!(
        "  web_port: {}",
        sc.web_port
            .map(|p| p.to_string())
            .unwrap_or_else(|| "-".to_owned())
    );
    println!(
        "  session_dir: {}",
        sidecar_session_dir(sc).unwrap_or_else(|| "-".to_owned())
    );
    println!("  log_path: {}", light_fw_cli_core::dev::LOG_REL_PATH);
}

/// Нормализует путь к summary.md в относительный (от корневого каталога
/// проекта) с разделителем `/`: `.light/agent-sessions/<id>/summary.md`.
///
/// Делегирует в [`relative_project_path`] (общая логика project-relative пути).
pub fn relative_summary_path(summary: &Path, project_root: &Path) -> String {
    relative_project_path(project_root, summary)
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
    if args.no_session {
        child_args.push("--no-session".into());
    }
    if args.quiet {
        child_args.push("--quiet".into());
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

/// Относительный путь к файлу относительно корня проекта.
///
/// Удаляет префикс `project_root`, нормализует разделители в `/` и убирает
/// ведущие `./`/`.\`. Результат — project-relative путь с `/` независимо от
/// ОС (например, `.light/agent-sessions/dev-detach.log`).
///
/// FIX-TZ §1.1.4: используется для полей `log`/`log_path` в JSON
/// `light dev --detach` (успех и провал), чтобы в ответе всегда был единый
/// project-relative формат.
fn relative_project_path(project_root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(project_root).unwrap_or(path);
    let s = rel.to_string_lossy().replace('\\', "/");
    s.strip_prefix("./").unwrap_or(&s).to_string()
}

/// Формирует JSON-ответ провала `light dev --detach` (чистая функция).
///
/// Снимок sidecar используется только если принадлежит нашему ребёнку
/// (`supervisor_pid == child_pid`); иначе считается, что снимка нет, и
/// `phase`/`build_status` становятся `failed`. `build_status` **не** сводится
/// принудительно: факт (`pending`/`running`/`succeeded`/`failed`) берётся из
/// снимка, а при его отсутствии — `failed`.
fn build_failure_json(
    child_pid: u32,
    snapshot: Option<&Sidecar>,
    devtools_port: u16,
    session_dir: Option<&str>,
    log_path: &Path,
    project_root: &Path,
    failure: DetachFailure,
) -> serde_json::Value {
    // Снимок — только если принадлежит нашему ребёнку.
    let ours = snapshot.filter(|sc| sc.supervisor_pid == child_pid);
    let phase = ours.map(|sc| sc.phase).unwrap_or(DevPhase::Failed);
    let build_status = ours
        .map(|sc| sc.build_status)
        .unwrap_or(BuildStatus::Failed);
    let app_pid = ours.and_then(|sc| sc.app_pid);
    let web_port = ours.and_then(|sc| sc.web_port);
    // FIX-TZ §1.1.4: `log`/`log_path` — project-relative с `/`.
    let log_rel = relative_project_path(project_root, log_path);
    serde_json::json!({
        "ok": false,
        "pid": child_pid,
        "supervisor_pid": child_pid,
        "app_pid": app_pid,
        "devtools_port": devtools_port,
        "web_port": web_port,
        "phase": phase,
        "build_status": build_status,
        "app_ready": false,
        // ТЗ 0.25.0 S1.5: `null` без `--agent`; иначе путь к каталогу созданной
        // сессии (относительно корня проекта).
        "session_dir": session_dir,
        "log": log_rel.clone(),
        "log_path": log_rel,
        "error": failure.as_str(),
    })
}

/// Выбор снимка для failure-JSON (FIX-TZ §1.1): свежий sidecar, если он
/// принадлежит нашему ребёнку (`supervisor_pid == child_pid`); иначе — последний
/// увиденный трекером (`last`). Оба `None` → `None`.
///
/// Свежий снимок авторитетен: при провале сборки дочерний (`--detach`-ребёнок)
/// оставляет его в состоянии `Failed/Failed`, тогда как `last` может быть
/// устаревшим (`Running`) — не сводим его к `failed`.
fn select_failure_snapshot<'a>(
    fresh: &'a Option<Sidecar>,
    last: &'a Option<Sidecar>,
    child_pid: u32,
) -> Option<&'a Sidecar> {
    fresh
        .as_ref()
        .filter(|sc| sc.supervisor_pid == child_pid)
        .or(last.as_ref())
}

/// Выводит хвост лога (последние 20 строк) в stderr.
fn print_log_tail(log_path: &Path) {
    let text = std::fs::read_to_string(log_path).unwrap_or_default();
    let last_20: Vec<&str> = text.lines().rev().take(20).collect();
    for line in last_20.iter().rev() {
        eprintln!("light dev: --detach: {line}");
    }
}

/// Дожидаемся выхода ребёнка: опрос `try_wait` до ~2 с, если ребёнок ещё жив —
/// `kill` и `wait`. Возвращает, был ли ребёнок собран (`reaped`).
///
/// FIX-TZ §1.1.1: `try_wait` возвращает `Ok(None)`, когда процесс ещё жив;
/// reaped-флаг ставится **только** на `Ok(Some(status))`. Вынесено в отдельную
/// функцию, чтобы логика ожидания была покрыта unit-тестом.
fn wait_or_kill_child(child: &mut std::process::Child, child_reaped: bool) -> bool {
    if child_reaped {
        return true;
    }
    let wait_deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    let mut reaped = false;
    while std::time::Instant::now() < wait_deadline && !reaped {
        match child.try_wait() {
            Ok(Some(_)) => reaped = true,
            Ok(None) | Err(_) => std::thread::sleep(std::time::Duration::from_millis(100)),
        }
    }
    if !reaped {
        let _ = child.kill();
        let _ = child.wait();
        reaped = true;
    }
    reaped
}

/// FIX-TZ §1.1.1: перечитывает sidecar после stop/wait (он мог измениться или
/// быть удалён дочерним `Drop`) и удаляет его, если он остался и принадлежит
/// нашему ребёнку (`supervisor_pid == child_pid`); чужой не трогаем. Best
/// effort: ошибки удаления игнорируются.
fn remove_own_sidecar(sidecar_path: &Path, child_pid: u32) {
    let sidecar = std::fs::read_to_string(sidecar_path)
        .ok()
        .and_then(|text| serde_json::from_str::<Sidecar>(&text).ok());
    if let Some(sc) = &sidecar
        && sc.supervisor_pid == child_pid
    {
        let _ = std::fs::remove_file(sidecar_path);
    }
}

/// Уборка и вывод JSON провала `light dev --detach` (FIX-TZ §1.1).
///
/// Порядок:
/// 1. Остановить/убить **текущий** дочерний экземпляр: `instance::stop` только
///    если sidecar принадлежит нашему ребёнку (`supervisor_pid == child_pid`)
///    либо sidecar отсутствует/протух; если sidecar принадлежит другому
///    супервизору — чужой экземпляр не трогаем.
/// 2. Дождаться выхода ребёнка (опрос `try_wait` до ~2 с, затем kill и wait),
///    чтобы `Drop`/sidecar освободились.
/// 3. Best-effort финализировать сессию (`session_id`, созданную родителем, и
///    `session_id` из sidecar — идемпотентно).
/// 4. Перечитать sidecar после stop/wait; если он остался и принадлежит нашему
///    ребёнку — удалить (best effort).
/// 5. Только затем печатать JSON провала и хвост лога.
fn cleanup_and_emit_failure(
    mut child: std::process::Child,
    child_reaped: bool,
    project_root: &Path,
    session_id: &Option<String>,
    log_path: &Path,
    last_snapshot: Option<Sidecar>,
    failure: DetachFailure,
) {
    let child_pid = child.id();
    let sidecar_path = project_root.join(".light").join("dev-instance.json");
    let session_dir: Option<String> = session_id
        .as_ref()
        .map(|id| format!(".light/agent-sessions/{id}"));

    // Снимок sidecar (свежий): решает, чьё это sidecar и можно ли его
    // остановить.
    let sidecar = std::fs::read_to_string(&sidecar_path)
        .ok()
        .and_then(|text| serde_json::from_str::<Sidecar>(&text).ok());

    // 1) Останавливаем только если sidecar принадлежит нам или его нет.
    //    Если sidecar чужого супервизора — чужой экземпляр не трогаем.
    let stop_ours = match &sidecar {
        Some(sc) => sc.supervisor_pid == child_pid,
        None => true,
    };
    if stop_ours && let Err(e) = light_fw_cli_core::dev::instance::stop(project_root, DEVTOOLS_PORT)
    {
        eprintln!("light dev: --detach: не удалось остановить дочерний экземпляр: {e}");
    }

    // 2) Дожидаемся выхода ребёнка (до ~2 с), затем добиваем и собираем.
    wait_or_kill_child(&mut child, child_reaped);

    // 3) Best-effort финализация сессий (идемпотентно): созданной родителем
    //    и (всего) из sidecar.
    let mut ids: Vec<String> = Vec::new();
    if let Some(id) = session_id {
        ids.push(id.clone());
    }
    if let Some(sc) = &sidecar
        && let Some(id) = &sc.session_id
        && !ids.contains(id)
    {
        ids.push(id.clone());
    }
    for id in &ids {
        let _ = light_fw_cli_core::session::finalize_session(project_root, id);
    }

    // 4) Перечитываем sidecar после stop/wait (он мог измениться или быть
    //    удалён дочерним `Drop`): если остался и принадлежит нашему ребёнку —
    //    удаляем (best effort); чужой не трогаем.
    remove_own_sidecar(&sidecar_path, child_pid);

    // 5) Печатаем JSON провала и хвост лога. Снимок — свежий sidecar (прочитан
    // до `stop`, только если принадлежит нашему ребёнку); если его нет (или он
    // чужой) — fallback к последнему увиденному трекером (`last_snapshot`).
    let json_snapshot = select_failure_snapshot(&sidecar, &last_snapshot, child_pid);
    let out = build_failure_json(
        child_pid,
        json_snapshot,
        DEVTOOLS_PORT,
        session_dir.as_deref(),
        log_path,
        project_root,
        failure,
    );
    if let Ok(s) = serde_json::to_string(&out) {
        println!("{s}");
    }
    print_log_tail(log_path);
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
    // FIX-TZ §1.1.5: создаём новую сессию, финализуя предыдущую активную
    // (`current`), чтобы не оставлять её без `summary.md`.
    let session_id: Option<String> = if args.agent && !args.no_session {
        let id = light_fw_cli_core::session::start_session_replacing_active(project_root)?;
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

    if !args.json && !args.quiet {
        eprintln!(
            "light dev: --detach — запускаю в фоне: {:?} (лог → {})",
            child_args,
            log_path.display()
        );
    }

    // Запускаем. `kill_on_drop` не нужен: дочерний переживёт родителя
    // (не привязан к его жизненному циклу), на Windows и Unix.
    let mut cmd = Command::new(&self_path);
    cmd.args(&child_args);
    // Передаём id сессии дочернему (`--detach --agent`).
    if let Some(id) = &session_id {
        cmd.env("LIGHT_DEV_AGENT_SESSION", id);
    }
    // FIX-TZ §1.1 (B): помечаем дочернего как child `--detach`: при провале он
    // оставит sidecar с финальным снимком (`Failed/Failed`), чтобы мы прочитали
    // честный `build_status`/`phase` для failure-JSON (и сами удалили файл).
    cmd.env(ENV_DETACH_CHILD, "1");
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
        // SAFETY: `std::io::stdout().as_raw_handle()` — валидный handle stdout
        // процесса (живёт весь срок процесса); `SetHandleInformation` лишь
        // снимает с него флаг `HANDLE_INHERIT`, так что дочерний процесс не
        // наследует write-энды stdout/stderr родителя (в тесте pipe закрывается
        // после выхода родителя — см. комментарий выше). Ошибка (невалидный
        // handle) игнорируется: в реальном использовании stdout — консоль/файл,
        // в тесте — pipe, в обоих случаях снятие флага без последствий.
        let _ =
            unsafe { SetHandleInformation(std::io::stdout().as_raw_handle(), HANDLE_INHERIT, 0) };
        // SAFETY: аналогично для stderr (см. комментарий выше).
        let _ =
            unsafe { SetHandleInformation(std::io::stderr().as_raw_handle(), HANDLE_INHERIT, 0) };
    }

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("light dev: --detach: не удалось запустить дочерний процесс: {e}");
            // FIX-TZ §1.1: при ошибке spawn печатаем failure-JSON, финализуем
            // созданную `--agent`-сессию (best effort) и выходим с кодом 1.
            let out = build_failure_json(
                0,
                None,
                DEVTOOLS_PORT,
                session_dir.as_deref(),
                &log_path,
                project_root,
                DetachFailure::ChildExited,
            );
            if let Ok(s) = serde_json::to_string(&out) {
                println!("{s}");
            }
            print_log_tail(&log_path);
            if let Some(id) = &session_id {
                let _ = light_fw_cli_core::session::finalize_session(project_root, id);
            }
            return Ok(1);
        }
    };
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

    // Указывает, был ли дочерний процесс уже реапен (завершён и собран).
    // FIX-TZ §1.1.1: `try_wait` возвращает `Ok(None)`, когда процесс ещё жив, и
    // `Ok(Some(status))`, когда завершён; `child_reaped` ставится только во
    // втором случае, чтобы в провале не пропускать ожидание живого ребёнка.
    let mut child_reaped = false;
    let decision = loop {
        let child_exit = match child.try_wait() {
            Ok(status) => {
                child_reaped = status.is_some();
                status
            }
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

    // Уборка и вывод JSON при провале/тайм-ауте — в [`cleanup_and_emit_failure`]:
    // сначала останавливаем/убиваем текущего дочернего экземпляра (только если
    // sidecar принадлежит нам — чужой экземпляр не трогаем), ждём его выхода,
    // финализируем сессию, удаляем sidecar — и только затем печатаем JSON
    // провала. `Pending` теоретически недостижим после цикла (он ломится только
    // по `Ready`/`Failed`); обрабатываем его как тайм-аут для безопасности.

    match decision {
        DetachDecision::Ready(info) => {
            // Вывод для агента: JSON с PID и фактическими портами (из sidecar).
            // Это stdout (по ТЗ), stderr остаётся пустым (мы уже ничего там не
            // печатали после eprintln выше — тот ушёл в TTY родителя).
            // FIX-TZ §1.1.4: `log`/`log_path` — project-relative с `/`.
            let log_rel = relative_project_path(project_root, &log_path);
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
                // FIX-TZ §1.1.4: project-relative с `/`.
                "log": log_rel.clone(),
                "log_path": log_rel,
            });
            if let Ok(s) = serde_json::to_string(&out) {
                println!("{s}");
            }
            if !args.json && !args.quiet {
                println!("PID: {pid}");
                println!("DevTools port: {}", info.devtools_port);
                match info.web_port {
                    Some(p) => println!("Web UI: http://127.0.0.1:{p}/"),
                    None => println!("Web UI: disabled"),
                }
                println!("Log: {}", log_path.display());
                println!(
                    "Остановка: light dev --stop   (также работает: light devtools session stop)"
                );
            }
            // Не ждём дочернего: агент должен получить управление терминалом
            // сразу. Дочерний переживёт родителя (не привязан к его жизненному
            // циклу).
            Ok(0)
        }
        DetachDecision::Failed(failure) => {
            cleanup_and_emit_failure(
                child,
                child_reaped,
                project_root,
                &session_id,
                &log_path,
                tracker.last().cloned(),
                failure,
            );
            Ok(1)
        }
        DetachDecision::Pending => {
            // Недостижимо: цикл ломится только по `Ready`/`Failed`.
            // Для безопасности — как тайм-аут.
            cleanup_and_emit_failure(
                child,
                child_reaped,
                project_root,
                &session_id,
                &log_path,
                tracker.last().cloned(),
                DetachFailure::Timeout,
            );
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
            json: false,
            status: false,
            wait_ready: false,
            no_session: false,
            quiet: false,
            offline: false,
            online: false,
            extra_cargo_args: vec![],
        }
    }

    /// ТЗ 0.25.0 S2.4: clap-разбор новых флагов `dev`.
    #[derive(clap::Parser)]
    struct DevTestCli {
        #[command(flatten)]
        dev: DevArgs,
    }

    #[test]
    fn parse_new_dev_flags() {
        use clap::Parser as _;
        let cli = DevTestCli::try_parse_from([
            "dev",
            "--status",
            "--wait-ready",
            "--timeout",
            "5",
            "--json",
        ])
        .expect("parse status");
        assert!(cli.dev.status);
        assert!(cli.dev.wait_ready);
        assert_eq!(cli.dev.timeout, Some(5));
        assert!(cli.dev.json);
        assert!(!cli.dev.detach);
        assert!(!cli.dev.stop);
        assert!(!cli.dev.no_session);

        let cli = DevTestCli::try_parse_from([
            "dev",
            "--detach",
            "--agent",
            "--no-session",
            "--json",
            "--wait-ready",
            "--no-web",
            "--timeout",
            "60",
        ])
        .expect("parse detach");
        assert!(cli.dev.detach);
        assert!(cli.dev.agent);
        assert!(cli.dev.no_session);
        assert!(cli.dev.json);
        assert!(cli.dev.wait_ready);
        assert!(cli.dev.no_web);
        assert_eq!(cli.dev.timeout, Some(60));

        let cli = DevTestCli::try_parse_from(["dev", "--stop", "--json"]).expect("parse stop");
        assert!(cli.dev.stop);
        assert!(cli.dev.json);
    }

    #[test]
    fn status_conflicts_with_detach_and_stop() {
        use clap::Parser as _;
        for extra in ["--detach", "--stop"] {
            let err = DevTestCli::try_parse_from(["dev", "--status", extra])
                .err()
                .unwrap_or_else(|| panic!("ожидался конфликт --status с {extra}"));
            assert_eq!(
                err.kind(),
                clap::error::ErrorKind::ArgumentConflict,
                "--status vs {extra}: {err}"
            );
        }
    }

    #[test]
    fn build_detached_child_args_forwards_no_session() {
        let mut args = dev_args();
        args.agent = true;
        args.no_session = true;
        let child_args = build_detached_child_args(&args);
        assert_eq!(child_args, vec!["dev", "--agent", "--no-session"]);
    }

    #[test]
    fn build_detached_child_args_forwards_quiet() {
        let mut args = dev_args();
        args.quiet = true;
        let child_args = build_detached_child_args(&args);
        assert_eq!(child_args, vec!["dev", "--quiet"]);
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

    /// Собирает тестовый `Sidecar` для проверок `build_failure_json`.
    fn test_sidecar(
        supervisor_pid: u32,
        phase: DevPhase,
        build_status: BuildStatus,
        app_pid: Option<u32>,
        web_port: Option<u16>,
    ) -> Sidecar {
        Sidecar {
            schema: 1,
            supervisor_pid,
            app_pid,
            devtools_port: 9229,
            web_port,
            ready: false,
            phase,
            build_status,
            session_id: None,
            workspace_root: None,
            package_root: None,
            binary: None,
            started_at: "2026-12-05T12:00:00Z".to_owned(),
        }
    }

    /// FIX-TZ §1.1: без снимка — `phase`/`build_status` = `failed`, pid =
    /// `child_pid`, `app_pid`/`web_port` = null.
    #[test]
    fn build_failure_json_without_snapshot() {
        let json = build_failure_json(
            1234,
            None,
            9229,
            Some(".light/agent-sessions/abc"),
            Path::new(".light/agent-sessions/dev-detach.log"),
            Path::new("."),
            DetachFailure::Timeout,
        );
        assert_eq!(json["ok"].as_bool(), Some(false), "ok == false");
        assert_eq!(json["pid"].as_u64(), Some(1234), "pid");
        assert_eq!(
            json["supervisor_pid"].as_u64(),
            Some(1234),
            "supervisor_pid"
        );
        assert!(json["app_pid"].is_null(), "app_pid null");
        assert_eq!(json["devtools_port"].as_u64(), Some(9229), "devtools_port");
        assert!(json["web_port"].is_null(), "web_port null");
        assert_eq!(json["phase"].as_str(), Some("failed"), "phase failed");
        assert_eq!(
            json["build_status"].as_str(),
            Some("failed"),
            "build_status failed"
        );
        assert_eq!(json["app_ready"].as_bool(), Some(false), "app_ready false");
        assert_eq!(
            json["session_dir"].as_str(),
            Some(".light/agent-sessions/abc"),
            "session_dir"
        );
        assert_eq!(json["error"].as_str(), Some("timeout"), "error timeout");
    }

    /// FIX-TZ §1.1: со своим снимком — факты (`phase`, `build_status`,
    /// `app_pid`, `web_port`) берутся из него; `build_status` **не** сводится
    /// (`running` остаётся `running`).
    #[test]
    fn build_failure_json_with_own_snapshot() {
        let sc = test_sidecar(
            1234,
            DevPhase::Building,
            BuildStatus::Running,
            Some(5678),
            Some(9228),
        );
        let json = build_failure_json(
            1234,
            Some(&sc),
            9229,
            None,
            Path::new(".light/agent-sessions/dev-detach.log"),
            Path::new("."),
            DetachFailure::AppFailed,
        );
        assert_eq!(json["phase"].as_str(), Some("building"), "phase building");
        assert_eq!(
            json["build_status"].as_str(),
            Some("running"),
            "build_status running (не сводится)"
        );
        assert_eq!(json["app_pid"].as_u64(), Some(5678), "app_pid");
        assert_eq!(json["web_port"].as_u64(), Some(9228), "web_port");
        assert!(json["session_dir"].is_null(), "session_dir null");
        assert_eq!(
            json["error"].as_str(),
            Some("app_failed"),
            "error app_failed"
        );
    }

    /// FIX-TZ §1.1: со снимком `pending`/`succeeded` — факты сохраняются
    /// (`pending` не превращается в `failed`, `succeeded` остаётся).
    #[test]
    fn build_failure_json_snapshot_pending_and_succeeded() {
        let pending = test_sidecar(1234, DevPhase::Starting, BuildStatus::Pending, None, None);
        let json = build_failure_json(
            1234,
            Some(&pending),
            9229,
            None,
            Path::new(".light/agent-sessions/dev-detach.log"),
            Path::new("."),
            DetachFailure::ChildExited,
        );
        assert_eq!(
            json["build_status"].as_str(),
            Some("pending"),
            "build_status pending (не failed)"
        );
        assert_eq!(json["phase"].as_str(), Some("starting"), "phase starting");

        let succeeded = test_sidecar(1234, DevPhase::Ready, BuildStatus::Succeeded, Some(1), None);
        let json = build_failure_json(
            1234,
            Some(&succeeded),
            9229,
            None,
            Path::new(".light/agent-sessions/dev-detach.log"),
            Path::new("."),
            DetachFailure::Timeout,
        );
        assert_eq!(
            json["build_status"].as_str(),
            Some("succeeded"),
            "build_status succeeded"
        );
        assert_eq!(json["phase"].as_str(), Some("ready"), "phase ready");
    }

    /// FIX-TZ §1.1: снимок **чужого** супервизора не используется — факты
    /// считаются отсутствующими (`failed`).
    #[test]
    fn build_failure_json_ignores_foreign_snapshot() {
        let sc = test_sidecar(9999, DevPhase::Ready, BuildStatus::Succeeded, Some(1), None);
        let json = build_failure_json(
            1234,
            Some(&sc),
            9229,
            None,
            Path::new(".light/agent-sessions/dev-detach.log"),
            Path::new("."),
            DetachFailure::Timeout,
        );
        assert_eq!(json["phase"].as_str(), Some("failed"), "phase failed");
        assert_eq!(
            json["build_status"].as_str(),
            Some("failed"),
            "build_status failed"
        );
        assert!(json["app_pid"].is_null(), "app_pid null");
    }

    /// FIX-TZ §1.1: свой снимок `Failed/Failed` — JSON честно `phase:"failed"`,
    /// `build_status:"failed"`, `error:"build_failed"` (не сводится к другим).
    #[test]
    fn build_failure_json_failed_snapshot() {
        let sc = test_sidecar(1234, DevPhase::Failed, BuildStatus::Failed, None, None);
        let json = build_failure_json(
            1234,
            Some(&sc),
            9229,
            None,
            Path::new(".light/agent-sessions/dev-detach.log"),
            Path::new("."),
            DetachFailure::BuildFailed,
        );
        assert_eq!(json["phase"].as_str(), Some("failed"), "phase failed");
        assert_eq!(
            json["build_status"].as_str(),
            Some("failed"),
            "build_status failed"
        );
        assert_eq!(
            json["error"].as_str(),
            Some("build_failed"),
            "error build_failed"
        );
    }

    /// FIX-TZ §1.1: свежий sidecar (`Failed/Failed`, свой) перекрывает
    /// устаревший `last` (`Running`) — используется фактический финальный снимок.
    #[test]
    fn select_failure_snapshot_fresh_overrides_stale() {
        let fresh = Some(test_sidecar(
            1234,
            DevPhase::Failed,
            BuildStatus::Failed,
            None,
            None,
        ));
        let last = Some(test_sidecar(
            1234,
            DevPhase::Building,
            BuildStatus::Running,
            None,
            None,
        ));
        let snap = select_failure_snapshot(&fresh, &last, 1234);
        assert_eq!(
            snap.unwrap().phase,
            DevPhase::Failed,
            "phase fresh (failed)"
        );
        assert_eq!(
            snap.unwrap().build_status,
            BuildStatus::Failed,
            "build_status fresh (failed)"
        );
    }

    /// FIX-TZ §1.1: свежий sidecar отсутствует → fallback к `last`.
    #[test]
    fn select_failure_snapshot_falls_back_to_last() {
        let fresh = None;
        let last = Some(test_sidecar(
            1234,
            DevPhase::Building,
            BuildStatus::Running,
            None,
            None,
        ));
        let snap = select_failure_snapshot(&fresh, &last, 1234);
        assert_eq!(
            snap.unwrap().build_status,
            BuildStatus::Running,
            "build_status from last"
        );
    }

    /// FIX-TZ §1.1: свежий sidecar чужого супервизора не используется → fallback к
    /// `last` (свой).
    #[test]
    fn select_failure_snapshot_ignores_foreign_fresh() {
        let fresh = Some(test_sidecar(
            9999,
            DevPhase::Failed,
            BuildStatus::Failed,
            None,
            None,
        ));
        let last = Some(test_sidecar(
            1234,
            DevPhase::Building,
            BuildStatus::Running,
            None,
            None,
        ));
        let snap = select_failure_snapshot(&fresh, &last, 1234);
        assert_eq!(
            snap.unwrap().build_status,
            BuildStatus::Running,
            "build_status from last"
        );
    }

    /// FIX-TZ §1.1.4: `relative_project_path` — project-relative с `/`, без
    /// ведущих `./`/`.\`, независимо от ОС.
    #[test]
    fn relative_project_path_normalized() {
        // project_root = ".", путь относительно корня проекта.
        assert_eq!(
            relative_project_path(
                Path::new("."),
                Path::new(".light/agent-sessions/dev-detach.log")
            ),
            ".light/agent-sessions/dev-detach.log",
        );
        // На Windows `Path::new(".").join(...)` даёт `.\.light\...` —
        // нормализуется в project-relative с `/`.
        let joined = Path::new(".")
            .join(".light")
            .join("agent-sessions")
            .join("dev-detach.log");
        assert_eq!(
            relative_project_path(Path::new("."), &joined),
            ".light/agent-sessions/dev-detach.log",
            "joined path normalizes: {}",
            joined.display()
        );
        // Путь вне project_root — возвращается как есть (с `/`).
        assert_eq!(
            relative_project_path(Path::new("."), Path::new("/tmp/x.log")),
            "/tmp/x.log",
            "abs path outside project_root"
        );
    }

    /// FIX-TZ §1.1.4: `build_failure_json` отдаёт `log`/`log_path` ==
    /// `.light/agent-sessions/dev-detach.log` (project-relative с `/`),
    /// `session_dir` — как раньше.
    #[test]
    fn build_failure_json_normalizes_log_paths() {
        let json = build_failure_json(
            1234,
            None,
            9229,
            Some(".light/agent-sessions/abc"),
            Path::new(".light/agent-sessions/dev-detach.log"),
            Path::new("."),
            DetachFailure::Timeout,
        );
        assert_eq!(
            json["log"].as_str(),
            Some(".light/agent-sessions/dev-detach.log"),
            "log нормализован"
        );
        assert_eq!(
            json["log_path"].as_str(),
            Some(".light/agent-sessions/dev-detach.log"),
            "log_path нормализован"
        );
        assert_eq!(
            json["session_dir"].as_str(),
            Some(".light/agent-sessions/abc"),
            "session_dir как раньше"
        );
    }

    /// FIX-TZ §1.1.3: JSON ветки spawn-error (`DetachFailure::ChildExited`,
    /// child_pid = 0, без снимка) — честные null/failed значения и нормализованные
    /// `log`/`log_path`.
    #[test]
    fn build_failure_json_spawn_error() {
        let json = build_failure_json(
            0,
            None,
            DEVTOOLS_PORT,
            Some(".light/agent-sessions/abc"),
            Path::new(".light/agent-sessions/dev-detach.log"),
            Path::new("."),
            DetachFailure::ChildExited,
        );
        assert_eq!(json["ok"].as_bool(), Some(false), "ok == false");
        assert_eq!(
            json["error"].as_str(),
            Some("child_exited"),
            "error child_exited"
        );
        assert_eq!(json["phase"].as_str(), Some("failed"), "phase failed");
        assert_eq!(
            json["build_status"].as_str(),
            Some("failed"),
            "build_status failed"
        );
        assert_eq!(json["app_ready"].as_bool(), Some(false), "app_ready false");
        assert!(json["app_pid"].is_null(), "app_pid null");
        assert!(json["web_port"].is_null(), "web_port null");
        assert_eq!(
            json["session_dir"].as_str(),
            Some(".light/agent-sessions/abc"),
            "session_dir"
        );
        assert_eq!(
            json["log"].as_str(),
            Some(".light/agent-sessions/dev-detach.log"),
            "log нормализован"
        );
        assert_eq!(
            json["log_path"].as_str(),
            Some(".light/agent-sessions/dev-detach.log"),
            "log_path нормализован"
        );
    }

    /// FIX-TZ §1.1.1: `wait_or_kill_child` — если ребёнок жив (не reaped), он
    /// завершается и собирается за ~2 с (лимит ожидания), а не дожидаётся
    /// естественного выхода. Проверяем на долгоживущем процессе:
    /// `ping -n 30 127.0.0.1` (Windows) / `sleep 30` (Unix).
    #[test]
    fn wait_or_kill_child_kills_long_running() {
        let mut child = if cfg!(windows) {
            std::process::Command::new("ping")
                .args(["-n", "30", "127.0.0.1"])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .expect("spawn ping")
        } else {
            std::process::Command::new("sleep")
                .args(["30"])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .expect("spawn sleep")
        };
        let started = std::time::Instant::now();
        let reaped = wait_or_kill_child(&mut child, false);
        assert!(reaped, "ребёнок собран после wait_or_kill_child");
        // Килл должен завершить процесс за ~2 с (лимит ожидания), а не дождаться
        // его естественного выхода (~30 с).
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "wait_or_kill_child убил ребёнка за {} с (должно быть <5, не ждать 30)",
            started.elapsed().as_secs()
        );
    }

    /// FIX-TZ §1.1.1: `remove_own_sidecar` — удаляет sidecar, если он принадлежит
    /// нашему ребёнку (`supervisor_pid == child_pid`); чужой не трогает; при
    /// отсутствии файла — без ошибок.
    #[test]
    fn remove_own_sidecar_removes_own_not_foreign() {
        let dir = tempfile::tempdir().expect("tempdir");
        let sidecar_path = dir.path().join("dev-instance.json");

        // Свой sidecar (supervisor_pid == child_pid) — удаляется.
        let own = test_sidecar(1234, DevPhase::Failed, BuildStatus::Failed, None, None);
        std::fs::write(&sidecar_path, serde_json::to_string(&own).expect("ser")).expect("write");
        remove_own_sidecar(&sidecar_path, 1234);
        assert!(!sidecar_path.exists(), "свой sidecar удалён");

        // Чужой sidecar (supervisor_pid != child_pid) — не трогаем.
        let foreign = test_sidecar(9999, DevPhase::Ready, BuildStatus::Succeeded, Some(1), None);
        std::fs::write(&sidecar_path, serde_json::to_string(&foreign).expect("ser"))
            .expect("write");
        remove_own_sidecar(&sidecar_path, 1234);
        assert!(sidecar_path.exists(), "чужой sidecar не удалён");

        // Файла нет — без ошибок (вручную удаляем чужой, затем вызов).
        std::fs::remove_file(&sidecar_path).expect("remove");
        remove_own_sidecar(&sidecar_path, 1234);
        assert!(!sidecar_path.exists(), "отсутствие sidecar не ошибка");
    }
}
