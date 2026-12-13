//! Виджет-галерея (0.23.0): E2E-стенд для всех элементов, 10 событий, форм,
//! CSS, иконок и плагинных виджетов.
//!
//! Запуск: `light dev --agent --detach` из каталога примера. Контекстные
//! unit-тесты (`runtime-templates`) запускать **из каталога примера**:
//! runtime-парсер читает `<image src>` относительно CWD, а не от
//! `CARGO_MANIFEST_DIR`.
use light_fw::prelude::*;
use light_fw::vdom::ScrollInfo;
use light_fw_icons as _;
use light_fw_ui as _;

#[template("templates/gallery.html")]
#[proxy]
pub struct WidgetsGallery {
    last_event: String,
    event_count: i64,
    typed: String,
    secret: String,
    note: String,
    email: String,
    agree: bool,
    plain: bool,
    flagged: bool,
    #[default("free".to_owned())]
    plan: String,
    #[default("msk".to_owned())]
    city: String,
    submitted: i64,
    show_tooltip: bool,
    dialog_open: bool,
    scroll_count: i64,
}

impl WidgetsGallery {
    /// Общий логгер события: запоминает последнее и увеличивает счётчик.
    fn record(&self, name: &str) {
        self.set_last_event(name.to_owned());
        self.set_event_count(self.event_count() + 1);
    }

    fn on_click(&self) {
        self.record("click");
    }

    fn on_dblclick(&self) {
        self.record("dblclick");
    }

    fn on_mousedown(&self, button: MouseButton) {
        self.record(&format!("mousedown:{button:?}"));
    }

    fn on_mouseup(&self, button: MouseButton) {
        self.record(&format!("mouseup:{button:?}"));
    }

    fn on_mouseenter(&self) {
        self.record("mouseenter");
    }

    fn on_mouseleave(&self) {
        self.record("mouseleave");
    }

    fn on_mousemove(&self, x: f32, y: f32) {
        self.record(&format!("mousemove:{x:.0},{y:.0}"));
    }

    fn on_keydown(&self, info: KeyInfo) {
        self.record(&format!("keydown:{}", info.key));
    }

    fn on_keyup(&self, info: KeyInfo) {
        self.record(&format!("keyup:{}", info.key));
    }

    fn on_explicit_click(&self) {
        self.record("explicit");
    }

    fn on_agree_click(&self) {
        self.record("agree-click");
    }

    fn on_flagged_click(&self) {
        self.record("flagged-click");
    }

    fn tooltip_show(&self) {
        self.set_show_tooltip(true);
    }

    fn tooltip_hide(&self) {
        self.set_show_tooltip(false);
    }

    fn open_dialog(&self) {
        self.set_dialog_open(true);
    }

    fn close_dialog(&self) {
        self.set_dialog_open(false);
    }

    fn on_submit(&self) {
        self.set_submitted(self.submitted() + 1);
        self.record("submit");
    }

    fn on_gallery_scroll(&self, info: ScrollInfo) {
        self.set_scroll_count(self.scroll_count() + 1);
        self.record(&format!("scroll:x={:.0},y={:.0}", info.x, info.y));
    }

    fn on_toast(&self) {
        light_fw_ui::show_toast("Событие обработано", 5000);
        self.record("toast");
    }
}

// `cfg(test)` обязателен: без него модуль компилируется в обычную lib-сборку,
// где `#[test]`-функции мёртвый код (dead_code + unused_import под -D warnings).
#[cfg(all(test, feature = "runtime-templates"))]
mod runtime_contract {
    use super::WidgetsGallery;
    use light_fw::{Component, vdom::VElement};

    /// Узел по `aria-label`; паникует с понятным сообщением, если не найден.
    fn find_by_aria_label<'a>(tree: &'a VElement, label: &str) -> &'a VElement {
        tree.descendants()
            .find(|n| n.attr("aria-label") == Some(label))
            .expect(
                "узел aria-label=\"{label}\" не найден: runtime-дерево не собралось — \
                 проверь CWD (запускай тесты из examples/widgets-gallery)",
            )
    }

    /// Ключи runtime-дерева — имена обработчиков (или явный `key`, если задан).
    #[test]
    fn runtime_keys_are_handler_names() {
        let app = WidgetsGallery::new();
        let tree = app.render();

        let pairs: &[(&str, &str)] = &[
            ("ev-click", "on_click"),
            ("ev-dblclick", "on_dblclick"),
            ("ev-mousedown", "on_mousedown"),
            ("ev-mouseup", "on_mouseup"),
            ("ev-hover", "on_mouseenter"),
            ("ev-mousemove", "on_mousemove"),
            ("ev-key", "on_keydown"),
            ("ev-explicit", "explicit-key"),
            ("scroll-panel", "on_gallery_scroll"),
        ];
        for (label, expected_key) in pairs {
            let node = find_by_aria_label(&tree, label);
            assert_eq!(
                node.key, *expected_key,
                "aria-label=\"{label}\": ключ должен быть \"{expected_key}\""
            );
        }
    }

    /// У узлов сохраняются `data-event-*` для каждого обработчика.
    #[test]
    fn data_event_attrs_are_present() {
        let app = WidgetsGallery::new();
        let tree = app.render();

        let hover = find_by_aria_label(&tree, "ev-hover");
        assert_eq!(hover.attr("data-event-enter"), Some("on_mouseenter"));
        assert_eq!(hover.attr("data-event-leave"), Some("on_mouseleave"));

        let key = find_by_aria_label(&tree, "ev-key");
        assert_eq!(key.attr("data-event-keydown"), Some("on_keydown"));
        assert_eq!(key.attr("data-event-keyup"), Some("on_keyup"));

        let panel = find_by_aria_label(&tree, "scroll-panel");
        assert_eq!(panel.attr("data-event-scroll"), Some("on_gallery_scroll"));
        assert_eq!(panel.attr("overflow"), Some("auto"));
    }

    /// Форма: `v-model` и `@click` живут на одном узле (data-атрибут + ключ).
    #[test]
    fn form_leaf_keeps_vmodel_and_click() {
        let app = WidgetsGallery::new();
        let tree = app.render();

        let agree = find_by_aria_label(&tree, "field-agree");
        assert_eq!(agree.attr("data-v-model"), Some("agree"));
        assert_eq!(agree.key, "on_agree_click");

        let flagged = find_by_aria_label(&tree, "field-flagged");
        assert_eq!(flagged.attr("data-v-model"), Some("flagged"));
        assert_eq!(flagged.key, "on_flagged_click");
    }

    /// Дефолты полей стабильны.
    #[test]
    fn defaults_are_stable() {
        let app = WidgetsGallery::new();
        assert_eq!(app.plan(), "free");
        assert_eq!(app.city(), "msk");
        assert_eq!(app.last_event(), "");
        assert_eq!(app.event_count(), 0);
        assert_eq!(app.scroll_count(), 0);
    }
}
