#[allow(clippy::module_inception)]
#[cfg(test)]
mod tests {
    //! Юнит-тесты ТЗ 0.16.0: сериализаторы `TREE`/`LAYOUT`, поиск `FIND`,
    //! и кодирование `SHOT`.

    use crate::devtools::*;
    use light_vdom::layout::{Layout, TextMetrics};
    use light_vdom::{ButtonType, NodeKind, VElement};

    /// Заглушка метрик текста: фиксированная ширина/высота (для тестов
    /// раскладки не важно — важны ключи и иерархия узлов).
    struct StubMetrics;
    impl TextMetrics for StubMetrics {
        fn measure(&self, _text: &str, font_size: f32) -> (f32, f32) {
            (font_size * 4.0, font_size * 1.5)
        }
    }

    /// Дерево для тестов: `window > div > [button "+1", text "Count"]`.
    fn sample_tree() -> VElement {
        VElement::container(
            "0",
            NodeKind::Window,
            vec![
                VElement::container(
                    "0.0",
                    NodeKind::Column,
                    vec![
                        VElement::container(
                            "0.0.0",
                            NodeKind::Button {
                                disabled: false,
                                button_type: ButtonType::default(),
                            },
                            vec![
                                VElement::leaf(
                                    "0.0.0.0",
                                    NodeKind::Text {
                                        content: "+1".to_owned(),
                                    },
                                )
                                .with_tag("span"),
                            ],
                        )
                        .with_tag("button"),
                        VElement::leaf(
                            "0.1",
                            NodeKind::Text {
                                content: "Count".to_owned(),
                            },
                        ),
                    ],
                )
                .with_tag("div"),
            ],
        )
        .with_tag("window")
        .with_window(light_vdom::component::WindowConfig::default())
    }

    /// `TREE`: текстовые узлы несут `text`, контейнеры — `tag` и пустой `text`.
    #[test]
    fn serialize_tree_shape() {
        let v = serialize_tree(&sample_tree());
        assert_eq!(v["key"], "0");
        assert_eq!(v["tag"], serde_json::json!("window"));
        assert_eq!(v["text"], serde_json::Value::Null);
        let div = &v["children"][0];
        assert_eq!(div["key"], "0.0");
        assert_eq!(div["tag"], serde_json::json!("div"));
        let button = &div["children"][0];
        assert_eq!(button["tag"], serde_json::json!("button"));
        // Кнопка — контейнер: собственный text = null (подпись — в потомках).
        assert_eq!(button["text"], serde_json::Value::Null);
        let text = &div["children"][1];
        assert_eq!(text["text"], serde_json::json!("Count"));
        assert_eq!(text["tag"], serde_json::Value::Null);
    }

    /// `LAYOUT`: плоское дерево с rect, children по индексу, tag из VDOM.
    #[test]
    fn serialize_layout_shape() {
        let tree = sample_tree();
        let layout = Layout::build(&tree, (400.0, 300.0), &StubMetrics);
        let v = serialize_layout(&layout, Some(&tree));
        assert_eq!(v["key"], "0");
        assert_eq!(v["tag"], serde_json::json!("window"));
        // Корень занимает весь viewport.
        assert_eq!(v["w"], 400.0);
        assert_eq!(v["h"], 300.0);
        assert!(v["x"].is_number());
        assert!(v["y"].is_number());
        assert!(!v["children"].as_array().unwrap().is_empty());
    }

    /// `FIND` по тегу + тексту кнопки: возвращает key и rect.
    #[test]
    fn find_element_by_tag_and_text() {
        let tree = sample_tree();
        let layout = Layout::build(&tree, (400.0, 300.0), &StubMetrics);
        let res = find_element(&tree, Some(&layout), r#"{"tag":"button","text":"+1"}"#)
            .expect("button found");
        assert_eq!(res["key"], "0.0.0");
        assert_eq!(res["tag"], serde_json::json!("button"));
        assert!(res["rect"]["w"].is_number());
    }

    /// `FIND` по атрибуту.
    #[test]
    fn find_element_by_attr() {
        let mut tree = sample_tree();
        // Добавляем атрибут на кнопку.
        if let Some(div) = tree.children.get_mut(0)
            && let Some(btn) = div.children.get_mut(0)
        {
            btn.attrs.push(("class", "btn".to_owned()));
        }
        let res = find_element(&tree, None, r#"{"tag":"button","attr":{"class":"btn"}}"#)
            .expect("found by attr");
        assert_eq!(res["key"], "0.0.0");
    }

    /// ТЗ 0.25.0 S2.2: `attrs` — всегда объект `{name: value}` (пустой — `{}`),
    /// включает атрибуты узла.
    #[test]
    fn serialize_tree_includes_attrs_object() {
        let tree = sample_tree().with_attr("role", "window");
        let v = serialize_tree(&tree);
        assert_eq!(v["attrs"], serde_json::json!({"role": "window"}));
        let div = &v["children"][0];
        assert_eq!(div["attrs"], serde_json::json!({}));
    }

    /// ТЗ 0.25.0 S2.2: `Select` в `TREE` — value/disabled/options с адресами
    /// `<select_key>#option:<i>` и `selected = option.value == value`.
    #[cfg(feature = "elements-select")]
    #[test]
    fn serialize_tree_select_options() {
        use light_vdom::vdom::SelectOption;
        let select = VElement::leaf(
            "sel",
            NodeKind::Select {
                value: "b".to_owned(),
                options: vec![
                    SelectOption {
                        label: "Альфа".to_owned(),
                        value: "a".to_owned(),
                    },
                    SelectOption {
                        label: "Бета".to_owned(),
                        value: "b".to_owned(),
                    },
                ],
                disabled: false,
            },
        )
        .with_tag("select");
        let root = VElement::container("0", NodeKind::Window, vec![select]).with_tag("window");
        let v = serialize_tree(&root);
        let sel = &v["children"][0];
        assert_eq!(sel["key"], "sel");
        assert_eq!(sel["value"], "b");
        assert_eq!(sel["disabled"], false);
        let options = sel["options"].as_array().expect("options array");
        assert_eq!(options.len(), 2);
        assert_eq!(options[0]["index"], 0);
        assert_eq!(options[0]["key"], "sel#option:0");
        assert_eq!(options[0]["label"], "Альфа");
        assert_eq!(options[0]["value"], "a");
        assert_eq!(options[0]["selected"], false);
        assert_eq!(options[1]["key"], "sel#option:1");
        assert_eq!(options[1]["selected"], true);
    }

    /// ТЗ 0.25.0 S2.2: `FIND` находит опцию `<select>` по label/attr и
    /// возвращает `{key, tag:"option", value, selected, rect:<select rect>}`.
    #[cfg(feature = "elements-select")]
    #[test]
    fn find_element_select_option() {
        use light_vdom::vdom::SelectOption;
        let select = VElement::leaf(
            "sel",
            NodeKind::Select {
                value: "b".to_owned(),
                options: vec![
                    SelectOption {
                        label: "Альфа".to_owned(),
                        value: "a".to_owned(),
                    },
                    SelectOption {
                        label: "Бета".to_owned(),
                        value: "b".to_owned(),
                    },
                ],
                disabled: false,
            },
        )
        .with_tag("select");
        let root = VElement::container("0", NodeKind::Window, vec![select]).with_tag("window");
        let layout = Layout::build(&root, (400.0, 300.0), &StubMetrics);
        let select_rect = layout.node("sel").expect("select laid out").rect;

        let by_text = find_element(&root, Some(&layout), r#"{"tag":"option","text":"Бета"}"#)
            .expect("option by text");
        assert_eq!(by_text["key"], "sel#option:1");
        assert_eq!(by_text["tag"], "option");
        assert_eq!(by_text["value"], "b");
        assert_eq!(by_text["selected"], true);
        assert_eq!(by_text["rect"]["w"], serde_json::json!(select_rect.w));
        assert_eq!(by_text["rect"]["h"], serde_json::json!(select_rect.h));

        let by_attr = find_element(&root, None, r#"{"tag":"option","attr":{"value":"a"}}"#)
            .expect("option by attr");
        assert_eq!(by_attr["key"], "sel#option:0");
        assert_eq!(by_attr["value"], "a");
        assert_eq!(by_attr["selected"], false);

        assert!(
            find_element(&root, None, r#"{"tag":"option","text":"Нет"}"#).is_none(),
            "no matching option"
        );
    }

    /// ТЗ 0.25.0 S2.3: `FIND` по точному `key`, по `role` (атрибут и
    /// семантическая роль из a11y-таблицы) и по поддереву `within`
    /// (включая сам узел; несуществующий `within` → `None`).
    #[test]
    fn find_element_by_key_role_and_within() {
        let mut tree = sample_tree();
        // Явный role-атрибут на текстовом узле "Count".
        if let Some(div) = tree.children.get_mut(0)
            && let Some(text) = div.children.get_mut(1)
        {
            text.attrs.push(("role", "tab".to_owned()));
        }
        let by_key = find_element(&tree, None, r#"{"key":"0.0.0"}"#).expect("key");
        assert_eq!(by_key["key"], "0.0.0");
        assert_eq!(by_key["tag"], serde_json::json!("button"));
        assert!(find_element(&tree, None, r#"{"key":"missing"}"#).is_none());

        // Семантическая роль кнопки (NodeKind::Button → button).
        let by_role = find_element(&tree, None, r#"{"role":"button"}"#).expect("role button");
        assert_eq!(by_role["key"], "0.0.0");
        // Явный role="tab" важнее семантической роли.
        let by_attr_role = find_element(&tree, None, r#"{"role":"tab"}"#).expect("role tab attr");
        assert_eq!(by_attr_role["key"], "0.1");
        // Неизвестная роль — нет совпадений.
        assert!(find_element(&tree, None, r#"{"role":"nope"}"#).is_none());

        // within: внутри поддерева кнопки — кнопка не найдена, а её
        // текстовая подпись найдена; снаружи (внутри "0.1") — не найдена.
        assert!(
            find_element(&tree, None, r#"{"key":"0.0.0","within":"0.1"}"#).is_none(),
            "узел вне within"
        );
        assert!(find_element(&tree, None, r#"{"key":"0.0.0","within":"nope"}"#).is_none());
        let within_self =
            find_element(&tree, None, r#"{"key":"0.0.0","within":"0.0.0"}"#).expect("сам узел");
        assert_eq!(within_self["key"], "0.0.0");
        let within_subtree =
            find_element(&tree, None, r#"{"role":"button","within":"0.0"}"#).expect("в div");
        assert_eq!(within_subtree["key"], "0.0.0");
        // Сочетание с tag/text/attr.
        let combo = find_element(
            &tree,
            None,
            r#"{"tag":"button","text":"+1","role":"button","key":"0.0.0","within":"0"}"#,
        )
        .expect("combo");
        assert_eq!(combo["key"], "0.0.0");
    }

    /// `FIND` с `tag`+`text` — AND: текст другого узла не подходит
    /// для кнопки, хотя текст сам по себе найден.
    #[test]
    fn find_element_tag_and_text_are_and() {
        let tree = sample_tree();
        assert!(
            find_element(&tree, None, r#"{"tag":"button","text":"Count"}"#).is_none(),
            "tag button + text Count must not match (AND, not replace)"
        );
        assert!(
            find_element(&tree, None, r#"{"tag":"div","text":"+1"}"#).is_none(),
            "tag div + text +1 must not match"
        );
        assert_eq!(
            find_element(&tree, None, r#"{"text":"+1"}"#).map(|v| v["key"].clone()),
            Some(serde_json::json!("0.0.0"))
        );
        assert_eq!(
            find_element(&tree, None, r#"{"tag":"button"}"#).map(|v| v["key"].clone()),
            Some(serde_json::json!("0.0.0"))
        );
    }

    /// `FIND` без совпадения → `None`; невалидный JSON → `None`.
    #[test]
    fn find_element_no_match_and_bad_json() {
        let tree = sample_tree();
        assert!(
            find_element(&tree, None, r#"{"tag":"input"}"#).is_none(),
            "no <input> in tree"
        );
        assert!(
            find_element(&tree, None, "not-json").is_none(),
            "bad json -> None"
        );
    }

    /// `SHOT`: выход начинается с `base64:` и декодируется в PNG-заголовок.
    #[cfg(feature = "devtools")]
    #[test]
    fn encode_screenshot_is_png_base64() {
        // 2x1 RGBA8.
        let buf: Vec<u8> = vec![255, 0, 0, 255, 0, 255, 0, 255];
        let out = encode_screenshot(&buf, 2, 1);
        let b64 = out.strip_prefix("base64:").expect("base64: prefix");
        use base64::Engine as _;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .expect("decodes");
        // PNG-магический байт-паттерн.
        assert_eq!(
            &bytes[0..8],
            &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]
        );
    }

    /// `needs_redraw`: read-only команды (`Tree`/`LayoutCmd`/`Find`/`SaveState`/
    /// `SaveAll`) и `Shutdown` не требуют перерисовочного прохода; мутающие
    /// команды (`Click`/`SetState`/`Type`/`Wheel`/`MoveEnter`) — требуют.
    #[test]
    fn needs_redraw_classification() {
        let (tx, _rx) = std::sync::mpsc::channel::<Option<String>>();
        assert!(!DevToolsCommand::Tree { response_tx: tx }.needs_redraw());

        let (tx, _rx) = std::sync::mpsc::channel::<Option<String>>();
        assert!(!DevToolsCommand::LayoutCmd { response_tx: tx }.needs_redraw());

        let (tx, _rx) = std::sync::mpsc::channel::<Option<String>>();
        assert!(
            !DevToolsCommand::Find {
                query: r#"{"tag":"button"}"#.to_owned(),
                response_tx: tx,
            }
            .needs_redraw()
        );

        assert!(!DevToolsCommand::SaveState.needs_redraw());

        let (tx, _rx) = std::sync::mpsc::channel::<bool>();
        assert!(!DevToolsCommand::SaveAll { response_tx: tx }.needs_redraw());

        assert!(!DevToolsCommand::Shutdown.needs_redraw());

        // Мутающие: true.
        let (tx, _rx) = std::sync::mpsc::channel::<bool>();
        assert!(
            DevToolsCommand::Click {
                key: "btn".to_owned(),
                response_tx: tx,
            }
            .needs_redraw()
        );

        let (tx, _rx) = std::sync::mpsc::channel::<bool>();
        assert!(
            DevToolsCommand::SetState {
                field: "count".to_owned(),
                value: serde_json::json!(1),
                response_tx: tx,
            }
            .needs_redraw()
        );

        let (tx, _rx) = std::sync::mpsc::channel::<Option<String>>();
        assert!(
            DevToolsCommand::Type {
                key: "inp".to_owned(),
                text: "x".to_owned(),
                response_tx: tx,
            }
            .needs_redraw()
        );

        let (tx, _rx) = std::sync::mpsc::channel::<Option<String>>();
        assert!(
            DevToolsCommand::Wheel {
                key: "tbl".to_owned(),
                dx: 0.0,
                dy: 1.0,
                response_tx: tx,
            }
            .needs_redraw()
        );

        let (tx, _rx) = std::sync::mpsc::channel::<bool>();
        assert!(
            DevToolsCommand::MoveEnter {
                key: "btn".to_owned(),
                response_tx: tx,
            }
            .needs_redraw()
        );
    }
}
