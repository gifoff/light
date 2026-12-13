#[allow(clippy::module_inception)]
mod tests {
    use crate::layout::base::Rect;
    use crate::layout::coalesce_regions;
    use crate::layout::{Layout, PlacedNode, TextMetrics};
    use crate::vdom::{ButtonType, Edges, NodeKind, Overflow, Position, Size, Style, VElement};

    struct StubMetrics;

    impl TextMetrics for StubMetrics {
        fn measure(&self, text: &str, _size: f32) -> (f32, f32) {
            (text.chars().count() as f32 * 8.0, 16.0)
        }
    }

    fn vcol(key: &'static str, children: Vec<VElement>) -> VElement {
        VElement::container(key, NodeKind::Column, children)
    }

    fn vtext(key: &'static str, content: &str) -> VElement {
        VElement::leaf(
            key,
            NodeKind::Text {
                content: content.to_owned(),
            },
        )
    }

    fn long_text(key: &'static str, content: &str, width: Size) -> VElement {
        let s = Style {
            width,
            ..Style::default()
        };
        vtext(key, content).with_style(s)
    }

    /// Абсолютный контейнер (как <dialog>): padding 16, border 2, короткий
    /// заголовок и тело. `width` — ширина контейнера (`Auto` или явная).
    fn dialog_with_body(body: VElement, width: Size) -> VElement {
        let title = vtext("title", "Short");
        let dialog_style = Style {
            position: Position::Absolute,
            width,
            height: Size::Auto,
            padding: Edges::all(16.0),
            border_size: 2.0,
            abs_left: 50.0,
            abs_top: 50.0,
            ..Style::default()
        };
        let dialog = VElement::container("dialog", NodeKind::Custom("dialog"), vec![title, body])
            .with_style(dialog_style);
        VElement::container("root", NodeKind::Window, vec![dialog])
    }

    /// Тело диалога: колонка (padding 10) с длинным текстом `width=100%`
    /// (как в runtime-шаблоне) и кнопкой — не «текстовый контейнер», поэтому до
    /// фикса раскладывалась по нулевой ширине (текст по одному символу в строке).
    fn dialog_body() -> VElement {
        let bs = Style {
            padding: Edges::all(10.0),
            ..Style::default()
        };
        vcol(
            "body",
            vec![
                long_text(
                    "body-text",
                    "A long piece of dialog text that wraps across the body",
                    Size::Percent(100.0),
                ),
                vbutton("btn", "OK"),
            ],
        )
        .with_style(bs)
    }

    /// Кнопка (упрощённый Button): по max-content.
    fn vbutton(key: &'static str, label: &str) -> VElement {
        VElement::container(
            key,
            NodeKind::Button {
                disabled: false,
                button_type: ButtonType::Button,
            },
            vec![vtext("btn-text", label)],
        )
    }

    #[test]
    fn absolute_container_auto_width_sizes_to_children_max_content() {
        // Абсолютный контейнер с авто-шириной (как <dialog>): ширина считается
        // по max-content детей, а блок-дети (колонка-тело) растягиваются на
        // ширину контента. До фикса тело (колонка с текстом + кнопкой)
        // раскладывалось по нулевой ширине: текст шёл по одному символу в
        // строку, а контейнер определял ширину только по заголовку.
        let root = dialog_with_body(dialog_body(), Size::Auto);
        let layout = Layout::build(&root, (480.0, 320.0), &StubMetrics);
        let dialog = layout.rect_of("dialog").unwrap();
        let title = layout.rect_of("title").unwrap();
        let body = layout.rect_of("body").unwrap();

        // Тело имеет положительную ширину (до фикса было w=0).
        assert!(body.w > 0.0, "body width should be > 0, got {}", body.w);
        // Тело растянуто на ширину контента диалога (padding 16 + border 2).
        let content_w = dialog.w - 2.0 * 16.0 - 2.0 * 2.0;
        assert_eq!(
            body.w, content_w,
            "body w={} != dialog content width {}",
            body.w, content_w
        );
        // Контейнер не уже тела.
        assert!(
            dialog.w >= body.w,
            "dialog w={} < body w={}",
            dialog.w,
            body.w
        );
        // Тело не уже заголовка.
        assert!(body.w >= title.w, "body w={} < title w={}", body.w, title.w);
    }

    #[test]
    fn absolute_container_explicit_width_stretches_body_to_content_width() {
        // Абсолютный контейнер с явной шириной: тело должно растягиваться
        // на ширину контента заданной ширины (padding 16 + border 2).
        let root = dialog_with_body(dialog_body(), Size::Px(300.0));
        let layout = Layout::build(&root, (480.0, 320.0), &StubMetrics);
        let dialog = layout.rect_of("dialog").unwrap();
        let body = layout.rect_of("body").unwrap();

        assert_eq!(dialog.w, 300.0, "dialog w={}", dialog.w);
        let content_w = dialog.w - 2.0 * 16.0 - 2.0 * 2.0;
        assert_eq!(
            body.w, content_w,
            "body w={} != content width of given width {}",
            body.w, content_w
        );
    }

    #[test]
    fn coalesces_overlapping_regions() {
        let regions = vec![
            Rect::new(0.0, 0.0, 10.0, 10.0),
            Rect::new(5.0, 5.0, 20.0, 20.0),
            Rect::new(40.0, 40.0, 5.0, 5.0),
        ];
        let merged = coalesce_regions(regions);
        assert_eq!(merged.len(), 2);
        assert!(merged.contains(&Rect::new(0.0, 0.0, 25.0, 25.0)));
        assert!(merged.contains(&Rect::new(40.0, 40.0, 5.0, 5.0)));
    }

    #[test]
    fn coalesces_union_induced_overlaps() {
        let regions = vec![
            Rect::new(0.0, 0.0, 10.0, 10.0),
            Rect::new(20.0, 0.0, 10.0, 10.0),
            Rect::new(5.0, 5.0, 20.0, 3.0),
        ];
        let merged = coalesce_regions(regions);
        assert_eq!(merged, vec![Rect::new(0.0, 0.0, 30.0, 10.0)]);
    }

    #[test]
    fn drops_empty_regions() {
        assert!(coalesce_regions(vec![Rect::new(0.0, 0.0, 0.0, 10.0)]).is_empty());
    }

    /// Раскладка для тестов `ancestor_keys`/`nearest_ancestor`/`first_scrollable`:
    /// корень с двумя колонками — «row-1.0» (с текстом) и «scroll-pane» (скролл-
    /// контейнер с вложенной колонкой, чей контент (8 строк) выше его высоты —
    /// вертикальное переполнение).
    fn scroll_fixture() -> VElement {
        let row = vcol("row-1.0", vec![vtext("row-1.0.0", "Ряд")]);
        // 8 строк текста: 8*16 + 7*6 (SPACING) = 170px > высоты контейнера (100).
        let lines = vec![
            vtext("inner.0", "Линия"),
            vtext("inner.1", "Линия"),
            vtext("inner.2", "Линия"),
            vtext("inner.3", "Линия"),
            vtext("inner.4", "Линия"),
            vtext("inner.5", "Линия"),
            vtext("inner.6", "Линия"),
            vtext("inner.7", "Линия"),
        ];
        let inner = vcol("inner", lines);
        let mut pane = vcol("scroll-pane", vec![inner]);
        pane.style = Style {
            width: Size::Px(200.0),
            height: Size::Px(100.0),
            overflow_y: Overflow::Auto,
            ..Style::default()
        };
        VElement::container("", NodeKind::Window, vec![row, pane])
    }

    /// ТЗ 0.23.0: `ancestor_keys` идёт по дереву раскладки, а не по строковому
    /// виду ключей. Прямой ребёнок корня не имеет предков, даже если его ключ —
    /// «префикс» другого ключа (`row-1.0` vs `row-1`).
    #[test]
    fn ancestor_keys_walk_tree_not_string_prefix() {
        let layout = Layout::build(&scroll_fixture(), (480.0, 320.0), &StubMetrics);
        // Прямой ребёнок корня: нет предков (строковая реализация ошибочно
        // вернула бы "row-1" по префиксу ключа).
        assert_eq!(layout.ancestor_keys("row-1.0"), Vec::<&'static str>::new());
        // Вложенный текст: единственный предок "row-1.0".
        assert_eq!(layout.ancestor_keys("row-1.0.0"), vec!["row-1.0"]);
        // Две вложенности: предки от ближайшего к корню.
        assert_eq!(
            layout.ancestor_keys("inner.0"),
            vec!["inner", "scroll-pane"]
        );
        // Неизвестный ключ: пусто.
        assert_eq!(layout.ancestor_keys("missing"), Vec::<&'static str>::new());
    }

    /// ТЗ 0.23.0: `nearest_ancestor` находит ближайший узел, для которого
    /// предикат истинен, идя от самого узла к корню.
    #[test]
    fn nearest_ancestor_returns_closest_scrollable() {
        let layout = Layout::build(&scroll_fixture(), (480.0, 320.0), &StubMetrics);
        let is_scrollable = |n: &PlacedNode| {
            (n.overflow_x.scrollable() && n.max_scroll_x() > 0.5)
                || (n.overflow_y.scrollable() && n.max_scroll_y() > 0.5)
        };
        // Ближайший прокручиваемый предок текста — контейнер "scroll-pane".
        assert_eq!(
            layout.nearest_ancestor("inner.0", is_scrollable),
            Some("scroll-pane")
        );
        // У текста из "row-1.0" нет прокручиваемых предков.
        assert_eq!(layout.nearest_ancestor("row-1.0.0", is_scrollable), None);
        // Неизвестный ключ — None.
        assert_eq!(layout.nearest_ancestor("missing", is_scrollable), None);
    }

    /// ТЗ 0.23.0: `first_scrollable` возвращает сам узел или ближайший
    /// прокручиваемый предок (корень не учитывается).
    #[test]
    fn first_scrollable_resolves_to_container() {
        let layout = Layout::build(&scroll_fixture(), (480.0, 320.0), &StubMetrics);
        // Прокручиваемый предок текста — сам контейнер.
        assert_eq!(
            layout.first_scrollable("inner.0").map(|n| n.key),
            Some("scroll-pane")
        );
        // У "row-1.0" нет прокручиваемых предков.
        assert!(layout.first_scrollable("row-1.0").is_none());
    }
}
