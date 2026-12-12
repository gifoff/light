//! Демо иконок: реактивная смена иконки по клику.
//!
//! `<icon :name="icon_name" />` — динамическая привязка `:name` (работает в
//! dev и release одинаково, см. PHASE4-00b). Клик по кнопке циклично меняет
//! иконку.
use light_fw::prelude::*;
use light_fw_icons as _; // linkme: регистрация <icon> (нужна и тестовому бинарнику)

#[template("templates/app.html")]
#[proxy]
pub struct IconsApp {
    #[default("user".to_owned())]
    icon_name: String,
    #[default(0)]
    clicks: i64,
}

impl IconsApp {
    /// next() — клик по кнопке: циклически меняет иконку.
    pub fn next(&self) -> bool {
        const NAMES: [&str; 4] = ["user", "search", "heart", "bell"];
        // +1: первый клик обязан сменить «user» на «search» (иначе скриншот
        // «до/после» совпадёт и доказательство будет недействительным).
        let i = ((self.clicks() + 1) as usize) % NAMES.len();
        self.set_icon_name(NAMES[i].to_owned());
        self.set_clicks(self.clicks() + 1);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use light_fw::vdom::{NodeKind, VElement};

    /// Собирает все узлы дерева (включая сам) в порядок обхода в глубину.
    fn collect(node: &VElement, out: &mut Vec<VElement>) {
        out.push(node.clone());
        for child in &node.children {
            collect(child, out);
        }
    }

    /// Первичные текстовые узлы дерева в порядок обхода.
    fn texts_of(tree: &VElement) -> Vec<char> {
        let mut nodes = Vec::new();
        collect(tree, &mut nodes);
        nodes
            .iter()
            .filter_map(|n| match &n.kind {
                NodeKind::Text { content } => content.chars().next(),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn static_tree_contains_glyphs_size_color() {
        let app = IconsApp::new();
        // ВАЖНО: render_static(), а не render() — иначе под --all-features
        // сработает runtime-путь и тест перестанет проверять compile-time.
        let tree = app.render_static();
        let mut nodes = Vec::new();
        collect(&tree, &mut nodes);

        let texts = texts_of(&tree);
        assert!(texts.contains(&'\u{f007}'), "user: {texts:?}");
        assert!(texts.contains(&'\u{f002}'), "search: {texts:?}");
        assert!(texts.contains(&'\u{f004}'), "heart: {texts:?}");

        let colored = nodes.iter().any(|n| n.style.font_color == Some(0x2563EBFF));
        assert!(colored, "цвет #2563EB должен дойти до Text-узла");
        let sized = nodes.iter().any(|n| n.style.font_size == Some(28.0));
        assert!(sized, "size=28 должен дойти до Text-узла");

        assert!(
            nodes
                .iter()
                .any(|n| matches!(&n.kind, NodeKind::Custom(t) if *t == "icon")),
            "корень перекрашен в Custom(\"icon\")"
        );
    }

    #[test]
    fn dynamic_name_renders_new_glyph() {
        let app = IconsApp::new();
        app.set_icon_name("home".to_owned());
        // `to_json()` не сериализует текст узла (см. `VElement::to_json`),
        // поэтому проверяем непосредственно дерево, а не JSON.
        let tree = app.render_static();
        let texts = texts_of(&tree);
        assert!(texts.contains(&'\u{f015}'), "home: {texts:?}");
    }

    #[test]
    fn unknown_name_uses_placeholder() {
        let app = IconsApp::new();
        app.set_icon_name("no-such-icon".to_owned());
        let tree = app.render_static();
        let texts = texts_of(&tree);
        assert!(texts.contains(&'\u{25A1}'), "{texts:?}");
    }
}
