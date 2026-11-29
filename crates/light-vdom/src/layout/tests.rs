#[allow(clippy::module_inception)]
mod tests {
    use crate::layout::base::Rect;
    use crate::layout::coalesce_regions;
    use crate::layout::{Layout, TextMetrics};
    use crate::vdom::{ButtonType, Edges, NodeKind, Position, Size, Style, VElement};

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
}
