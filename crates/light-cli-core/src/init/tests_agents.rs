//! Тесты `AGENTS.md`, генерируемого `light init` (ТЗ AGENTS-BUILD-01,
//! задача 3 + 0.25.0 «генерация AGENTS.md»): маркеры содержимого,
//! отсутствие сырых `{{...}}`-подстановок, разделение GUI/headless
//! (DevTools-workflow, структура проекта), абстрактность шаблонов и гейт
//! дрейфа `assets/templates` против корневых `docs/*.md`.
#[cfg(test)]
mod tests {
    use crate::init::config::*;
    use crate::init::generate::*;
    use crate::init::run::*;
    use crate::init::types::*;
    use std::path::Path;

    /// Уникальный маркер GUI DevTools-workflow: присутствует в
    /// `assets/templates/agents-devtools.md`, отсутствует в `cli.md` и
    /// `quickstart.md` (проверено grep-ом).
    const DEVTOOLS_WORKFLOW_MARKER: &str = "Ключи в runtime-режиме";

    /// Якоря-заголовки общих правил: должны быть и в `AGENTS_CORE_MD`,
    /// и в корневого `AGENTS.md` (гейт дрейфа).
    const CORE_SECTIONS: &[&str] = &[
        "Documentation-First",
        "Стоп-и-спроси",
        "Обратная совместимость",
        "Проектирование через паттерны",
        "Отчёт агента",
        "Запрещённые практики",
    ];

    /// Извлекает содержимое `AGENTS.md` из плана (panic, если отсутствует).
    fn agents_md_of<'a>(plan: &'a InitPlan, label: &str) -> &'a str {
        plan.files
            .iter()
            .find(|(path, _)| path.to_string_lossy().replace('\\', "/") == "AGENTS.md")
            .map(|(_, content)| content.as_str())
            .unwrap_or_else(|| panic!("AGENTS.md отсутствует в плане ({label})"))
    }

    /// Хвост после последней «## Структура проекта».
    fn structure_tail(text: &str) -> &str {
        text.split("## Структура проекта")
            .last()
            .expect("## Структура проекта отсутствует в AGENTS.md")
    }

    #[test]
    fn agents_md_has_markers_and_no_raw_placeholders() {
        // GUI-проект с компонентами: имя, версия fw, компоненты, DevTools-
        // workflow (`light dev --agent` + `light devtools`), «Коды возврата»
        // из cli.md, и ни одного сырого `{{...}}`-маркера.
        let options = InitOptions {
            name: "marker-app".to_string(),
            path: None,
            minimal: false,
            headless: false,
            components: vec![InitComponent::Form, InitComponent::Validation],
            template: None,
        };
        let plan = plan(&options).expect("plan");
        let text = agents_md_of(&plan, "gui+components");
        assert!(
            text.contains("marker-app"),
            "имя проекта должно быть подставлено"
        );
        assert!(
            text.contains(LIGHT_DEPENDENCY_VERSION),
            "версия fw ({LIGHT_DEPENDENCY_VERSION}) должна быть подставлена"
        );
        assert!(
            text.contains("form, validation"),
            "компоненты из --with должны быть перечислены"
        );
        assert!(
            text.contains("light dev --agent"),
            "workflow devtools (запуск)"
        );
        assert!(
            text.contains("light devtools shot"),
            "workflow devtools (скриншот)"
        );
        assert!(
            text.contains("summary.md"),
            "агент обязан приложить summary.md"
        );
        assert!(
            text.contains("Коды возврата"),
            "cli.md — раздел кодов возврата"
        );
        // Наши якоря подстановки (PROJECT_NAME, LIGHT_VERSION, COMPONENTS)
        // не должны попадать в AGENTS.md. Пример `{{ name }}` в quickstart —
        // это HTML-интерполяция Light, не наш макрос.
        for anchor in ["{{PROJECT_NAME}}", "{{LIGHT_VERSION}}", "{{COMPONENTS}}"] {
            assert!(
                !text.contains(anchor),
                "сырой якорь подстановки {anchor} не должен попадать в AGENTS.md"
            );
        }
        // `docs/` в план не кладётся: файлов docs/* нет.
        let docs_entries = plan
            .files
            .iter()
            .filter(|(path, _)| {
                path.to_string_lossy()
                    .replace('\\', "/")
                    .starts_with("docs/")
            })
            .count();
        assert_eq!(docs_entries, 0, "docs/ больше не создаётся");
    }

    #[test]
    fn agents_md_gui_contains_single_h1s_and_devtools_workflow() {
        // GUI-проект: ровно одна H1 `# Быстрый старт` и одна `# CLI Light`,
        // секция «UI-тестирование через DevTools» с полным workflow, GUI-
        // структура проекта, linkme-подсказка; нет внутреннего комментария
        // и заглушки-дублирования.
        let options = InitOptions {
            name: "gui-app".to_string(),
            path: None,
            minimal: false,
            headless: false,
            components: Vec::new(),
            template: None,
        };
        let plan = plan(&options).expect("plan");
        let text = agents_md_of(&plan, "gui");
        assert_eq!(
            text.matches("\n# Быстрый старт\n").count(),
            1,
            "H1 `# Быстрый старт` должен быть ровно один (нет дубля)"
        );
        assert_eq!(
            text.matches("\n# CLI Light\n").count(),
            1,
            "H1 `# CLI Light` должен быть ровно один"
        );
        assert!(
            text.contains("## UI-тестирование через DevTools"),
            "GUI: секция «UI-тестирование через DevTools»"
        );
        assert!(
            text.contains(DEVTOOLS_WORKFLOW_MARKER),
            "GUI: полный DevTools-workflow (маркер «Ключи в runtime-режиме»)"
        );
        let tail = structure_tail(text);
        assert!(
            tail.contains("#[template(\"templates/app.html\")]"),
            "GUI-структура: main.rs с #[template]"
        );
        assert!(
            tail.contains("#[proxy] struct App"),
            "GUI-структура: #[proxy] struct App"
        );
        assert!(
            tail.contains("templates/*.html"),
            "GUI-структура: templates/*.html"
        );
        assert!(
            tail.contains("light.config.json"),
            "GUI-структура: light.config.json"
        );
        assert!(
            tail.contains(".cargo/config.toml"),
            "GUI-структура: .cargo/config.toml"
        );
        assert!(
            text.contains("use light_fw_ui as _"),
            "linkme-подсказка обязана быть в GUI-проекте"
        );
        assert!(
            !text.contains("синхронизировано вручную"),
            "внутренний комментарий не должен попадать в AGENTS.md"
        );
        assert!(
            !text.contains("источник — master"),
            "внутренний комментарий не должен попадать в AGENTS.md"
        );
        assert!(
            !text.contains("Полный workflow — выше"),
            "заглушка-дублирование DevTools не должна быть в GUI"
        );
    }

    #[test]
    fn agents_md_headless_notes_gui_unavailable() {
        // Headless-проект: примечание о недоступности GUI/devtools под
        // заголовком «UI-тестирование через DevTools», без GUI DevTools-
        // workflow и без GUI-файлов в структуре; без сырых маркеров; секция
        // структуры без linkme-подсказки.
        let options = InitOptions {
            name: "headless-app".to_string(),
            path: None,
            minimal: false,
            headless: true,
            components: Vec::new(),
            template: None,
        };
        let plan = plan(&options).expect("plan");
        let text = agents_md_of(&plan, "headless");
        assert!(
            text.contains("headless**-проект"),
            "headless-примечание обязано быть"
        );
        assert!(
            text.contains("DevTools и Web UI в этой сборке недоступны"),
            "примечание про недоступность DevTools"
        );
        assert!(
            text.contains("## UI-тестирование через DevTools"),
            "headless: заголовок секции — «UI-тестирование через DevTools»"
        );
        assert!(
            !text.contains(DEVTOOLS_WORKFLOW_MARKER),
            "headless: GUI DevTools-workflow не должен присутствовать"
        );
        assert!(
            !text.contains("## Testing UI with DevTools"),
            "headless: старый заголовок DevTools-секции не должен быть"
        );
        assert!(
            !text.contains("Полный workflow — выше"),
            "headless: заглушка-дублирование не должна быть"
        );
        assert!(
            !text.contains("use light_fw_ui as _"),
            "linkme-подсказка только для GUI"
        );
        let tail = structure_tail(text);
        assert!(
            tail.contains("light-fw-core"),
            "headless-структура: light-fw-core"
        );
        assert!(tail.contains("Property"), "headless-структура: Property");
        assert!(tail.contains("watch"), "headless-структура: watch");
        assert!(tail.contains("AGENTS.md"), "headless-структура: AGENTS.md");
        assert!(
            !tail.contains("#[template(\"templates/app.html\")]"),
            "headless: #[template] не должен упоминаться"
        );
        assert!(
            !tail.contains("#[proxy] struct App"),
            "headless: #[proxy] struct App не должен упоминаться"
        );
        assert!(
            !tail.contains("templates/*.html"),
            "headless: templates/*.html не должен упоминаться"
        );
        assert!(
            !tail.contains("light.config.json"),
            "headless: light.config.json не должен упоминаться"
        );
        assert!(
            !tail.contains(".cargo/config.toml"),
            "headless: .cargo/config.toml не должен упоминаться"
        );
        // Проверка отсутствия наших якорей (см. комментарий выше).
        for anchor in ["{{PROJECT_NAME}}", "{{LIGHT_VERSION}}", "{{COMPONENTS}}"] {
            assert!(
                !text.contains(anchor),
                "сырой якорь {anchor} запрещён в headless"
            );
        }
    }

    #[test]
    fn agents_md_gui_contains_linkme_hint() {
        // GUI-проект: linkme-подсказка `use light_fw_ui as _;` присутствует
        // в разделе «Структура проекта»; все секции на месте.
        let options = InitOptions {
            name: "gui-app".to_string(),
            path: None,
            minimal: false,
            headless: false,
            components: Vec::new(),
            template: None,
        };
        let plan = plan(&options).expect("plan");
        let text = agents_md_of(&plan, "gui");
        assert!(
            text.contains("use light_fw_ui as _"),
            "linkme-подсказка обязана быть в GUI-проекте"
        );
        assert!(text.contains("Структура проекта"));
        assert!(text.contains("# Быстрый старт"));
        assert!(text.contains("# CLI Light"));
    }

    #[test]
    fn render_agents_md_substitutes_all_anchors() {
        // Прямой вызов рендера: все три якоря подставляются, пустые
        // компоненты → «по умолчанию».
        let rendered = render_agents_md("substitute-me", LIGHT_DEPENDENCY_VERSION, &[], false);
        assert!(rendered.contains("**substitute-me**"));
        assert!(rendered.contains(&format!("Light Framework **{LIGHT_DEPENDENCY_VERSION}**")));
        assert!(rendered.contains("Компоненты: по умолчанию"));
        // Проверка отсутствия наших якорей (см. комментарий в agents_md_has_markers...).
        for anchor in ["{{PROJECT_NAME}}", "{{LIGHT_VERSION}}", "{{COMPONENTS}}"] {
            assert!(
                !rendered.contains(anchor),
                "сырой якорь {anchor} должен быть подставлен"
            );
        }
    }

    /// Абстрактность шаблонов: ни версий, ни дат, ни названий моделей, ни
    /// внутреннего комментария; `AGENTS_CORE_MD` содержит ключевые разделы
    /// нового корневого контракта; гейт дрейфа с корневым `AGENTS.md` —
    /// согласованные якоря-заголовки (тихо пропуск, если корня нет).
    #[test]
    fn agents_md_templates_are_abstract_and_in_sync() {
        for banned in [
            "0.21.0",
            "0.22.0",
            "0.23.0",
            "0.16.2",
            "2026-12-25",
            "Qwen",
            "синхронизировано вручную",
        ] {
            assert!(
                !AGENTS_CORE_MD.contains(banned),
                "agents-core.md содержит запретный маркер {banned}"
            );
            assert!(
                !AGENTS_DEVTOOLS_MD.contains(banned),
                "agents-devtools.md содержит запретный маркер {banned}"
            );
        }
        for section in CORE_SECTIONS {
            assert!(
                AGENTS_CORE_MD.contains(section),
                "agents-core.md отсутствует раздел {section}"
            );
        }
        // Гейт дрейфа: если корневой AGENTS.md есть (локальное репо),
        // шаблоны всё ещё содержат согласованные якоря-заголовки. В
        // упакованном крейте корня нет — гейт тихо пропускается (как
        // assets_templates_match_repo_docs).
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let root_agents = manifest.join("../../AGENTS.md");
        if root_agents.is_file() {
            let root = std::fs::read_to_string(&root_agents).unwrap_or_else(|err| {
                panic!("не удалось прочитать {}: {err}", root_agents.display())
            });
            for section in CORE_SECTIONS {
                assert!(
                    root.contains(section),
                    "корневой AGENTS.md отсутствует якорь {section}"
                );
                assert!(
                    AGENTS_CORE_MD.contains(section),
                    "agents-core.md отсутствует якорь {section}"
                );
            }
            assert!(
                root.contains("UI-тестирование через DevTools")
                    && AGENTS_DEVTOOLS_MD.contains("UI-тестирование через DevTools"),
                "якорь «UI-тестирование через DevTools» должен быть и в корне, и в agents-devtools.md"
            );
        }
    }

    /// Гейт дрейфа (ТЗ AGENTS-BUILD-01, задача 3): содержимое
    /// `assets/templates/quickstart.md` и `assets/templates/cli.md` обязано
    /// совпадать с актуальными `docs/quickstart.md` и `docs/cli.md` в корне
    /// репо — иначе `AGENTS.md`, генерируемый `light init`, устареет.
    ///
    /// При отсутствии `docs/` (например, тесты запускаются из раскрытого
    /// .crate, где CWD — каталог пакета) гейт тихо пропускается: для
    /// потребителя пакета тексты уже зашиты в бинарник через `include_str!`.
    #[test]
    fn assets_templates_match_repo_docs() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let check = |asset: &str, doc: &str| {
            let doc_path = manifest.join("../../docs").join(doc);
            if !doc_path.is_file() {
                return;
            }
            let asset_bytes = std::fs::read(manifest.join("assets/templates").join(asset))
                .unwrap_or_else(|err| {
                    panic!("не удалось прочитать assets/templates/{asset}: {err}")
                });
            let doc_bytes = std::fs::read(&doc_path)
                .unwrap_or_else(|err| panic!("не удалось прочитать {}: {err}", doc_path.display()));
            assert_eq!(
                String::from_utf8_lossy(&asset_bytes),
                String::from_utf8_lossy(&doc_bytes),
                "assets/templates/{asset} расходится с docs/{doc}: docs изменены, \
                 синхронизируй assets/templates (см. AGENTS-BUILD-01)"
            );
        };
        check("quickstart.md", "quickstart.md");
        check("cli.md", "cli.md");
    }
}
