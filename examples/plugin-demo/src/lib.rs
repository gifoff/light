//! Плагин-пример: кастомный элемент `<datepicker>`.
//!
//! Реализован через Plugin API (ТЗ 0.19.0 Этап 4):
//! * `#[component(tag = "datepicker")]` — генерирует `impl CustomElement` и
//!   фабрику в `REGISTERED_COMPONENTS`;
//! * `#[template("templates/datepicker.html")]` — HTML-шаблон элемента;
//! * `#[proxy]` — реактивные поля (`new()` из него использует фабрика).
//!
//! Чтобы использовать: добавьте крейт как зависимость и добавьте `<datepicker>`
//! в HTML приложения. Атрибуты и дети из HTML будут передаваться плагину при
//! runtime-рендеринге (ядро находит фабрику по тегу, вызовёт
//! `CustomElement::render`, перекрасит корень в `NodeKind::Custom("datepicker")`).

use light_fw::{component, proxy, template};

/// Календарь: показывает выбранный день или подсказку.
///
/// В Этапе 4 атрибуты и дочерние узлы не используются — рендер статичен.
#[component(tag = "datepicker")]
#[template("templates/datepicker.html")]
#[proxy]
pub struct Datepicker {
    /// Выбранный день в формате YYYY-MM-DD (или `None`).
    selected: Option<String>,
}

impl Datepicker {
    /// Клик по кнопке: ставит день «сегодня» (заглушка для Этапа 4).
    pub fn choose(&self) -> bool {
        self.set_selected(Some("2026-01-01".to_owned()));
        true
    }
}

#[cfg(test)]
mod static_path_tests {
    use light_fw::plugins::{CustomElement, CustomElementFactory, REGISTERED_COMPONENTS};
    use light_fw::prelude::*;
    use light_fw::vdom::{NodeKind, VElement};
    use light_fw::{proxy, template};

    /// Тестовый плагин: пишет свои атрибуты первым Text-узлом.
    struct AttrProbe;

    impl CustomElement for AttrProbe {
        fn tag(&self) -> &'static str {
            "stat-probe"
        }

        fn render(&self, attrs: &[(&'static str, String)], children: &[VElement]) -> VElement {
            let attrs_text = attrs
                .iter()
                .map(|(n, v)| format!("{n}={v}"))
                .collect::<Vec<_>>()
                .join(";");
            let mut root = VElement::container("stat-probe", NodeKind::Column, children.to_vec());
            root.children.insert(
                0,
                VElement::leaf(
                    "stat-probe-attrs",
                    NodeKind::Text {
                        content: attrs_text,
                    },
                ),
            );
            root
        }
    }

    #[linkme::distributed_slice(REGISTERED_COMPONENTS)]
    static STAT_PROBE: CustomElementFactory = CustomElementFactory {
        tag: "stat-probe",
        core_version_req: "^0.21",
        crate_name: env!("CARGO_PKG_NAME"),
        provides: &["stat-probe"],
        factory: || Box::new(AttrProbe),
    };

    #[template("templates/static-probe.html")]
    #[proxy]
    struct StaticProbe {
        #[default("demo".to_owned())]
        label: String,
    }

    impl StaticProbe {
        /// Обработчик `@click` в шаблоне: ничего не делает. Его наличие
        /// подтверждает, что статический путь генерирует ветку `self.noop()`;
        /// сам `@click` в плагин не попадает (фильтруется
        /// `is_skipped_plugin_attr`).
        pub fn noop(&self) -> bool {
            true
        }
    }

    fn texts(node: &VElement, out: &mut Vec<String>) {
        if let NodeKind::Text { content } = &node.kind {
            out.push(content.clone());
        }
        for child in &node.children {
            texts(child, out);
        }
    }

    fn has_custom(node: &VElement, tag: &str) -> bool {
        matches!(&node.kind, NodeKind::Custom(t) if *t == tag)
            || node.children.iter().any(|c| has_custom(c, tag))
    }

    #[test]
    fn static_path_calls_plugin_render_with_attrs_and_children() {
        let app = StaticProbe::new();
        // ВАЖНО: render_static(), а не render() — иначе под --all-features
        // сработает runtime-путь и тест перестанет проверять compile-time.
        let tree = app.render_static();
        let mut all = Vec::new();
        texts(&tree, &mut all);
        // Порядок атрибутов — как в HTML, `{{ field }}` и `:attr` разрешены.
        assert!(
            all.iter().any(|t| t == "season=winter;kind=demo"),
            "{all:?}"
        );
        assert!(all.iter().any(|t| t == "ребёнок"), "{all:?}");
        assert!(
            has_custom(&tree, "stat-probe"),
            "корень перекрашен в Custom"
        );
    }
}
