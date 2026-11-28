//! Тесты `AGENTS.md`, генерируемого `light init` (ТЗ AGENTS-BUILD-01,
//! задача 3): маркеры содержимого, отсутствие сырых `{{...}}`-подстановок,
//! headless-примечание, linkme-подсказка и гейт дрейфа `assets/templates`
//! против корневых `docs/*.md`.
#[cfg(test)]
mod tests {
    use crate::init::config::*;
    use crate::init::generate::*;
    use crate::init::run::*;
    use crate::init::types::*;
    use std::path::Path;

    /// Извлекает содержимое `AGENTS.md` из плана (panic, если отсутствует).
    fn agents_md_of<'a>(plan: &'a InitPlan, label: &str) -> &'a str {
        plan.files
            .iter()
            .find(|(path, _)| path.to_string_lossy().replace('\\', "/") == "AGENTS.md")
            .map(|(_, content)| content.as_str())
            .unwrap_or_else(|| panic!("AGENTS.md отсутствует в плане ({label})"))
    }

    #[test]
    fn agents_md_has_markers_and_no_raw_placeholders() {
        // GUI-проект с компонентами: имя, версия fw, компоненты, workflow
        // `light dev --agent` + `light devtools`, «Коды возврата» из cli.md,
        // и ни одного сырого `{{...}}`-маркера.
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
            "cli.md 0.21.0 — раздел кодов возврата"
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
    fn agents_md_headless_notes_gui_unavailable() {
        // Headless-проект: примечание о недоступности GUI/devtools, без сырых
        // маркеров; секция структуры без linkme-подсказки.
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
            !text.contains("use light_fw_ui as _"),
            "linkme-подсказка только для GUI"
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
