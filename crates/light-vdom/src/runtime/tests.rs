mod custom_smoke_tests {
    use crate::component::Component;
    use crate::runtime::custom::{drain_custom_instances, store_custom_instance};
    use crate::runtime::parse::build_custom_element;
    use crate::vdom::{NodeKind, VElement, intern_key};

    /// Тестовый компонент без полей и реактивности.
    struct NullComponent;
    impl Component for NullComponent {
        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }

        fn render(&self) -> VElement {
            VElement::container(intern_key(""), NodeKind::Column, Vec::new())
        }
    }

    /// Несуществующий тег → build_custom_element возвращает None (и запись
    /// в лог через parse_fail). Публичный путь — через parse_template, но
    /// здесь проверяется именно внутренний helper.
    #[test]
    fn build_custom_unregistered_returns_none() {
        // <totally-unknown-tag> с одним текстовым дочерним узлом.
        let el = light_fw_html::Element {
            name: "totally-unknown-tag".to_string(),
            attrs: Vec::new(),
            children: vec![light_fw_html::Node::Text(vec![
                light_fw_html::Segment::Literal("hi".to_string()),
            ])],
        };
        assert!(
            build_custom_element::<NullComponent>(&el, "0", &NullComponent, None, &mut Vec::new())
                .is_none(),
            "незарегистрированный тег должен давать None"
        );
    }

    // -----------------------------------------------------------------------
    // Этап 5 — реестр custom instances: store → drain roundtrip
    // -----------------------------------------------------------------------

    /// Фиктивный элемент, который не делает ничего в on_event.
    struct NoopCustom;
    impl crate::plugins::CustomElement for NoopCustom {
        fn tag(&self) -> &'static str
        where
            Self: Sized,
        {
            "noop-custom"
        }
        fn render(&self, _attrs: &[(&'static str, String)], _children: &[VElement]) -> VElement {
            VElement::leaf(intern_key(""), NodeKind::Custom("noop-custom"))
        }
    }

    /// `store_custom_instance` кладёт экземпляр под ключом, а
    /// `drain_custom_instances` выносит его обратно (очищая карту).
    ///
    /// Это unit-тест на сам реестр (без оконного бэкенда): проверка того,
    /// что `build_custom_element` действительно сохраняет инстанс, а
    /// `WindowState::redraw` сможет его забрать через drain.
    #[test]
    fn stage5_store_then_drain_roundtrip() {
        // Очистим карту от записей других тестов (тесты крутятся в одном
        // процессе, thread-local общий).
        let _ = drain_custom_instances();

        store_custom_instance("0.1", Box::new(NoopCustom));
        store_custom_instance("0.2", Box::new(NoopCustom));

        let drained = drain_custom_instances();
        assert_eq!(drained.len(), 2, "две записи должны быть в карте");
        assert!(drained.contains_key("0.1"), "ключ 0.1 обязан быть");
        assert!(drained.contains_key("0.2"), "ключ 0.2 обязан быть");
        // Тег можно проверить через downcast.
        let inst = &drained["0.1"];
        assert!(
            crate::plugins::downcast_custom::<NoopCustom>(&**inst).is_some(),
            "должен быть NoopCustom"
        );

        // После drain карта пуста.
        let again = drain_custom_instances();
        assert!(again.is_empty(), "после drain карта должна быть пуста");
    }
}

// ---------------------------------------------------------------------------
// Runtime-поддержка `v-if="поле"` / `v-if="!поле"` (0.21.0, FIX 2)
// ---------------------------------------------------------------------------
mod v_if_tests {
    use crate::component::Component;
    use crate::runtime::parse::{build_element, parse_template};
    use crate::vdom::{NodeKind, VElement, intern_key};

    /// Тестовый компонент с одним булевым полем `show`:
    /// `eval_field("show")` возвращает `"true"`/`"false"` по флагу.
    struct BoolComp {
        show: bool,
    }

    impl Component for BoolComp {
        fn render(&self) -> VElement {
            VElement::container(intern_key(""), NodeKind::Column, Vec::new())
        }

        fn eval_field(&self, name: &str) -> Option<String> {
            (name == "show").then(|| self.show.to_string())
        }

        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
    }

    /// Компонент без полей: `eval_field` всегда `None` → `eval_simple`
    /// даёт пустую строку → v-if трактуется как «показывай».
    struct EmptyComp;
    impl Component for EmptyComp {
        fn render(&self) -> VElement {
            VElement::container(intern_key(""), NodeKind::Column, Vec::new())
        }
        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
    }

    fn div_with_v_if(cond: &str) -> light_fw_html::Element {
        light_fw_html::Element {
            name: "div".to_string(),
            attrs: vec![light_fw_html::Attr {
                name: "v-if".to_string(),
                value: cond.to_string(),
            }],
            children: Vec::new(),
        }
    }

    /// `v-if="show"` при `show=true` → узел строится (`Some`).
    #[test]
    fn v_if_true_builds_node() {
        let comp = BoolComp { show: true };
        let el = div_with_v_if("show");
        assert!(
            build_element::<BoolComp>(&el, "0.0", None, &comp, None, &mut Vec::new()).is_some(),
            "вложенный элемент <div v-if=\"show\"> должен существовать при show=true"
        );
    }

    /// `v-if="show"` при `show=false` → узел не строится (`None`).
    #[test]
    fn v_if_false_hides_node() {
        let comp = BoolComp { show: false };
        let el = div_with_v_if("show");
        assert!(
            build_element::<BoolComp>(&el, "0.0", None, &comp, None, &mut Vec::new()).is_none(),
            "узел с ложным v-if обязан исчезнуть (не роняя весь парсинг)"
        );
    }

    /// `v-if="!show"` при `show=true` → скрыт; при `show=false` → видим.
    #[test]
    fn v_if_negation_toggles() {
        let hidden = BoolComp { show: true };
        let el = div_with_v_if("!show");
        assert!(
            build_element::<BoolComp>(&el, "0.0", None, &hidden, None, &mut Vec::new()).is_none(),
            "!show при show=true должно скрывать"
        );
        let shown = BoolComp { show: false };
        assert!(
            build_element::<BoolComp>(&el, "0.0", None, &shown, None, &mut Vec::new()).is_some(),
            "!show при show=false должно показывать"
        );
    }

    /// Нераспознанное поле (метод/пустое значение) → «показывай», узел на месте.
    #[test]
    fn v_if_unknown_field_defaults_visible() {
        let comp = EmptyComp;
        let el = div_with_v_if("some_field");
        assert!(
            build_element::<EmptyComp>(&el, "0.0", None, &comp, None, &mut Vec::new()).is_some(),
            "непонятное простое имя в runtime не должно прятать узел (compile-time: показать)"
        );
    }

    /// Выражение в `v-if` (`some_method()`) → откат на static (`None`),
    /// не «показывай» и не «скрывай».
    #[test]
    fn v_if_expression_falls_back_to_static() {
        let comp = EmptyComp;
        let el = div_with_v_if("some_method()");
        assert!(
            build_element::<EmptyComp>(&el, "0.0", None, &comp, None, &mut Vec::new()).is_none(),
            "выражение в v-if → None (откат на статическое дерево)"
        );
    }

    /// Выражение в `v-if` (`count > 0`) → откат на static (`None`).
    #[test]
    fn v_if_comparison_expression_falls_back_to_static() {
        let comp = BoolComp { show: true };
        let el = div_with_v_if("count > 0");
        assert!(
            build_element::<BoolComp>(&el, "0.0", None, &comp, None, &mut Vec::new()).is_none(),
            "выражение с оператором в v-if → None (откат на статическое дерево)"
        );
    }

    /// Dotted path в `v-if` (`state.count`) → откат на static (`None`).
    #[test]
    fn v_if_dotted_path_falls_back_to_static() {
        let comp = BoolComp { show: true };
        let el = div_with_v_if("state.count");
        assert!(
            build_element::<BoolComp>(&el, "0.0", None, &comp, None, &mut Vec::new()).is_none(),
            "dotted path в v-if → None (откат на статическое дерево)"
        );
    }

    /// Компонент с числовым полем `count` — для S2-тестов выражений.
    struct CountComp {
        count: i64,
    }

    impl Component for CountComp {
        fn render(&self) -> VElement {
            VElement::container(intern_key(""), NodeKind::Column, Vec::new())
        }

        fn eval_field(&self, name: &str) -> Option<String> {
            (name == "count").then(|| self.count.to_string())
        }

        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
    }

    /// S2 (0.24.0): `v-if="count > 0"` — сложное выражение интерпретируется;
    /// при count=5 узел строится.
    #[test]
    fn v_if_expression_true_builds_node() {
        let comp = CountComp { count: 5 };
        let el = div_with_v_if("count > 0");
        assert!(
            build_element::<CountComp>(&el, "0.0", None, &comp, None, &mut Vec::new()).is_some(),
            "v-if=\"count > 0\" при count=5 обязан построить узел"
        );
    }

    /// S2 (0.24.0): `v-if="count > 0"` при count=0 → узел скрывается.
    #[test]
    fn v_if_expression_false_hides_node() {
        let comp = CountComp { count: 0 };
        let el = div_with_v_if("count > 0");
        assert!(
            build_element::<CountComp>(&el, "0.0", None, &comp, None, &mut Vec::new()).is_none(),
            "v-if=\"count > 0\" при count=0 обязан скрыть узел"
        );
    }

    /// S2 (0.24.0): логическая конъюнкция в v-if.
    #[test]
    fn v_if_expression_logical_and() {
        let comp = CountComp { count: 5 };
        let el = div_with_v_if("count > 0 && count < 10");
        assert!(
            build_element::<CountComp>(&el, "0.0", None, &comp, None, &mut Vec::new()).is_some(),
            "count > 0 && count < 10 при count=5 — узел виден"
        );
        let comp = CountComp { count: 10 };
        let el = div_with_v_if("count > 0 && count < 10");
        assert!(
            build_element::<CountComp>(&el, "0.0", None, &comp, None, &mut Vec::new()).is_none(),
            "count > 0 && count < 10 при count=10 — узел скрыт"
        );
    }

    /// S2 (0.24.0): вызов метода в v-if → UnsupportedCall → откат (`None`).
    #[test]
    fn v_if_expression_call_falls_back() {
        let comp = CountComp { count: 5 };
        let el = div_with_v_if("is_home()");
        assert!(
            build_element::<CountComp>(&el, "0.0", None, &comp, None, &mut Vec::new()).is_none(),
            "вызов метода в v-if → None (откат на статическое дерево)"
        );
    }

    /// S2 (0.24.0): неизвестное поле в сложном выражении → откат (`None`).
    #[test]
    fn v_if_expression_unknown_field_falls_back() {
        let comp = CountComp { count: 5 };
        let el = div_with_v_if("nope > 0");
        assert!(
            build_element::<CountComp>(&el, "0.0", None, &comp, None, &mut Vec::new()).is_none(),
            "неизвестное поле в v-if-выражении → None (откат)"
        );
    }

    /// S2 (0.24.0): деление на ноль в v-if → откат без паники.
    #[test]
    fn v_if_expression_div_by_zero_falls_back() {
        let comp = CountComp { count: 5 };
        let el = div_with_v_if("count / 0");
        assert!(
            build_element::<CountComp>(&el, "0.0", None, &comp, None, &mut Vec::new()).is_none(),
            "деление на ноль в v-if → None без паники"
        );
    }

    /// S2 (0.24.0): `v-if="true"` — литерал интерпретируется → узел строится.
    #[test]
    fn v_if_literal_true_builds_node() {
        let comp = EmptyComp;
        let el = div_with_v_if("true");
        assert!(
            build_element::<EmptyComp>(&el, "0.0", None, &comp, None, &mut Vec::new()).is_some(),
            "v-if=\"true\" обязан построить узел"
        );
    }

    /// S2 (0.24.0): `v-if="false"` — литерал интерпретируется → узел скрыт.
    #[test]
    fn v_if_literal_false_hides_node() {
        let comp = EmptyComp;
        let el = div_with_v_if("false");
        assert!(
            build_element::<EmptyComp>(&el, "0.0", None, &comp, None, &mut Vec::new()).is_none(),
            "v-if=\"false\" обязан скрыть узел"
        );
    }

    /// S2 (0.24.0): `v-if="!true"` — инвертированный литерал → узел скрыт.
    #[test]
    fn v_if_literal_not_true_hides_node() {
        let comp = EmptyComp;
        let el = div_with_v_if("!true");
        assert!(
            build_element::<EmptyComp>(&el, "0.0", None, &comp, None, &mut Vec::new()).is_none(),
            "v-if=\"!true\" обязан скрыть узел"
        );
    }

    /// S2 (0.24.0): `v-if="null"` — не булевой результат → откат на static
    /// (`parse_template` возвращает `None`).
    #[test]
    fn v_if_null_falls_back_to_static() {
        let comp = EmptyComp;
        assert!(
            parse_template(r#"<div v-if="null"></div>"#, &comp).is_none(),
            "v-if=\"null\" → None (откат на статическое дерево)"
        );
    }

    /// S2 (0.24.0): `{{ true }}` / `{{ false }}` в тексте — литералы, а не
    /// пути: рендерятся как `true`/`false`.
    #[test]
    fn text_bool_literals_render() {
        let comp = CountComp { count: 5 };
        let root = parse_template(r#"<div>{{ true }} {{ false }}</div>"#, &comp)
            .expect("текстовые литералы true/false оцениваются в runtime");
        assert!(
            matches!(
                &root.children[0].children[0].kind,
                NodeKind::Text { content } if content == "true false"
            ),
            "текст вычислен: true false"
        );
    }

    /// S2 (0.24.0): текст `{{ count + 1 }}` вычисляется в runtime.
    #[test]
    fn text_expression_is_evaluated() {
        let comp = CountComp { count: 5 };
        let root = parse_template(r#"<div>{{ count + 1 }}</div>"#, &comp)
            .expect("текстовое выражение оценивается в runtime");
        assert_eq!(root.children[0].children.len(), 1, "один текстовый узел");
        assert!(
            matches!(
                &root.children[0].children[0].kind,
                NodeKind::Text { content } if content == "6"
            ),
            "текст вычислен: 5 + 1 = 6"
        );
    }

    /// S2 (0.24.0): `{{ null }}` в тексте → пустая строка → узел не создаётся.
    #[test]
    fn text_null_renders_empty() {
        let comp = CountComp { count: 5 };
        let root = parse_template(r#"<div>{{ null }}</div>"#, &comp)
            .expect("{{ null }} не ломает парсинг");
        assert!(
            root.children[0].children.is_empty(),
            "пустой текст не создаёт узел"
        );
    }

    /// S2 (0.24.0): деление на ноль в тексте → откат на static без паники.
    #[test]
    fn text_div_by_zero_falls_back() {
        let comp = CountComp { count: 5 };
        assert!(
            parse_template(r#"<div>{{ count / 0 }}</div>"#, &comp).is_none(),
            "деление на ноль в тексте → None (откат)"
        );
    }

    /// Интеграция через публичный путь `parse_template`.
    ///
    /// Семантика ложного v-if в runtime **на уровне всего дерева**: как и до
    /// 0.21.0 для «неподдерживаемых» конструкций, сбой любого дочернего узла
    /// (`build_children` использует `?`) переводит runtime-рендер на статическое
    /// дерево из бинарника ([`render_dynamic`](crate::runtime::parse::render_dynamic)
    /// вернёт его через fallback). Поэтому:
    ///   * условие **истинно** → runtime-рендер работает, узел остаётся;
    ///   * условие **ложно**   → runtime отдаёт `None`, и статическое дерево
    ///     (собранное compile-time с тем же значением поля) берёт управление.
    ///
    /// Это корректно: статика всегда согласована с текущим state.
    #[test]
    fn parse_template_true_keeps_node_false_skips_only_itself() {
        let tpl = r#"<div direction="horizontal"><div v-if="show"></div><div>visible</div></div>"#;

        // Истина → v-if-div и видимый сосед оба на месте (внутрь корневого div).
        let on = BoolComp { show: true };
        let root_on = parse_template(tpl, &on).expect("истинный v-if не должен выключить runtime");
        let row_on = &root_on.children[0];
        assert_eq!(
            row_on.children.len(),
            2,
            "при show=true оба дочерних div'а обязаны остаться"
        );

        // Ложь → v-if-div пропущен, видимый сосед цел (шаблон НЕ None, корень жив).
        let off = BoolComp { show: false };
        let root_off = parse_template(tpl, &off)
            .expect("ложный v-if обязан пропускать только себя, а не весь шаблон");
        let row_off = &root_off.children[0];
        assert_eq!(
            row_off.children.len(),
            1,
            "при show=false остаётся ровно один (видимый) div; v-if-div пропущен"
        );
    }

    /// Прямой тест фикса каскада (0.21.0): `v-if="false"` на одном ребёнке и
    /// видимый сосед — сосед обязан отрендериться (до фикса он выпадал вместе
    /// со всем деревом).
    #[test]
    fn v_if_false_skips_siblings_stay_rendered() {
        let comp = BoolComp { show: false };
        let root = parse_template(
            r#"<div direction="vertical"><div v-if="show"></div><button>ok</button></div>"#,
            &comp,
        )
        .expect("сосед v-if-div'а обязан рендериться");
        let col = &root.children[0];
        assert_eq!(col.children.len(), 1, "ровно один видимый элемент (button)");
        assert_eq!(
            col.children[0].tag, "button",
            "это тот самый видимый button"
        );
    }

    /// Компонент с **методом-геттером** `is_active()` (не поле):
    /// `eval_field` не знает этого имени, но `eval_bool_field` вызывает метод.
    struct MethodComp {
        active: bool,
    }

    impl MethodComp {
        fn is_active(&self) -> bool {
            self.active
        }
    }

    impl Component for MethodComp {
        fn render(&self) -> VElement {
            VElement::container(intern_key(""), NodeKind::Column, Vec::new())
        }

        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }

        // Поля: нет. Методы: is_active() — обрабатывается eval_bool_field.
        fn eval_bool_field(&self, name: &str) -> Option<bool> {
            (name == "is_active").then(|| self.is_active())
        }
    }

    /// `v-if="is_active"` при `active=true` → узел строится.
    #[test]
    fn v_if_method_true_builds_node() {
        let comp = MethodComp { active: true };
        let el = div_with_v_if("is_active");
        assert!(
            build_element::<MethodComp>(&el, "0.0", None, &comp, None, &mut Vec::new()).is_some(),
            "v-if на метод-геттер (true) обязан построить узел"
        );
    }

    /// `v-if="is_active"` при `active=false` → узел скрывается.
    #[test]
    fn v_if_method_false_hides_node() {
        let comp = MethodComp { active: false };
        let el = div_with_v_if("is_active");
        assert!(
            build_element::<MethodComp>(&el, "0.0", None, &comp, None, &mut Vec::new()).is_none(),
            "v-if на метод-геттер (false) обязан скрыть узел"
        );
    }

    /// `v-if="!is_active"` инверсия: active=true → скрыт; active=false → видим.
    #[test]
    fn v_if_method_negation_toggles() {
        let hidden = MethodComp { active: true };
        let el = div_with_v_if("!is_active");
        assert!(
            build_element::<MethodComp>(&el, "0.0", None, &hidden, None, &mut Vec::new()).is_none(),
            "!is_active при active=true должно скрывать"
        );
        let shown = MethodComp { active: false };
        assert!(
            build_element::<MethodComp>(&el, "0.0", None, &shown, None, &mut Vec::new()).is_some(),
            "!is_active при active=false должно показывать"
        );
    }

    /// Интеграция через `parse_template`: метод-геттер в runtime (0.21.0).
    /// Ложный v-if на метод — тот же фикс каскада: узел пропускается, сосед
    /// рендерится (раньше было fallback в None).
    #[test]
    fn parse_template_v_if_method_true_keeps_false_skips_only_itself() {
        let tpl = r#"<div direction="horizontal"><div v-if="is_active"></div><div>vis</div></div>"#;

        let on = MethodComp { active: true };
        let root_on = parse_template(tpl, &on)
            .expect("истинный v-if на метод не должен выключить runtime-рендер");
        assert_eq!(
            root_on.children[0].children.len(),
            2,
            "при is_active=true оба дочерних div'а на месте"
        );

        let off = MethodComp { active: false };
        let root_off = parse_template(tpl, &off)
            .expect("ложный v-if на метод обязан пропускать только себя, а не весь шаблон");
        assert_eq!(
            root_off.children[0].children.len(),
            1,
            "при is_active=false остаётся один видимый div"
        );
    }

    /// §1.4 + `v-if`: сложный обработчик без `key` при ИСТИННОМ `v-if` —
    /// ошибка разбора, а не «скрыть»: всё дерево уходит в static (как без
    /// `v-if`), кнопка не исчезает.
    #[test]
    fn v_if_true_with_complex_handler_falls_back_to_static() {
        let comp = BoolComp { show: true };
        let root = parse_template(
            r#"<div direction="vertical"><button v-if="show" @click="save('x')">ok</button></div>"#,
            &comp,
        );
        assert!(
            root.is_none(),
            "истинный v-if + сложный обработчик обязан откатить дерево на static, а не скрыть узел"
        );
    }

    /// Обратная сторона: простой обработчик + истинный `v-if` остаётся runtime
    /// (правка не должна вернуть fallback для обычных шаблонов).
    #[test]
    fn v_if_true_with_plain_handler_stays_runtime() {
        let comp = BoolComp { show: true };
        let root = parse_template(
            r#"<div direction="vertical"><button v-if="show" @click="save">ok</button></div>"#,
            &comp,
        )
        .expect("простой обработчик + истинный v-if — runtime");
        assert_eq!(root.children[0].children[0].key, "save");
    }

    /// Ложный `v-if` по-прежнему скрывает ТОЛЬКО свой узел, даже если у него
    /// сложный обработчик; сосед остаётся, шаблон не падает.
    #[test]
    fn v_if_false_with_complex_handler_still_hides_only_itself() {
        let comp = BoolComp { show: false };
        let root = parse_template(
            r#"<div direction="vertical"><button v-if="show" @click="save('x')">ok</button><div>sibling</div></div>"#,
            &comp,
        )
        .expect("ложный v-if не должен ронять runtime");
        assert_eq!(
            root.children[0].children.len(),
            1,
            "скрыта только кнопка, сосед остался"
        );
    }

    // -----------------------------------------------------------------------
    // `:disabled` / `:type` с выражением → откат на static (None)
    // -----------------------------------------------------------------------

    /// `:disabled="count > 0"` (выражение) → None (откат на static), а не
    /// `false` (button remains enabled).
    #[test]
    fn resolve_disabled_expression_returns_none() {
        use crate::runtime::style::resolve_disabled;
        let el = light_fw_html::Element {
            name: "button".to_string(),
            attrs: vec![light_fw_html::Attr {
                name: ":disabled".to_string(),
                value: "count > 0".to_string(),
            }],
            children: Vec::new(),
        };
        let comp = BoolComp { show: true };
        assert!(
            resolve_disabled::<BoolComp>(&el.attrs, &comp).is_none(),
            ":disabled с выражением → None (откат на static)"
        );
    }

    /// `:disabled="show"` (простой путь) → Some (runtime разрешает).
    #[test]
    fn resolve_disabled_simple_path_stays_runtime() {
        use crate::runtime::style::resolve_disabled;
        let el = light_fw_html::Element {
            name: "button".to_string(),
            attrs: vec![light_fw_html::Attr {
                name: ":disabled".to_string(),
                value: "show".to_string(),
            }],
            children: Vec::new(),
        };
        let comp = BoolComp { show: true };
        assert_eq!(
            resolve_disabled::<BoolComp>(&el.attrs, &comp),
            Some(true),
            ":disabled=\"show\" при show=true → Some(true)"
        );
    }

    /// `:type="count > 0"` (выражение) → None (откат на static), а не
    /// `ButtonType::Submit` (дефолт по пустой строке).
    #[test]
    fn resolve_button_type_expression_returns_none() {
        use crate::runtime::style::resolve_button_type;
        let el = light_fw_html::Element {
            name: "button".to_string(),
            attrs: vec![light_fw_html::Attr {
                name: ":type".to_string(),
                value: "count > 0".to_string(),
            }],
            children: Vec::new(),
        };
        let comp = BoolComp { show: true };
        assert!(
            resolve_button_type::<BoolComp>(&el.attrs, &comp).is_none(),
            ":type с выражением → None (откат на static)"
        );
    }

    /// `:type="submit"` (простой путь, но значение не совпадает с полем) →
    /// дефолт `ButtonType::Submit` через `eval_simple` → `""` → `Submit`.
    /// Это корректное поведение для простого имени (не выражение).
    #[test]
    fn resolve_button_type_simple_path_stays_runtime() {
        use crate::runtime::style::resolve_button_type;
        let el = light_fw_html::Element {
            name: "button".to_string(),
            attrs: vec![light_fw_html::Attr {
                name: ":type".to_string(),
                value: "submit".to_string(),
            }],
            children: Vec::new(),
        };
        let comp = BoolComp { show: true };
        assert_eq!(
            resolve_button_type::<BoolComp>(&el.attrs, &comp),
            Some(crate::vdom::ButtonType::Submit),
            ":type=\"submit\" → Some(Submit) (не выражение, остаётся runtime)"
        );
    }

    /// `:disabled` на теге вне контроля (`<div>`) — runtime не может его
    /// разрешить → откат на статическое дерево (`None`), а не silent drop.
    /// Регрессия: `build_style` раньше пропускал `:disabled`/`:type` на всех
    /// тегах.
    #[test]
    fn non_control_tag_disabled_falls_back() {
        let el = light_fw_html::Element {
            name: "div".to_string(),
            attrs: vec![light_fw_html::Attr {
                name: ":disabled".to_string(),
                value: "count > 0".to_string(),
            }],
            children: Vec::new(),
        };
        let comp = BoolComp { show: true };
        assert!(
            build_element::<BoolComp>(&el, "0.0", None, &comp, None, &mut Vec::new()).is_none(),
            "<div :disabled=\"count > 0\"> → None (откат на static)"
        );
    }

    /// `:type` на не-кнопочном теге (`<div>`) — откат на статическое дерево
    /// (`None`), а не silent drop.
    #[test]
    fn non_control_tag_type_falls_back() {
        let el = light_fw_html::Element {
            name: "div".to_string(),
            attrs: vec![light_fw_html::Attr {
                name: ":type".to_string(),
                value: "submit".to_string(),
            }],
            children: Vec::new(),
        };
        let comp = BoolComp { show: true };
        assert!(
            build_element::<BoolComp>(&el, "0.0", None, &comp, None, &mut Vec::new()).is_none(),
            "<div :type=\"submit\"> → None (откат на static)"
        );
    }

    /// `:disabled` на контрольном теге (`<button>`) со простым идентификатором
    /// — остаётся в runtime (не откат): контрольная регрессия к предыдущему
    /// тесту.
    #[test]
    fn control_tag_disabled_stays_runtime() {
        let el = light_fw_html::Element {
            name: "button".to_string(),
            attrs: vec![light_fw_html::Attr {
                name: ":disabled".to_string(),
                value: "show".to_string(),
            }],
            children: Vec::new(),
        };
        let comp = BoolComp { show: true };
        let element = build_element::<BoolComp>(&el, "0.0", None, &comp, None, &mut Vec::new())
            .expect("<button :disabled=\"show\"> остаётся в runtime");
        assert!(
            matches!(&element.kind, NodeKind::Button { disabled: true, .. }),
            "<button :disabled=\"show\"> при show=true → disabled=true"
        );
    }
}

// ---------------------------------------------------------------------------
// Runtime-атрибут `pointer-events` (0.21.0, FIX 2): `"none"` →
// `Style::pointer_events == Some(false)` (hit-тест пропускает узел),
// `"auto"`/другое → `Some(true)` / обычный отклик. Не «строгий» атрибут:
// неизвестное значение — не ошибка.
// ---------------------------------------------------------------------------
mod pointer_events_tests {
    use crate::component::Component;
    use crate::runtime::style::build_style;
    use crate::vdom::intern_key;
    use light_fw_html::{Attr, Element};

    /// Компонент без полей (`_component` не используется).
    struct Null;
    impl Component for Null {
        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
        fn render(&self) -> crate::vdom::VElement {
            crate::vdom::VElement::container(
                intern_key(""),
                crate::vdom::NodeKind::Column,
                Vec::new(),
            )
        }
    }

    fn el(attr_name: &str, attr_value: &str) -> Element {
        Element {
            name: "div".to_string(),
            attrs: vec![Attr {
                name: attr_name.to_string(),
                value: attr_value.to_string(),
            }],
            children: Vec::new(),
        }
    }

    /// Без атрибута → `None` (обычный отклик, hit-тест работает как раньше).
    #[test]
    fn no_attr_leaves_pointer_events_none() {
        let e = Element {
            name: "div".to_string(),
            attrs: Vec::new(),
            children: Vec::new(),
        };
        let s = build_style::<Null>("div", &e.attrs, None, &Null, None).unwrap();
        assert_eq!(s.pointer_events, None);
    }

    /// `pointer-events="none"` → `Some(false)`.
    #[test]
    fn none_gives_some_false() {
        let e = el("pointer-events", "none");
        let s = build_style::<Null>("div", &e.attrs, None, &Null, None).unwrap();
        assert_eq!(s.pointer_events, Some(false));
    }

    /// `pointer-events="auto"` → `Some(true)`.
    #[test]
    fn auto_gives_some_true() {
        let e = el("pointer-events", "auto");
        let s = build_style::<Null>("div", &e.attrs, None, &Null, None).unwrap();
        assert_eq!(s.pointer_events, Some(true));
    }

    /// Регистр не важен; `NONE`/`false`/`0` тоже → `Some(false)`.
    #[test]
    fn case_insensitive_and_falsey_values() {
        for v in ["NONE", "False", "0"] {
            let e = el("pointer-events", v);
            let s = build_style::<Null>("div", &e.attrs, None, &Null, None).unwrap();
            assert_eq!(s.pointer_events, Some(false), "значение {v} → Some(false)");
        }
    }
}

// ---------------------------------------------------------------------------
// Runtime-поддержка `<image>` (0.21.0, ФИКС 1): PNG читается с диска, узел
// строится как `NodeKind::RuntimeImage`; width/height проходят общим путём.
// ---------------------------------------------------------------------------
#[cfg(feature = "runtime-templates")]
mod image_runtime_tests {
    use crate::{
        component::Component,
        runtime::parse::parse_template,
        vdom::{NodeKind, VElement, intern_key},
    };

    /// Тестовый компонент без полей и реактивности.
    struct NullComponent;
    impl Component for NullComponent {
        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }

        fn render(&self) -> VElement {
            VElement::container(intern_key(""), NodeKind::Column, Vec::new())
        }
    }

    /// Рекурсивный поиск `NodeKind::RuntimeImage` в runtime-дереве.
    #[cfg(feature = "image-support")]
    fn find_runtime_image(node: &VElement) -> Option<&VElement> {
        match &node.kind {
            NodeKind::RuntimeImage { .. } => Some(node),
            _ => node.children.iter().find_map(find_runtime_image),
        }
    }

    /// Валидный 2×1 RGBA-PNG (прозрачный) как base64: сигнатура, IHDR
    /// (w=2, h=1, bit=8, color=6), один IDAT (zlib-стим: 1 store-block на
    /// 9 байт), IEND. Декодер `png` (workspace-зависимость) подтвердит
    /// корректность; размеры проверит `ImageData::from_png`.
    const MIN_PNG_B64: &str = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAYAAAD0In+KAAAAAXNSR0IArs4c6QAAAARnQU1BAACxjwv8YQUAAAAJcEhZcwAADsMAAA7DAcdvqGQAAAAMSURBVBhXY4AABgYAAAkAAYD316gAAAAASUVORK5CYII=";

    /// Базовый набор base64 для декода PNG-файкса.
    const B64_ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    /// Декодирует base64 в байты (без поддержки `+`/`/`, только standard).
    /// `=` padding игнорируется.
    fn b64_decode(s: &str) -> Vec<u8> {
        let s: String = s
            .chars()
            .filter(|c| *c != '=' && !c.is_whitespace())
            .collect();
        let mut out = Vec::with_capacity(s.len());
        let mut buf: u32 = 0;
        let mut bits: u32 = 0;
        for ch in s.bytes() {
            let v = B64_ALPHABET.iter().position(|&b| b == ch).unwrap() as u32;
            buf = (buf << 6) | v;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push(((buf >> bits) & 0xFF) as u8);
            }
        }
        out
    }

    /// Создаёт каталог `target/temp/...` (относительно workspace root) и
    /// пишет PNG-файкс, возвращая путь. Базовый каталог — `$CARGO_MANIFEST_DIR/../../..`
    /// (workspace root) + `target`. Путь абсолютный: работает локально и в
    /// GitHub Actions (Linux/macOS/Windows), где cwd не всегда workspace root.
    ///
    /// Возвращает `Option<(dir, path)>`: если каталог или файл не удалось
    /// создать/записать (sandbox, ограниченный CI, macOS APFS-особенности),
    /// тест должен просто `return` без паники.
    fn write_test_png(sub: &str) -> Option<(std::path::PathBuf, std::path::PathBuf)> {
        // Workspace root = crates/light-vdom/../../..
        let manifest_dir = std::env::var("CARGO_MANIFEST_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| std::path::PathBuf::from("."));
        let base = manifest_dir.join("..").join("..").join("..").join("target");
        let dir = base.join("temp").join(format!("vdom-image-{sub}"));
        if std::fs::create_dir_all(&dir).is_err() {
            eprintln!(
                "note: skipping image test (cannot create {})",
                dir.display()
            );
            return None;
        }
        let bytes = b64_decode(MIN_PNG_B64);
        assert!(!bytes.is_empty(), "b64 decode must be non-empty");
        let path = dir.join("temp.png");
        if std::fs::write(&path, &bytes).is_err() || !path.is_file() {
            eprintln!("note: cannot write/verify temp.png at {}", path.display());
            return None;
        }
        Some((dir, path))
    }

    /// `<image src="…png" alt="…">` → `NodeKind::RuntimeImage` с ожидаемыми
    /// `width`/`height`/`alt`, плюс `width`/`height` атрибуты работают через
    /// общий стайл-путь (style.width/height = Px(...)).
    #[cfg(feature = "image-support")]
    #[test]
    fn runtime_image_decodes_and_lays_out() {
        let (_dir, png) = match write_test_png("decode") {
            Some(v) => v,
            None => return, // sandbox/CI: файл не создаётся, тест пропускается
        };
        // Финальная проверка: если файл исчез между create и use (race),
        // тоже выходим без паники.
        if !png.is_file() {
            eprintln!("note: skipping image test (temp.png not present at check time)");
            return;
        }
        // Абсолютный путь: не мутируем глобальный CWD — два параллельных
        // теста в одном процессе иначе гоняются за общим рабочим каталогом.
        let src = png.to_string_lossy().replace('\\', "/");
        let html = format!(
            r#"<window title="t"><image src="{src}" alt="Alt text" width="100" height="50" /></window>"#
        );
        let tree = parse_template(&html, &NullComponent).expect("runtime <image> parsed");
        let img = find_runtime_image(&tree).expect("RuntimeImage обязан быть в дереве");
        match &img.kind {
            NodeKind::RuntimeImage { image, alt } => {
                assert_eq!(*alt, "Alt text", "alt должен сохраниться");
                assert_eq!(
                    (image.width(), image.height()),
                    (2, 1),
                    "размеры из IHDR тестового PNG (2×1)"
                );
                assert!(!image.bytes.is_empty(), "буфер PNG не пуст");
            }
            _ => unreachable!("find_runtime_image вернул не RuntimeImage"),
        }
        // Атрибуты width/height → style.width/height (общий путь build_style),
        // layout разрешит их против intrinsic-размера узла.
        assert!(
            matches!(img.style.width, crate::vdom::Size::Px(100.0)),
            "width=\"100\" обязан стать style.width = Px(100)"
        );
        assert!(
            matches!(img.style.height, crate::vdom::Size::Px(50.0)),
            "height=\"50\" обязан стать style.height = Px(50)"
        );
    }

    /// Отсутствующий файл → `parse_fail` + None (без panics).
    #[cfg(feature = "image-support")]
    #[test]
    fn runtime_image_missing_file_returns_none() {
        let dir = match write_test_png("missing") {
            Some((d, _)) => d,
            None => return, // sandbox/CI: каталог не создаётся
        };
        // Абсолютный путь к несуществующему файлу: не мутируем глобальный CWD.
        let absent = dir.join("absent.png");
        let src = absent.to_string_lossy().replace('\\', "/");
        // Файл `absent.png` не существует в этом каталоге — декодирование
        // должно вернуть None (fallback на статическое дерево).
        let html = format!(r#"<window title="t"><image src="{src}" /></window>"#);
        assert!(
            parse_template(&html, &NullComponent).is_none(),
            "отсутствующий PNG → None"
        );
    }

    /// Несуществующий тег (проверка, что наш новый arm не заслоняет кастомный
    /// путь — кастомные элементы всё ещё идут через catch-all `_`).
    #[test]
    fn runtime_unknown_tag_still_falls_to_custom() {
        // Кастомный элемент уже покрыт другими тестами; здесь проверим, что
        // неизвестный тег по-прежнему даёт None (и не «подпадает» под image).
        let html = r#"<totally-unknown-tag />"#;
        assert!(parse_template(html, &NullComponent).is_none());
    }
}

// ---------------------------------------------------------------------------
// BUG 0e: интерполяция {{ поле }} в атрибутах кастомных элементов (0.21.0)
// ---------------------------------------------------------------------------
mod custom_attr_interpolation_tests {
    use crate::component::Component;
    use crate::runtime::parse::parse_template;
    use crate::runtime::style::interpolate_attr_value;
    use crate::vdom::{NodeKind, VElement, intern_key};

    /// Компонент с числовым полем `val` (f32 → строка).
    struct NumComp {
        val: f32,
    }
    impl Component for NumComp {
        fn render(&self) -> VElement {
            VElement::container(intern_key(""), NodeKind::Column, Vec::new())
        }
        fn eval_field(&self, name: &str) -> Option<String> {
            (name == "val").then(|| self.val.to_string())
        }
        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
    }

    /// Прямой вызов `interpolate_attr_value`: `{{ val }}` → значение поля.
    #[test]
    fn interp_replaces_field_in_attr() {
        let comp = NumComp { val: 42.0 };
        let result = interpolate_attr_value(&comp, "{{ val }}");
        assert_eq!(
            result, "42",
            "один {{ поле }} заменяется значением eval_field"
        );
    }

    /// Статическое значение (без `{{ }}`) возвращается как есть.
    #[test]
    fn interp_passes_static_through() {
        let comp = NumComp { val: 1.0 };
        let result = interpolate_attr_value(&comp, "green");
        assert_eq!(result, "green", "статическое значение не меняется");
    }

    /// Пустой `{{ }}` — без идентификатора — не интерполируется.
    #[test]
    fn interp_ignores_empty_braces() {
        let comp = NumComp { val: 1.0 };
        let result = interpolate_attr_value(&comp, "{{ }}");
        assert_eq!(result, "{{ }}", "пустые скобки не трогаются");
    }

    /// Точки (`a.b`) — сложный путь, не поддерживается → транзит.
    #[test]
    fn interp_ignores_dotted_paths() {
        let comp = NumComp { val: 1.0 };
        let result = interpolate_attr_value(&comp, "{{ a.b }}");
        assert_eq!(result, "{{ a.b }}", "путь с точками не интерполируется");
    }

    /// Если `eval_field` вернул None (метод, а не поле) — значение не меняется.
    #[test]
    fn interp_keeps_raw_when_field_missing() {
        struct Empty;
        impl Component for Empty {
            fn render(&self) -> VElement {
                VElement::container(intern_key(""), NodeKind::Column, Vec::new())
            }
            fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
                self
            }
        }
        let result = interpolate_attr_value(&Empty, "{{ unknown }}");
        assert_eq!(result, "{{ unknown }}", "отсутствующее поле → raw");
    }

    /// Вложенность `{{` внутри `}}` — парсер находит ПЕРВУЮ пару; остаток
    /// остаётся литеральным.
    #[test]
    fn interp_handles_mismatched_braces_gracefully() {
        let comp = NumComp { val: 5.0 };
        // Два блока: первый резолвится, второй тоже (replacen меняет только первое).
        let result = interpolate_attr_value(&comp, "a{{ val }}b");
        assert_eq!(result, "a5b", "текст вокруг {{ }} сохраняется");
    }

    /// D2: два блока `{{ ... }}` в одном значении → raw (макрос отклоняет,
    /// runtime обязан вести себя идентично — factory не получит
    /// «полурезолюшенное» значение).
    #[test]
    fn interp_rejects_multi_block() {
        let comp = NumComp { val: 5.0 };
        let result = interpolate_attr_value(&comp, "{{ a }}{{ b }}");
        assert_eq!(
            result, "{{ a }}{{ b }}",
            "два блока в одном атрибуте → raw (не синхронизировано с макросом)"
        );
    }

    /// Guard-тест: неизвестный кастомный тег → None (attrs не используются).
    #[test]
    fn build_custom_unknown_tag_returns_none() {
        use crate::runtime::custom::drain_custom_instances;
        use crate::runtime::parse::build_custom_element;

        let _ = drain_custom_instances();

        // Регистрируем простую фабрику, которая запоминает переданные attrs.
        // Используем NoopCustom из соседнего модуля — но он не хранит attrs.
        // Вместо этого: создаём компонент, чей eval_field возвращает "7",
        // и проверяем, что parse_template не упал + дерево содержит Custom.
        struct SevenComp;
        impl Component for SevenComp {
            fn render(&self) -> VElement {
                VElement::container(intern_key(""), NodeKind::Column, Vec::new())
            }
            fn eval_field(&self, name: &str) -> Option<String> {
                (name == "val").then(|| "7".to_string())
            }
            fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
                self
            }
        }
        // Нет зарегистрированного тega "test-progress" → build_custom_element
        // вернёт None. Но мы можем проверить interpolate_attr_value отдельно
        // (см. тесты выше). Этот тест — guard, что путь compile не сломан.
        let el = light_fw_html::Element {
            name: "nonexistent-custom-tag".to_string(),
            attrs: vec![light_fw_html::Attr {
                name: "value".to_string(),
                value: "{{ val }}".to_string(),
            }],
            children: Vec::new(),
        };
        let result =
            build_custom_element::<SevenComp>(&el, "0.0", &SevenComp, None, &mut Vec::new());
        assert!(
            result.is_none(),
            "незарегистрированный тег → None (attrs не используются)"
        );
    }

    /// Text-узел с `{{ user }}` всё ещё работает (не затронул нативный путь).
    #[test]
    fn text_interpolation_still_works() {
        struct TComp {
            name: String,
        }
        impl Component for TComp {
            fn render(&self) -> VElement {
                VElement::container(intern_key(""), NodeKind::Column, Vec::new())
            }
            fn eval_field(&self, name: &str) -> Option<String> {
                (name == "user").then_some(self.name.clone())
            }
            fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
                self
            }
        }
        let comp = TComp {
            name: "Alice".to_string(),
        };
        let html = r#"<div>Hello {{ user }}!</div>"#;
        let tree = parse_template(html, &comp).expect("text interpolation parses");
        // Ищем текстовый узел и проверяем его содержимое.
        let mut found = false;
        for node in collect_all(&tree) {
            if let NodeKind::Text { content } = &node.kind
                && content.contains("Alice")
            {
                found = true;
                break;
            }
        }
        assert!(found, "текст обязан содержать 'Alice' после интерполяции");
    }

    /// Собирает все VElement в дереве (BFS через children).
    fn collect_all(root: &VElement) -> Vec<&VElement> {
        let mut out = Vec::new();
        let mut stack = vec![root];
        while let Some(n) = stack.pop() {
            out.push(n);
            stack.extend(n.children.iter());
        }
        out
    }

    // -----------------------------------------------------------------------
    // D3: unit-тест зарегистрированной фабрики из distributed-slice
    // -----------------------------------------------------------------------

    /// D3: проверка, что зарегистрированная в distributed-slice фабрика
    /// получает RESOLVED-атрибуты (интерполированные), а не raw.
    ///
    /// Создаём простой кастомный элемент, регистрируем его в
    /// `REGISTERED_COMPONENTS`, вызываем `parse_template` с шаблоном
    /// `<test-progress value="{{val}}">` и проверяем, что attrs, которые
    /// фабрика получила через `render()`, содержат `("value", "42")`.
    struct TestProgress;
    impl crate::plugins::CustomElement for TestProgress {
        fn tag(&self) -> &'static str {
            "test-progress"
        }
        fn render(&self, attrs: &[(&'static str, String)], _children: &[VElement]) -> VElement {
            // Записываем attrs в thread-local для проверки тестом.
            RECEIVED_ATTRS.with(|m| {
                *m.borrow_mut() = attrs.to_vec();
            });
            VElement::container(intern_key(""), NodeKind::Column, Vec::new())
        }
    }

    // Thread-local storage for received attrs (avoids cross-test interference).
    thread_local! {
        static RECEIVED_ATTRS: std::cell::RefCell<Vec<(&'static str, String)>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }

    #[linkme::distributed_slice(crate::plugins::REGISTERED_COMPONENTS)]
    static TEST_PROGRESS: crate::plugins::CustomElementFactory =
        crate::plugins::CustomElementFactory {
            tag: "test-progress",
            // Выводится из CARGO_PKG_VERSION, чтобы не ломаться при bump
            // (true semver: caret запирает minor для 0.x).
            core_version_req: concat!("^", env!("CARGO_PKG_VERSION")),
            crate_name: "test-progress",
            provides: &["test-progress"],
            factory: || Box::new(TestProgress),
        };

    #[test]
    fn registered_factory_receives_resolved_attrs() {
        use crate::runtime::custom::drain_custom_instances;
        drain_custom_instances();

        // Проверка 1: фабрика зарегистрирована в distributed-slice.
        let factory = crate::plugins::lookup("test-progress");
        assert!(
            factory.is_some(),
            "test-progress должен быть зарегистрирован"
        );

        let comp = NumComp { val: 42.0 };
        let html = r#"<test-progress value="{{ val }}"></test-progress>"#;
        let tree = parse_template(html, &comp);
        assert!(
            tree.is_some(),
            "registered custom element should parse; got None"
        );
        let tree = tree.unwrap();

        // Дрейним attrs, которые фабрика получила через render().
        let received = RECEIVED_ATTRS.with(|m| m.borrow().clone());

        // Проверяем, что attrs интерполированы: ("value", "42"), а не raw "{{ val }}".
        assert_eq!(received.len(), 1, "фабрика должна получить ровно 1 атрибут");
        assert_eq!(received[0].0, "value", "имя атрибута должно быть 'value'");
        assert_eq!(
            received[0].1, "42",
            "значение атрибута должно быть '42' (резолвлено из {{ val }})"
        );

        // Дополнительно: узел Custom("test-progress") должен быть в дереве.
        let mut found = false;
        for node in collect_all(&tree) {
            if let NodeKind::Custom(tag) = &node.kind
                && *tag == "test-progress"
            {
                found = true;
            }
        }
        assert!(found, "в дереве должен быть Custom-узел test-progress");
    }

    /// Регресс-тест (0.23.0, B-UI-4): дети кастомного элемента получают ключи
    /// от ключа самого элемента (`<key элемента>.<i>`), а не корневые
    /// (`ROOT_KEY`). Иначе дети двух одинаковых кастомных элементов в одном
    /// дереве коллидируют (оба `.0`) — в runtime-дереве это ломает адресацию
    /// через DevTools (`TYPE`/`click` по ключу резолвится в чужой узел).
    /// Совпадает со статическим путём (`gen_custom_element`: дети строятся от
    /// `Some(key)` элемента).
    #[test]
    fn custom_element_children_keys_derived_from_element_key() {
        use crate::runtime::custom::drain_custom_instances;
        drain_custom_instances();

        let comp = NumComp { val: 1.0 };
        let html = r#"<div><attr-writer><span>x</span></attr-writer><attr-writer><span>y</span></attr-writer></div>"#;
        let tree = parse_template(html, &comp).expect("template parses");

        // Собираем (ключ родителя, ключ ребёнка-элемента) для каждого
        // Custom("attr-writer"); пропускаем prepended Text-узел с ключом "".
        let mut pairs: Vec<(String, String)> = Vec::new();
        for node in collect_all(&tree) {
            if let NodeKind::Custom(tag) = &node.kind
                && *tag == "attr-writer"
            {
                for child in &node.children {
                    if child.key.is_empty() {
                        continue; // prepended Text (attrs)
                    }
                    pairs.push((node.key.to_string(), child.key.to_string()));
                }
            }
        }
        assert_eq!(
            pairs.len(),
            2,
            "два attr-writer, каждый с одним ребёнком-элементом"
        );
        let (parent1, child1) = &pairs[0];
        let (parent2, child2) = &pairs[1];
        // Ключи детей различны — нет коллизии `.0`/`.0`.
        assert_ne!(
            child1, child2,
            "ключи детей двух attr-writer должны различаться"
        );
        // Каждый ребёнок = <ключ родителя>.0.
        assert_eq!(
            child1,
            &format!("{parent1}.0"),
            "ключ ребёнка равен <ключ родителя>.0"
        );
        assert_eq!(
            child2,
            &format!("{parent2}.0"),
            "ключ ребёнка равен <ключ родителя>.0"
        );
    }

    /// Компонент с числовым полем `val` и полем `empty`, значением которого
    /// может быть пустая строка. Используется для проверки резолвинга `:attr`
    /// в runtime.
    struct AttrComp {
        val: f32,
        empty: String,
    }
    impl Component for AttrComp {
        fn render(&self) -> VElement {
            VElement::container(intern_key(""), NodeKind::Column, Vec::new())
        }
        fn eval_field(&self, name: &str) -> Option<String> {
            match name {
                "val" => Some(self.val.to_string()),
                "empty" => Some(self.empty.clone()),
                _ => None,
            }
        }
        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
    }

    /// (4.1.1) `:attr="поле"` резолвится в значение поля — фабрика получает
    /// `("kind", <значение>)`, а не литеральную строку.
    #[test]
    fn resolved_colon_attr_passed_to_factory() {
        use crate::runtime::custom::drain_custom_instances;
        drain_custom_instances();
        let comp = AttrComp {
            val: 42.0,
            empty: "x".to_string(),
        };
        let html = r#"<test-progress season="winter" :kind="val"></test-progress>"#;
        let tree = parse_template(html, &comp).expect("резолvable :attr парсится");
        let received = RECEIVED_ATTRS.with(|m| m.borrow().clone());
        assert_eq!(received.len(), 2, "два атрибута: season и kind");
        assert!(
            received
                .iter()
                .any(|(n, v)| *n == "season" && v == "winter"),
            "{received:?}"
        );
        assert!(
            received.iter().any(|(n, v)| *n == "kind" && v == "42"),
            ":kind=\"val\" должен резолвиться в \"42\"; got {received:?}"
        );
        let _ = tree;
    }

    /// (4.1.2) Директивы каркаса (`@click`, `v-if`, `key`, `:id`, `:class`)
    /// НЕ передаются плагину; в attrs остаются только обычные атрибуты.
    #[test]
    fn directives_not_passed_to_factory() {
        use crate::runtime::custom::drain_custom_instances;
        drain_custom_instances();
        let comp = AttrComp {
            val: 42.0,
            empty: "x".to_string(),
        };
        let html = r#"<test-progress season="winter" @click="noop" v-if="true" key="k1" :id="val" :class="val"></test-progress>"#;
        let tree = parse_template(html, &comp).expect("директивы не ломають парсинг");
        let received = RECEIVED_ATTRS.with(|m| m.borrow().clone());
        assert_eq!(
            received.len(),
            1,
            "в плагин попадает только season; директивы отбрасываются: {received:?}"
        );
        assert_eq!(received[0].0, "season");
        assert_eq!(received[0].1, "winter");
        let _ = tree;
    }

    /// (4.1.3) `v-model` передаётся плагину как имя поля (для `on_event`).
    #[test]
    fn v_model_passed_to_factory() {
        use crate::runtime::custom::drain_custom_instances;
        drain_custom_instances();
        let comp = AttrComp {
            val: 42.0,
            empty: "x".to_string(),
        };
        let html = r#"<test-progress v-model="val"></test-progress>"#;
        let tree = parse_template(html, &comp).expect("v-model парсится");
        let received = RECEIVED_ATTRS.with(|m| m.borrow().clone());
        assert!(
            received.iter().any(|(n, v)| *n == "v-model" && v == "val"),
            "v-model должно передаваться как имя поля; got {received:?}"
        );
        let _ = tree;
    }

    /// (4.1.4) Неразрешимый `:attr` (нет такого поля) → `None`, фабрика НЕ
    /// вызывается (откат на статическое дерево).
    #[test]
    fn unresolvable_colon_attr_returns_none() {
        use crate::runtime::custom::drain_custom_instances;
        drain_custom_instances();
        let comp = AttrComp {
            val: 42.0,
            empty: "x".to_string(),
        };
        let html = r#"<test-progress :kind="no_such_field"></test-progress>"#;
        assert!(
            parse_template(html, &comp).is_none(),
            "неразрешимый :attr → None (откат на статическое дерево)"
        );
        let received = RECEIVED_ATTRS.with(|m| m.borrow().clone());
        assert!(
            received.is_empty(),
            "фабрика не должна быть вызвана; got {received:?}"
        );
    }

    /// (4.1.5) Поле, которое `eval_field` отдаёт как `Some("")`, даёт пару
    /// `("kind", "")`, а не `None` — ключевая разница с `eval_simple` (иначе
    /// регресс вернётся: пустое поле станет «откатом»).
    #[test]
    fn empty_field_value_still_passed() {
        use crate::runtime::custom::drain_custom_instances;
        drain_custom_instances();
        let comp = AttrComp {
            val: 42.0,
            empty: "".to_string(),
        };
        let html = r#"<test-progress :kind="empty"></test-progress>"#;
        let tree = parse_template(html, &comp).expect("пустое поле резолвится в пустую строку");
        let received = RECEIVED_ATTRS.with(|m| m.borrow().clone());
        assert!(
            received.iter().any(|(n, v)| *n == "kind" && v.is_empty()),
            "пустое значение поля → (\"kind\", \"\"), не None; got {received:?}"
        );
        let _ = tree;
    }

    /// (4.1.6) Путь `a.b` и метод → `None` без паники (runtime резолвит только
    /// поля — см. раздел 7 ТЗ).
    #[test]
    fn dotted_and_method_attrs_return_none() {
        use crate::runtime::custom::drain_custom_instances;
        drain_custom_instances();
        let comp = AttrComp {
            val: 42.0,
            empty: "x".to_string(),
        };
        assert!(
            parse_template(r#"<test-progress :kind="a.b"></test-progress>"#, &comp).is_none(),
            "путь с точками → None"
        );
        assert!(
            parse_template(
                r#"<test-progress :kind="some_method"></test-progress>"#,
                &comp
            )
            .is_none(),
            "метод → None"
        );
    }

    /// (4.2) Копия `is_skipped_plugin_attr` в light-vdom — та же семантика, что
    /// в light-macros (две копии списка не должны разъехаться незаметно).
    #[test]
    fn skipped_plugin_attr_matches_compile_time() {
        use crate::runtime::parse::is_skipped_plugin_attr;
        assert!(is_skipped_plugin_attr("@click"));
        assert!(is_skipped_plugin_attr("v-if"));
        assert!(is_skipped_plugin_attr("key"));
        assert!(is_skipped_plugin_attr(":id"));
        assert!(is_skipped_plugin_attr(":class"));
        assert!(!is_skipped_plugin_attr("v-model"));
        assert!(!is_skipped_plugin_attr(":src"));
        assert!(!is_skipped_plugin_attr(":validator"));
        assert!(!is_skipped_plugin_attr("season"));
        assert!(!is_skipped_plugin_attr("name"));
    }

    /// (4.1.7) S2 (0.24.0): `:attr="expr"` — сложное выражение интерпретируется.
    #[test]
    fn colon_attr_expression_resolved() {
        use crate::runtime::custom::drain_custom_instances;
        drain_custom_instances();
        let comp = AttrComp {
            val: 42.0,
            empty: "x".to_string(),
        };
        let html = r#"<test-progress :kind="val * 2"></test-progress>"#;
        let tree = parse_template(html, &comp).expect(":attr с выражением парсится");
        let received = RECEIVED_ATTRS.with(|m| m.borrow().clone());
        assert!(
            received.iter().any(|(n, v)| *n == "kind" && v == "84"),
            ":kind=\"val * 2\" → \"84\"; got {received:?}"
        );
        let _ = tree;
    }

    /// (4.1.8) S2 (0.24.0): `:attr="null"` → атрибут отбрасывается (compile-time
    /// паритет).
    #[test]
    fn colon_attr_null_dropped() {
        use crate::runtime::custom::drain_custom_instances;
        drain_custom_instances();
        let comp = AttrComp {
            val: 42.0,
            empty: "x".to_string(),
        };
        let html = r#"<test-progress :kind="null"></test-progress>"#;
        let tree = parse_template(html, &comp).expect(":attr=\"null\" парсится");
        let received = RECEIVED_ATTRS.with(|m| m.borrow().clone());
        assert!(
            received.iter().all(|(n, _)| *n != "kind"),
            ":kind=\"null\" → атрибут отбрасывается; got {received:?}"
        );
        let _ = tree;
    }

    /// (4.1.9) S2 (0.24.0): `:attr="foo()"` — вызов → откат (`None`).
    #[test]
    fn colon_attr_call_returns_none() {
        use crate::runtime::custom::drain_custom_instances;
        drain_custom_instances();
        let comp = AttrComp {
            val: 42.0,
            empty: "x".to_string(),
        };
        assert!(
            parse_template(
                r#"<test-progress :kind="some_method()"></test-progress>"#,
                &comp
            )
            .is_none(),
            ":attr с вызовом метода → None (откат)"
        );
    }

    /// (4.1.10) S2 (0.24.0): обычный атрибут НЕ расширяется — `{{ expr }}`
    /// проходит транзитом как raw (parity с compile-time): интерполируется
    /// только простой идентификатор (см. `interp_replaces_field_in_attr`).
    #[test]
    fn plain_attr_expression_stays_raw() {
        use crate::runtime::custom::drain_custom_instances;
        drain_custom_instances();
        let comp = AttrComp {
            val: 42.0,
            empty: "x".to_string(),
        };
        let html = r#"<test-progress value="{{ val + 1 }}"></test-progress>"#;
        let tree = parse_template(html, &comp).expect("обычный атрибут парсится (raw)");
        let received = RECEIVED_ATTRS.with(|m| m.borrow().clone());
        assert!(
            received
                .iter()
                .any(|(n, v)| *n == "value" && v == "{{ val + 1 }}"),
            "value=\"{{ val + 1 }}\" остаётся raw; got {received:?}"
        );
        assert_eq!(
            interpolate_attr_value(&comp, "{{ foo() }}"),
            "{{ foo() }}",
            "вызов в обычном атрибуте → raw"
        );
        assert_eq!(
            interpolate_attr_value(&comp, "{{ null }}"),
            "{{ null }}",
            "null в обычном атрибуте → raw"
        );
        let _ = tree;
    }
}

// ---------------------------------------------------------------------------
// S2 (0.24.0): интерпретатор выражений — [`super::expr::eval_expression`]
// ---------------------------------------------------------------------------
mod expr_tests {
    use crate::component::Component;
    use crate::runtime::expr::{ExprError, ExprValue, eval_expression};
    use crate::vdom::{NodeKind, VElement, intern_key};

    /// Компонент с числовым полем `count`.
    struct CountComp {
        count: i64,
    }

    impl Component for CountComp {
        fn render(&self) -> VElement {
            VElement::container(intern_key(""), NodeKind::Column, Vec::new())
        }
        fn eval_field(&self, name: &str) -> Option<String> {
            (name == "count").then(|| self.count.to_string())
        }
        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
    }

    /// Оценивает выражение против `CountComp { count: 5 }`, ожидая успех.
    fn val(expr: &str) -> ExprValue {
        eval_expression(&CountComp { count: 5 }, expr).expect("выражение должно оцениться")
    }

    /// Литералы.
    #[test]
    fn literals() {
        assert_eq!(val("null"), ExprValue::Null);
        assert_eq!(val("true"), ExprValue::Bool(true));
        assert_eq!(val("false"), ExprValue::Bool(false));
        assert_eq!(val("42"), ExprValue::Number(42));
        assert_eq!(val("-5"), ExprValue::Number(-5));
        assert_eq!(val("\"hello\""), ExprValue::String("hello".to_string()));
    }

    /// S2 (0.24.0): строковое поле с ведущими нулями остаётся строкой
    /// (parity со static `Display` для строковых полей); каноническое целое
    /// остаётся числом.
    #[test]
    fn string_field_keeps_leading_zeros() {
        struct CodeComp;
        impl Component for CodeComp {
            fn render(&self) -> VElement {
                VElement::container(intern_key(""), NodeKind::Column, Vec::new())
            }
            fn eval_field(&self, name: &str) -> Option<String> {
                match name {
                    "code" => Some("007".to_string()),
                    "n" => Some("42".to_string()),
                    _ => None,
                }
            }
            fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
                self
            }
        }
        assert_eq!(
            eval_expression(&CodeComp, "code"),
            Ok(ExprValue::String("007".to_string())),
            "\"007\" остаётся строкой с ведущими нулями"
        );
        assert_eq!(
            eval_expression(&CodeComp, "n"),
            Ok(ExprValue::Number(42)),
            "\"42\" — каноническое целое остаётся Number"
        );
    }

    /// Арифметика и приоритеты (как в Rust).
    #[test]
    fn arithmetic_precedence() {
        assert_eq!(val("1 + 2"), ExprValue::Number(3));
        assert_eq!(val("10 - 4"), ExprValue::Number(6));
        assert_eq!(val("3 * 4"), ExprValue::Number(12));
        assert_eq!(val("10 / 3"), ExprValue::Number(3));
        assert_eq!(val("10 % 3"), ExprValue::Number(1));
        assert_eq!(val("1 + 2 * 3"), ExprValue::Number(7));
        assert_eq!(val("10 - 2 - 3"), ExprValue::Number(5));
        assert_eq!(val("(1 + 2) * 3"), ExprValue::Number(9));
        assert_eq!(val("-3 + 10"), ExprValue::Number(7));
        assert_eq!(val("count / 2"), ExprValue::Number(2));
    }

    /// Деление/остаток на ноль → ошибка, а не паника.
    #[test]
    fn div_by_zero() {
        assert_eq!(
            eval_expression(&CountComp { count: 5 }, "10 / 0"),
            Err(ExprError::DivisionByZero)
        );
        assert_eq!(
            eval_expression(&CountComp { count: 5 }, "10 % 0"),
            Err(ExprError::DivisionByZero)
        );
    }

    /// Переполнение арифметики → ошибка.
    #[test]
    fn overflow() {
        assert_eq!(
            eval_expression(&CountComp { count: 5 }, "9223372036854775807 + 1"),
            Err(ExprError::Overflow)
        );
        assert_eq!(
            eval_expression(&CountComp { count: 5 }, "9223372036854775808"),
            Err(ExprError::Overflow)
        );
    }

    /// Сравнения: числовые, булевы, строковые; несовместимые типы → ошибка.
    #[test]
    fn comparisons() {
        assert_eq!(val("1 < 2"), ExprValue::Bool(true));
        assert_eq!(val("2 > 2"), ExprValue::Bool(false));
        assert_eq!(val("2 >= 2"), ExprValue::Bool(true));
        assert_eq!(val("1 == 1"), ExprValue::Bool(true));
        assert_eq!(val("1 != 1"), ExprValue::Bool(false));
        assert_eq!(val("\"a\" == \"a\""), ExprValue::Bool(true));
        assert_eq!(
            eval_expression(&CountComp { count: 5 }, "1 < \"a\""),
            Err(ExprError::TypeMismatch)
        );
        assert_eq!(
            eval_expression(&CountComp { count: 5 }, "1 == \"1\""),
            Err(ExprError::TypeMismatch)
        );
    }

    /// Логические операторы с коротким замыканием.
    #[test]
    fn logical_short_circuit() {
        assert_eq!(val("true && false"), ExprValue::Bool(false));
        assert_eq!(val("false || true"), ExprValue::Bool(true));
        // Правая сторона не оценивается при коротком замыкании:
        // неизвестное поле в ней не даёт ошибку.
        assert_eq!(val("false && nope"), ExprValue::Bool(false));
        assert_eq!(val("true || nope"), ExprValue::Bool(true));
    }

    /// Унарные операторы: `!` только для bool, `-` только для numbers.
    #[test]
    fn unary() {
        assert_eq!(val("!true"), ExprValue::Bool(false));
        assert_eq!(val("!false"), ExprValue::Bool(true));
        assert_eq!(val("-(2 + 3)"), ExprValue::Number(-5));
        assert_eq!(
            eval_expression(&CountComp { count: 5 }, "!1"),
            Err(ExprError::TypeMismatch)
        );
    }

    /// Тернарник: ленивость, правосторонняя ассоциативность, `null`.
    #[test]
    fn ternary() {
        assert_eq!(val("true ? 1 : 2"), ExprValue::Number(1));
        assert_eq!(val("false ? 1 : 2"), ExprValue::Number(2));
        // Правосторонняя ассоциативность: `false ? 1 : true ? 2 : 3` → 2.
        assert_eq!(val("false ? 1 : true ? 2 : 3"), ExprValue::Number(2));
        // Ленивость: then не оценивается при ложном условии.
        assert_eq!(val("false ? nope : 1"), ExprValue::Number(1));
        // then оценивается при истинном: неизвестное поле → ошибка.
        assert_eq!(
            eval_expression(&CountComp { count: 5 }, "true ? nope : 1"),
            Err(ExprError::UnknownField("nope".to_string()))
        );
        // null в условии или ветке → ошибка.
        assert_eq!(
            eval_expression(&CountComp { count: 5 }, "null ? 1 : 2"),
            Err(ExprError::NullInConditional)
        );
        assert_eq!(
            eval_expression(&CountComp { count: 5 }, "true ? null : 2"),
            Err(ExprError::NullInConditional)
        );
    }

    /// Тернарник внутри скобок — ошибка разбора (как в макросе).
    #[test]
    fn ternary_in_parens_rejected() {
        assert!(matches!(
            eval_expression(&CountComp { count: 5 }, "(true ? 1 : 2)"),
            Err(ExprError::Malformed(_))
        ));
    }

    /// Вызовы распознаются, но не исполняются → UnsupportedCall.
    #[test]
    fn calls_unsupported() {
        assert_eq!(
            eval_expression(&CountComp { count: 5 }, "get_label()"),
            Err(ExprError::UnsupportedCall)
        );
        assert_eq!(
            eval_expression(&CountComp { count: 5 }, "count.get()"),
            Err(ExprError::UnsupportedCall)
        );
    }

    /// Неизвестные поля (включая dotted) → UnknownField.
    #[test]
    fn unknown_field() {
        assert_eq!(
            eval_expression(&CountComp { count: 5 }, "nope"),
            Err(ExprError::UnknownField("nope".to_string()))
        );
        assert_eq!(
            eval_expression(&CountComp { count: 5 }, "a.b"),
            Err(ExprError::UnknownField("a.b".to_string()))
        );
    }

    /// Некорректный синтаксис → Malformed.
    #[test]
    fn malformed_input() {
        let comp = CountComp { count: 5 };
        assert!(matches!(
            eval_expression(&comp, ""),
            Err(ExprError::Malformed(_))
        ));
        assert!(matches!(
            eval_expression(&comp, "1 +"),
            Err(ExprError::Malformed(_))
        ));
        assert!(matches!(
            eval_expression(&comp, "1 =="),
            Err(ExprError::Malformed(_))
        ));
        assert!(matches!(
            eval_expression(&comp, "&"),
            Err(ExprError::Malformed(_))
        ));
        assert!(matches!(
            eval_expression(&comp, "|"),
            Err(ExprError::Malformed(_))
        ));
        assert!(matches!(
            eval_expression(&comp, "="),
            Err(ExprError::Malformed(_))
        ));
        assert!(matches!(
            eval_expression(&comp, "1 2"),
            Err(ExprError::Malformed(_))
        ));
        assert!(matches!(
            eval_expression(&comp, "self.count"),
            Err(ExprError::Malformed(_))
        ));
        assert!(matches!(
            eval_expression(&comp, "\"unterminated"),
            Err(ExprError::Malformed(_))
        ));
        assert!(matches!(
            eval_expression(&comp, "\"\\q\""),
            Err(ExprError::Malformed(_))
        ));
    }

    /// Строковые литералы с экранированием.
    #[test]
    fn string_escapes() {
        assert_eq!(val("\"a\\nb\""), ExprValue::String("a\nb".to_string()));
        assert_eq!(val("\"a\\tb\""), ExprValue::String("a\tb".to_string()));
        assert_eq!(val("\"a\\\"b\""), ExprValue::String("a\"b".to_string()));
        assert_eq!(val("\"a\\\\b\""), ExprValue::String("a\\b".to_string()));
        assert_eq!(val("\"\\u{43}\""), ExprValue::String("C".to_string()));
    }
}

// ---------------------------------------------------------------------------
// CSS-каскад в runtime-шаблонах (0.22.0): [`element_view`] и [`build_style`]
// с CSS-патчем (приоритет: дефолт → CSS → инлайн-атрибуты).
// ---------------------------------------------------------------------------
mod css_cascade_tests {
    use crate::component::Component;
    use crate::runtime::css::element_view;
    use crate::runtime::style::build_style;
    use crate::vdom::{Edges, NodeKind, Size, VElement, intern_key};
    use light_css::{ElementView, cascade_patch, parse};
    use light_fw_html::{Attr, Element};

    /// Компонент без полей (`_component` не используется).
    struct Null;
    impl Component for Null {
        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
        fn render(&self) -> VElement {
            VElement::container(intern_key(""), NodeKind::Column, Vec::new())
        }
    }

    fn attr(name: &str, value: &str) -> Attr {
        Attr {
            name: name.to_string(),
            value: value.to_string(),
        }
    }

    /// `element_view`: тег и статические `id`/`class` берутся из атрибутов.
    #[test]
    fn element_view_from_static_attrs() {
        let el = Element {
            name: "div".to_string(),
            attrs: vec![attr("id", "main"), attr("class", "card box")],
            children: Vec::new(),
        };
        let view = element_view(&el);
        assert_eq!(view.tag, "div");
        assert_eq!(view.id, Some("main"));
        assert_eq!(view.class, Some("card box"));
    }

    /// Динамический `:id` → `id` в `ElementView` = `None` (элемент не матчится
    /// по селектору `#id`).
    #[test]
    fn element_view_dynamic_id_is_none() {
        let el = Element {
            name: "div".to_string(),
            attrs: vec![attr("id", "main"), attr(":id", "dyn")],
            children: Vec::new(),
        };
        let view = element_view(&el);
        assert_eq!(view.id, None, "динамический :id исключает матчинг");
    }

    /// Динамический `:class` → `class` в `ElementView` = `None` (не матчится
    /// по селектору `.class`).
    #[test]
    fn element_view_dynamic_class_is_none() {
        let el = Element {
            name: "div".to_string(),
            attrs: vec![attr("class", "card"), attr(":class", "dyn")],
            children: Vec::new(),
        };
        let view = element_view(&el);
        assert_eq!(view.class, None, "динамический :class исключает матчинг");
    }

    /// `build_style` с CSS-патчем: значения из патча применяются к стилю.
    #[test]
    fn build_style_applies_css_patch() {
        let sheet = parse(".card { width: 200px; padding: 4px; }").unwrap();
        let view = ElementView {
            tag: "div",
            id: None,
            class: Some("card"),
        };
        let (patch, errors) = cascade_patch(&sheet, &view, &[]);
        assert!(errors.is_empty(), "ошибки каскада: {errors:?}");

        let el = Element {
            name: "div".to_string(),
            attrs: Vec::new(),
            children: Vec::new(),
        };
        let s = build_style::<Null>("div", &el.attrs, None, &Null, Some(&patch)).unwrap();
        assert_eq!(s.width, Size::Px(200.0), "width из CSS");
        assert_eq!(
            s.padding,
            Edges {
                top: 4.0,
                right: 4.0,
                bottom: 4.0,
                left: 4.0,
            },
            "padding из CSS"
        );
    }

    /// Инлайн-атрибут выигрывает у CSS-патча (приоритет: CSS → атрибут).
    #[test]
    fn build_style_inline_attr_overrides_css() {
        let sheet = parse(".card { width: 200px; height: 300px; }").unwrap();
        let view = ElementView {
            tag: "div",
            id: None,
            class: Some("card"),
        };
        let (patch, errors) = cascade_patch(&sheet, &view, &[]);
        assert!(errors.is_empty(), "ошибки каскада: {errors:?}");

        let el = Element {
            name: "div".to_string(),
            attrs: vec![attr("width", "75")],
            children: Vec::new(),
        };
        let s = build_style::<Null>("div", &el.attrs, None, &Null, Some(&patch)).unwrap();
        assert_eq!(s.width, Size::Px(75.0), "инлайн-атрибут выигрывает у CSS");
        assert_eq!(s.height, Size::Px(300.0), "height остаётся из CSS");
    }
}

// ---------------------------------------------------------------------------
// Runtime-обработчик `@scroll` (0.23.0): простой обработчик остаётся в
// runtime — ключ узла = имя обработчика, атрибут `data-event-scroll`
// сохраняется; сложный обработчик без явного `key` — откат на static.
// ---------------------------------------------------------------------------
mod scroll_tests {
    use crate::component::Component;
    use crate::runtime::parse::parse_template;
    use crate::vdom::{NodeKind, VElement, intern_key};

    /// Компонент без полей и реактивности.
    struct Null;
    impl Component for Null {
        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
        fn render(&self) -> VElement {
            VElement::container(intern_key(""), NodeKind::Column, Vec::new())
        }
    }

    /// Простой `@scroll="on_scroll"` остаётся в runtime: ключ узла — имя
    /// обработчика, атрибут `data-event-scroll` сохранён.
    #[test]
    fn scroll_plain_handler_stays_runtime() {
        let root = parse_template(
            r#"<div direction="vertical"><div @keyup="on_keyup" @scroll="on_scroll">content</div></div>"#,
            &Null,
        )
        .expect("простые @keyup/@scroll-обработчики не должны откатывать на static");
        let node = &root.children[0].children[0];
        // @keyup имеет приоритет над @scroll: ключ узла — имя @keyup-обработчика.
        assert_eq!(
            node.key, "on_keyup",
            "ключ обязан быть именем @keyup-обработчика"
        );
        assert_eq!(
            node.attr("data-event-keyup"),
            Some("on_keyup"),
            "атрибут data-event-keyup обязан сохраниться"
        );
        assert_eq!(
            node.attr("data-event-scroll"),
            Some("on_scroll"),
            "атрибут data-event-scroll обязан сохраниться"
        );
    }

    /// Сложный `@scroll="on_scroll(1, 2)"` без явного `key` — откат на static
    /// (`parse_template` возвращает None).
    #[test]
    fn scroll_complex_handler_falls_back_to_static() {
        assert!(
            parse_template(
                r#"<div direction="vertical"><div @scroll="on_scroll(1, 2)">content</div></div>"#,
                &Null,
            )
            .is_none(),
            "сложный @scroll-обработчик без явного key обязан откатывать на static"
        );
    }

    /// Приоритет ключа: если у узла есть и `@click`, и `@scroll` — ключом
    /// становится обработчик `@click` (`@scroll` в списке приоритетов
    /// последним), а `data-event-scroll` сохраняется: доставка по имени
    /// работает для обоих обработчиков независимо.
    #[test]
    fn scroll_key_priority_below_click() {
        let root = parse_template(
            r#"<div direction="vertical"><div @click="on_click" @scroll="on_scroll">content</div></div>"#,
            &Null,
        )
        .expect("простые @click/@scroll не должны откатывать на static");
        let node = &root.children[0].children[0];
        assert_eq!(
            node.key, "on_click",
            "@click выигрывает у @scroll в приоритете ключа"
        );
        assert_eq!(
            node.attr("data-event-scroll"),
            Some("on_scroll"),
            "data-event-scroll обязан сохраниться"
        );
    }
}

// ---------------------------------------------------------------------------
// Runtime-цепочки `v-if`/`v-else-if`/`v-else` и однократные диагностики
// (0.25.0, S2.5)
// ---------------------------------------------------------------------------
mod v_else_tests {
    use crate::component::Component;
    use crate::runtime::diag::{clear_diagnostics, take_diagnostics};
    use crate::runtime::parse::parse_template;
    use crate::vdom::{NodeKind, VElement, intern_key};

    struct FieldsComp {
        show: bool,
        second: bool,
        count: i64,
    }

    impl Component for FieldsComp {
        fn render(&self) -> VElement {
            VElement::container(intern_key(""), NodeKind::Column, Vec::new())
        }

        fn eval_field(&self, name: &str) -> Option<String> {
            match name {
                "show" => Some(self.show.to_string()),
                "second" => Some(self.second.to_string()),
                "count" => Some(self.count.to_string()),
                _ => None,
            }
        }

        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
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

    fn collect_texts(node: &VElement) -> Vec<String> {
        let mut out = Vec::new();
        texts(node, &mut out);
        out
    }

    #[test]
    fn v_else_chain_selects_first_true_branch() {
        let tpl = r#"<div direction="vertical">
  <span v-if="show">first</span>
  <span v-else-if="second">second</span>
  <span v-else>fallback</span>
</div>"#;
        let both = FieldsComp {
            show: true,
            second: true,
            count: 0,
        };
        let tree = parse_template(tpl, &both).expect("цепочка с v-if/v-else-if/v-else");
        assert_eq!(collect_texts(&tree), vec!["first".to_owned()]);

        let second = FieldsComp {
            show: false,
            second: true,
            count: 0,
        };
        let tree = parse_template(tpl, &second).expect("ветка v-else-if");
        assert_eq!(collect_texts(&tree), vec!["second".to_owned()]);

        let none = FieldsComp {
            show: false,
            second: false,
            count: 0,
        };
        let tree = parse_template(tpl, &none).expect("ветка v-else");
        assert_eq!(collect_texts(&tree), vec!["fallback".to_owned()]);
    }

    #[test]
    fn v_else_if_evaluates_expressions_like_v_if() {
        let tpl = r#"<div direction="vertical"><span v-if="count > 5">high</span><span v-else-if="count > 0">low</span><span v-else>zero</span></div>"#;
        let cases = [(7, "high"), (3, "low"), (0, "zero")];
        for (count, expected) in cases {
            let comp = FieldsComp {
                show: false,
                second: false,
                count,
            };
            let tree = parse_template(tpl, &comp).expect("выражения в цепочке");
            assert_eq!(
                collect_texts(&tree),
                vec![expected.to_owned()],
                "count={count}"
            );
        }
    }

    #[test]
    fn v_else_chain_at_root_preserves_positional_key() {
        let tpl = r#"<div v-if="show">a</div>
<div v-else-if="second">b</div>
<div v-else>c</div>"#;
        let comp = FieldsComp {
            show: false,
            second: true,
            count: 0,
        };
        let tree = parse_template(tpl, &comp).expect("цепочка в корне");
        assert_eq!(tree.children.len(), 1, "рендерится только одна ветка");
        assert_eq!(tree.children[0].key, ".1", "ключ ветки — её позиция");
        assert_eq!(collect_texts(&tree), vec!["b".to_owned()]);
    }

    #[test]
    fn v_else_chain_keeps_following_siblings() {
        let tpl = r#"<div direction="vertical"><div v-if="show">a</div><div v-else>b</div><div>after</div></div>"#;
        let comp = FieldsComp {
            show: false,
            second: false,
            count: 0,
        };
        let tree = parse_template(tpl, &comp).expect("цепочка + сосед");
        assert_eq!(
            collect_texts(&tree),
            vec!["b".to_owned(), "after".to_owned()]
        );
    }

    #[test]
    fn orphan_else_and_unsupported_directives_emit_single_info() {
        let comp = FieldsComp {
            show: false,
            second: false,
            count: 0,
        };
        clear_diagnostics();
        for _ in 0..3 {
            assert!(
                parse_template("<div v-else>x</div>", &comp).is_none(),
                "v-else без v-if — None (откат на static)"
            );
            assert!(
                parse_template("<div v-else-if=\"show\">x</div>", &comp).is_none(),
                "v-else-if без v-if — None (откат на static)"
            );
            assert!(
                parse_template("<window v-else></window>", &comp).is_none(),
                "v-else на корне <window> без v-if — None"
            );
            assert!(
                parse_template(r#"<div v-for="item in items">{{ item }}</div>"#, &comp).is_none(),
                "v-for не поддержан — откат на static"
            );
            assert!(
                parse_template(r#"<div v-unknown="x">y</div>"#, &comp).is_none(),
                "неизвестная v-* директива — откат на static"
            );
            assert!(
                parse_template(r#"<div @focus="on_focus">y</div>"#, &comp).is_none(),
                "неизвестный @-обработчик — откат на static"
            );
        }
        let messages = take_diagnostics();
        let count = |needle: &str| messages.iter().filter(|m| m.contains(needle)).count();
        assert_eq!(
            count("v-else-if/v-else without preceding v-if"),
            1,
            "одно info-сообщение на осиротевший v-else: {messages:?}"
        );
        assert_eq!(
            count("directive v-for is not supported"),
            1,
            "v-for: одно сообщение: {messages:?}"
        );
        assert_eq!(
            count("directive v-unknown is not supported"),
            1,
            "v-unknown: одно сообщение: {messages:?}"
        );
        assert_eq!(
            count("handler @focus is not supported"),
            1,
            "@focus: одно сообщение: {messages:?}"
        );
        clear_diagnostics();
    }
}
