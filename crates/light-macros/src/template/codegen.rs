//! Р РµР°Р»РёР·Р°С†РёСЏ Р°С‚СЂРёР±СѓС‚Р° `#[template]`: С‡С‚РµРЅРёРµ HTML-С„Р°Р№Р»Р° Рё СЂР°Р·СЂРµС€РµРЅРёРµ
//! `<include>` РЅР° СЌС‚Р°РїРµ Р С”Р С•Р СР С—Р С‘Р В»РЎРЏРЎвЂ Р С‘Р С‘, РіРµРЅРµСЂР°С†РёСЏ СЂРµР°Р»РёР·Р°С†РёРё `Component`.

use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::{Ident, LitStr};

use super::attrs::escape_format;
use super::css::StaticElement;
use super::expressions::compile_expression;
use super::keys::KeyExpr;
use super::keys::{child_key, condition_token, element_directive, has_attr, parse_for, static_key};
use super::parser::Generator;
use super::tokens::{
    extract_attr_interpolation, is_plain_click_handler, is_plain_mouse_handler,
    normalize_click_name, normalize_mouse_name, split_path, to_ident,
};
use super::validation::{attr_value, validate_a11y_attrs, validate_attrs};
use super::window::parse_bool;
use light_fw_html::{Element, Node, Segment};

/// Атрибуты, которые **не** передаются плагину (директивы каркаса).
///
/// Правило обязано совпадать с `is_skipped_plugin_attr` в
/// `light-vdom/src/runtime/parse.rs` (runtime не может вызвать этот код —
/// список дублируется осознанно, оба места ссылаются друг на друга).
///
/// Передаются: обычные атрибуты, `v-model` (как имя поля для `on_event`),
/// `:attr` (резолвится в значение поля). Не передаются: `@*` (события),
/// `v-*` кроме `v-model`, `key`, `:id` и `:class` (CSS не применяется к корню
/// кастомного элемента).
fn is_skipped_plugin_attr(name: &str) -> bool {
    name.starts_with('@')
        || (name.starts_with("v-") && name != "v-model")
        || name == "key"
        || name == ":id"
        || name == ":class"
}

/// Является ли обработчик «полным вызовом»: с непустыми аргументами
/// (`self.open('x')`) или `::`-выражением (`Dom::window().map(...)`). В таком
/// случае `handler_call` уже возвращает готовый вызов, и добавлять `()`
/// сверху нельзя (метод-ссылка + `#call();` — E0615).
fn is_full_handler_call(handler: &str) -> bool {
    let trimmed = handler.trim();
    let has_non_empty_args = trimmed
        .find('(')
        .and_then(|i| {
            let rest = &trimmed[i..];
            let close = rest.rfind(')')?;
            let inner = rest[1..close].trim();
            (!inner.is_empty()).then_some(())
        })
        .is_some();
    has_non_empty_args || trimmed.contains("::")
}

impl Generator {
    /// Выражение пути с учётом локальных переменных `v-for`.
    ///
    /// Если первый сегмент совпадает с именем переменной цикла, путь строится
    /// от неё (`item`, `item.name()`), иначе — от `self` (`self.items()`).
    pub(super) fn path_expr(&self, path: &str) -> syn::Result<TokenStream> {
        let segments = split_path(path)?;
        let is_local = segments
            .first()
            .is_some_and(|first| self.scopes.iter().any(|name| name == first));
        let mut expr = if is_local {
            let ident = to_ident(&segments[0])?;
            quote!(#ident)
        } else {
            quote!(self)
        };
        let start = if is_local { 1 } else { 0 };
        for segment in &segments[start..] {
            let ident = to_ident(segment)?;
            expr = quote!(#expr.#ident());
        }
        Ok(expr)
    }

    /// Выражение видимости элемента: `:visible="path"` (динамически) либо
    /// атрибут-флаг `visible`/`visible="false"` (статически).
    pub(super) fn visible_token(&self, element: &Element) -> syn::Result<TokenStream> {
        if let Some(path) = attr_value(&element.attrs, ":visible") {
            let expr = self.path_expr(path)?;
            return Ok(quote!(#expr));
        }
        let visible = match attr_value(&element.attrs, "visible") {
            Some(value) if value.trim().is_empty() => true,
            Some(value) => parse_bool(value),
            None => true,
        };
        Ok(quote!(#visible))
    }

    /// Порядок отрисовки/хит-теста `z`: `:z="path"` (динамически) либо
    /// целочисленный атрибут `z` (статически, по умолчанию `0`).
    pub(super) fn z_token(&self, element: &Element) -> syn::Result<TokenStream> {
        if let Some(path) = attr_value(&element.attrs, ":z") {
            return self.path_expr(path);
        }
        let Some(value) = attr_value(&element.attrs, "z") else {
            return Ok(quote!(0));
        };
        let number: i32 = value.trim().parse().map_err(|_| {
            syn::Error::new(
                Span::call_site(),
                format!(
                    "нечисловое значение z=\"{value}\" у <{}>: ожидается целое",
                    element.name
                ),
            )
        })?;
        Ok(quote!(#number))
    }

    /// Регистрирует пользовательскую проверку поля (`:validator="метод"`).
    pub(super) fn record_field_validator(
        &mut self,
        element: &Element,
        key: &KeyExpr,
    ) -> syn::Result<()> {
        let Some(name) = attr_value(&element.attrs, ":validator") else {
            return Ok(());
        };
        let name = name.trim();
        if name.is_empty() {
            return Err(syn::Error::new(
                Span::call_site(),
                format!("пустое значение :validator у <{}>", element.name),
            ));
        }
        let key_string = match key {
            KeyExpr::Lit(value) => value.clone(),
            KeyExpr::Dyn(_) => {
                return Err(syn::Error::new(
                    Span::call_site(),
                    ":validator не поддерживается внутри v-for",
                ));
            }
        };
        let call = self.handler_call(name, Some(quote!(__value)))?;
        self.field_validators.push((key_string, call));
        Ok(())
    }

    /// Регистрирует пользовательскую проверку формы (`@validate="метод"`).
    pub(super) fn record_form_validator(
        &mut self,
        element: &Element,
        key: &KeyExpr,
    ) -> syn::Result<()> {
        let Some(name) = attr_value(&element.attrs, "@validate") else {
            return Ok(());
        };
        let name = name.trim();
        if name.is_empty() {
            return Err(syn::Error::new(
                Span::call_site(),
                format!("пустое значение @validate у <{}>", element.name),
            ));
        }
        let key_string = match key {
            KeyExpr::Lit(value) => value.clone(),
            KeyExpr::Dyn(_) => {
                return Err(syn::Error::new(
                    Span::call_site(),
                    "@validate не поддерживается внутри v-for",
                ));
            }
        };
        let call = self.handler_call(name, None)?;
        self.form_validators.push((key_string, call));
        Ok(())
    }

    /// Собирает содержимое текстового узла с учётом локальных переменных.
    pub(super) fn content_expr(&self, segments: &[Segment]) -> syn::Result<TokenStream> {
        match segments {
            [] => Ok(quote!(::std::string::String::new())),
            [Segment::Literal(literal)] => Ok(quote!(::std::string::String::from(#literal))),
            [Segment::Path(path)] => {
                let expr = self.path_expr(path)?;
                Ok(quote!(::std::string::ToString::to_string(&(#expr))))
            }
            [Segment::Expression(expression)] => {
                // `null` → пустая строка.
                match compile_expression(self, &expression.raw, Some(&expression.position))? {
                    Some(expr) => Ok(quote!(::std::string::ToString::to_string(&(#expr)))),
                    None => Ok(quote!(::std::string::String::new())),
                }
            }
            _ => {
                let mut format_string = String::new();
                let mut args = Vec::new();
                for segment in segments {
                    match segment {
                        Segment::Literal(literal) => {
                            format_string.push_str(&escape_format(literal));
                        }
                        Segment::Path(path) => {
                            format_string.push_str("{}");
                            args.push(self.path_expr(path)?);
                        }
                        Segment::Expression(expression) => {
                            // `null` → в тексте пусто (заглушка не добавляется).
                            if let Some(expr) = compile_expression(
                                self,
                                &expression.raw,
                                Some(&expression.position),
                            )? {
                                format_string.push_str("{}");
                                args.push(quote!(::std::string::ToString::to_string(&(#expr))));
                            }
                        }
                    }
                }
                Ok(quote!(::std::format!(#format_string, #(#args),*)))
            }
        }
    }

    /// Обходит список детей, собирая `if`/`else if`/`else`-цепочки
    /// `v-if`/`v-else-if`/`v-else` и раскрывая `v-for`.
    pub(super) fn gen_children(
        &mut self,
        children: &[Node],
        base: Option<&KeyExpr>,
    ) -> syn::Result<Vec<TokenStream>> {
        let mut stmts = Vec::new();
        let mut index = 0;
        while index < children.len() {
            let key = child_key(base, index);
            if let Some(condition) = element_directive(&children[index], "v-if") {
                let mut branches: Vec<(Option<&str>, &Node, KeyExpr)> = Vec::new();
                branches.push((Some(condition), &children[index], key));
                let mut next = index + 1;
                while next < children.len() {
                    let branch_key = child_key(base, next);
                    if let Some(condition) = element_directive(&children[next], "v-else-if") {
                        branches.push((Some(condition), &children[next], branch_key));
                    } else if has_attr(&children[next], "v-else") {
                        branches.push((None, &children[next], branch_key));
                        next += 1;
                        break;
                    } else {
                        break;
                    }
                    next += 1;
                }
                stmts.push(self.gen_chain(&branches)?);
                index = next;
            } else if element_directive(&children[index], "v-else-if").is_some()
                || has_attr(&children[index], "v-else")
            {
                return Err(syn::Error::new(
                    Span::call_site(),
                    "v-else-if/v-else должны следовать за v-if",
                ));
            } else {
                stmts.push(self.gen_push_node(&children[index], &key)?);
                index += 1;
            }
        }
        Ok(stmts)
    }

    /// Строит цепочку `if (cond) {…} else if (cond) {…} else {…}`.
    pub(super) fn gen_chain(
        &mut self,
        branches: &[(Option<&str>, &Node, KeyExpr)],
    ) -> syn::Result<TokenStream> {
        let mut chain = TokenStream::new();
        for (position, (condition, node, key)) in branches.iter().enumerate() {
            let body = self.gen_push_node(node, key)?;
            match condition {
                Some(condition) => {
                    let condition = condition_token(self, condition)?;
                    if position == 0 {
                        chain.extend(quote! { if #condition { #body } });
                    } else {
                        chain.extend(quote! { else if #condition { #body } });
                    }
                }
                None => chain.extend(quote! { else { #body } }),
            }
        }
        Ok(chain)
    }

    /// Добавляет узел (вместе с `v-for`) в текущий `__children`.
    pub(super) fn gen_push_node(&mut self, node: &Node, key: &KeyExpr) -> syn::Result<TokenStream> {
        match node {
            Node::Text(segments) => {
                let content = self.content_expr(segments)?;
                let key = key.token();
                Ok(quote! {
                    __children.push(::light_fw::vdom::VElement::leaf(
                        #key,
                        ::light_fw::vdom::NodeKind::Text { content: #content },
                    ));
                })
            }
            Node::Element(element) if element.name == "template" => {
                validate_attrs(&element.attrs, &["v-if", "v-else-if", "v-else", "v-for"])?;
                let pushes = self.gen_children(&element.children, Some(key))?;
                Ok(quote! { #(#pushes)* })
            }
            Node::Element(element) => {
                if let Some(spec) = attr_value(&element.attrs, "v-for") {
                    return self.gen_for_push(element, key, spec);
                }
                // Явный статический ключ (`key="..."`) переопределяет позиционный.
                let element = self.gen_element(element, &static_key(element, key))?;
                Ok(quote! { __children.push(#element); })
            }
        }
    }

    /// Раскрывает `v-for="item in items"` в цикл, повторяющий узел.
    pub(super) fn gen_for_push(
        &mut self,
        element: &Element,
        key: &KeyExpr,
        spec: &str,
    ) -> syn::Result<TokenStream> {
        let (item, collection) = parse_for(spec)?;
        let collection = self.path_expr(&collection)?;
        let item_ident = to_ident(&item)?;
        let loop_key = key.iteration();
        self.scopes.push(item);
        let body = self.gen_element(element, &loop_key);
        self.scopes.pop();
        let body = body?;
        Ok(quote! {
            for (__for_index, #item_ident) in
                ::std::iter::IntoIterator::into_iter(#collection).enumerate()
            {
                __children.push(#body);
            }
        })
    }

    /// Имя выключенной Cargo-фичи, которой принадлежит элемент `name`.
    ///
    /// Используется для понятной ошибки компиляции: если фича выключена, элемент
    /// не должен молча превращаться в «неизвестный».
    pub(super) fn disabled_element_feature(name: &str) -> Option<&'static str> {
        let feature = match name {
            "password" => "elements-input",
            "checkbox" => "elements-checkbox",
            "radio" => "elements-radio",
            "select" => "elements-select",
            "image" => "image-support",
            _ => return None,
        };
        let enabled = [
            ("elements-input", cfg!(feature = "elements-input")),
            ("elements-checkbox", cfg!(feature = "elements-checkbox")),
            ("elements-radio", cfg!(feature = "elements-radio")),
            ("elements-select", cfg!(feature = "elements-select")),
            ("image-support", cfg!(feature = "image-support")),
        ]
        .into_iter()
        .find(|(name, _)| *name == feature)
        .is_none_or(|(_, enabled)| enabled);
        (!enabled).then_some(feature)
    }

    /// Строит выражение `VElement` для элемента (без учёта `v-if`).
    pub(super) fn gen_element(
        &mut self,
        element: &Element,
        key: &KeyExpr,
    ) -> syn::Result<TokenStream> {
        validate_a11y_attrs(element)?;
        if let Some(feature) = Self::disabled_element_feature(&element.name) {
            return Err(syn::Error::new(
                Span::call_site(),
                format!(
                    "элемент <{}> недоступен: Cargo-фича `{}` выключена у крейта `light-fw`\n\
                     help: включите её в зависимости, например \
                     `light-fw = {{ features = [\"{}\"] }}`",
                    element.name, feature, feature
                ),
            ));
        }
        // Кастомный тег (ТЗ 0.19.0 Этап 4, Plugin API): объявлен в
        // `[package.metadata.light.provides.elements]` текущего пакета →
        // рендерится как `NodeKind::Custom` через плагинную фабрику
        // (`runtime::build_custom_element`), атрибуты и дети передаются ядром.
        // Прочие нестандартные теги — ошибка компиляции с подсказкой, как
        // объявить свой элемент.
        match element.name.as_str() {
            "div" => self.gen_container(element, key, None),
            "span" => self.gen_container(element, key, None),
            "h1" => self.gen_container(element, key, Some(32.0)),
            "h2" => self.gen_container(element, key, Some(24.0)),
            "h3" => self.gen_container(element, key, Some(20.0)),
            "h4" => self.gen_container(element, key, Some(18.0)),
            "h5" => self.gen_container(element, key, Some(16.0)),
            "button" => self.gen_button(element, key),
            "titlebar" => self.gen_titlebar(element, key),
            "text" => self.gen_text_field(element, key, false),
            "password" => self.gen_text_field(element, key, true),
            "checkbox" => self.gen_checkbox(element, key),
            "radio" => self.gen_radio(element, key),
            "select" => self.gen_select(element, key),
            "image" => self.gen_image(element, key),
            name if self.custom_tags.contains(name) => self.gen_custom_element(element, key),
            other => Err(syn::Error::new(
                Span::call_site(),
                format!(
                    "неизвестный элемент <{other}>; поддерживаются: \
                     <div>, <span>, <h1>…<h5>, <text>, <password>, <checkbox>, <radio>, \
                     <select>, <option>, <button>, <titlebar>, <image>, <include>, <window>. \
                     Для собственного элемента объявите тег в [package.metadata.light.provides] \
                     elements в Cargo.toml и реализуйте его через #[component] (Plugin API)"
                ),
            )),
        }
    }

    /// Кастомный элемент (плагин, ТЗ 0.19.0 Этап 4): объявлен в
    /// `[package.metadata.light.provides.elements]` текущего пакета.
    ///
    /// Статически генерируется как вызов `render_custom_static`: атрибуты из
    /// HTML (с интерполяцией `{{ field }}` и привязками `:name`) и дети
    /// передаются ядру, а ядро вызывает `render` фабрики (созданной через
    /// `#[linkme::distributed_slice(REGISTERED_COMPONENTS)]` в `#[component]`)
    /// и перекрашивает корень в `Custom(тег)` — точно так же, как в
    /// `runtime::build_custom_element` (одна и та же финализация
    /// `finish_custom_render`).
    ///
    /// Важно: генерирует **блок-выражение** (как `gen_container`), а не
    /// statement. Вызывающий код (`gen_push_node`) оборачивает результат в
    /// `__children.push(#element);` — поэтому здесь свой `let mut __children`
    /// создаётся внутри блока, а на выходе возвращается `VElement` как
    /// значение последнего выражения.
    pub(super) fn gen_custom_element(
        &mut self,
        element: &Element,
        key: &KeyExpr,
    ) -> syn::Result<TokenStream> {
        let tag_literal = element.name.clone();
        // Атрибуты кастомного элемента (статический путь): те же правила, что
        // в runtime-пути (`is_skipped_plugin_attr` в `light-vdom`) — набор
        // переданных атрибутов обязан совпадать с ним, а не со списком
        // `node_meta` (у нативных элементов свои директивы). Значения
        // вычисляются на этапе компиляции.
        // Если поле в `{{ field }}` не существует — компиляция упадёт:
        // ошибка интеграции ловится на этапе компиляции (в runtime-пути
        // `{{ … }}` остаётся как есть).
        let mut pairs = Vec::new();
        for attr in &element.attrs {
            let name = attr.name.as_str();
            if is_skipped_plugin_attr(name) {
                continue;
            }
            if let Some(base) = name.strip_prefix(':') {
                // `:name="expr"` — значение вычисляется на этапе компиляции.
                // `null` → атрибут пропущен.
                let base = base.to_owned();
                let value = compile_expression(self, &attr.value, None)?;
                if let Some(value) = value {
                    pairs.push(quote! {
                        (#base, ::std::string::ToString::to_string(&(#value)))
                    });
                }
            } else if let Some(field) = extract_attr_interpolation(&attr.value) {
                // `name="{{ field }}"` — интерполяция с сохранением префикса
                // и суффикса вокруг блока (как `a{{ val }}b` → `a<val>b`).
                let start = attr.value.find("{{").unwrap();
                let end = attr.value.find("}}").unwrap();
                let prefix = &attr.value[..start];
                let suffix = &attr.value[end + 2..];
                let value = self.path_expr(&field)?;
                pairs.push(quote! {
                    (#name, format!("{0}{1}{2}", #prefix, #value, #suffix))
                });
            } else {
                // Литеральное значение.
                let name = name.to_owned();
                let value = &attr.value;
                pairs.push(quote! {
                    (#name, ::std::string::String::from(#value))
                });
            }
        }
        self.ancestors.push(StaticElement::from_element(element));
        let pushes = self.gen_children(&element.children, Some(key))?;
        self.ancestors.pop();
        let key = key.token();
        // `@click`/`@mouseenter` и т. п. на кастомном элементе работают и в
        // статическом пути (см. `gen_container`).
        self.push_events(element, &key)?;
        Ok(quote! {{
            let mut __children = ::std::vec::Vec::new();
            #(#pushes)*
            ::light_fw::plugins::render_custom_static(
                #tag_literal,
                #key,
                ::std::vec![#(#pairs),*],
                __children,
            )
        }})
    }

    /// Ветви обработчиков событий элемента; регистрируются в `arms`.
    pub(super) fn push_events(&mut self, element: &Element, key: &TokenStream) -> syn::Result<()> {
        let branches = self.event_branches(element)?;
        if !branches.is_empty() {
            self.arms.push(quote! {
                if __key == #key {
                    #(#branches)*
                    __handled = true;
                }
            });
        }
        self.push_runtime_handlers(element, key)
    }

    /// Регистрирует runtime-обработчики элемента (`click_handlers` +
    /// `event_handlers`), НЕ добавляя статических веток `dispatch`.
    ///
    /// Нужен и `push_events` (контейнеры/кнопки/кастомные), и генераторам
    /// form-элементов, которые собирают ветки вручную (v-model). Отдельно от
    /// `push_events`, потому что его арм-блок ставит `__handled = true` при
    /// совпадении ключа — у листовых элементов это «съело» бы необработанные
    /// события (тихая деградация).
    pub(super) fn push_runtime_handlers(
        &mut self,
        element: &Element,
        key: &TokenStream,
    ) -> syn::Result<()> {
        // Запоминаем @click для runtime-диспетчеризации (фича `runtime-templates`):
        // имя обработчика (без скобок вызова) сопоставляется в `invoke_handler`.
        // Ключи не дедуплицируются: у двух узлов с одним и тем же именем — один
        // рабочий обработчик, что нужно для runtime-дерева, где имя = ключ узла.
        if let Some(handler) = attr_value(&element.attrs, "@click")
            && is_plain_click_handler(handler)
        {
            let name = normalize_click_name(handler);
            let call = self.handler_call(handler, None)?;
            self.click_handlers.push((key.clone(), (call, name)));
        }
        // 0.22.0: runtime-доставка ВСЕХ событий. Для каждого обработчика — ветка
        // `invoke_handler`, которая проверяет вариант события, находит узел по
        // ключу (`__root.get(__handler)`) и сверяет СВОЙ `data-event-*` атрибут
        // с именем обработчика (приём 0.21.0, обобщён).
        self.push_event_handler(
            element,
            "@dblclick",
            "data-event-dblclick",
            "Dblclick",
            quote!(::light_fw::vdom::Event::Dblclick),
            None,
        )?;
        self.push_event_handler(
            element,
            "@mousedown",
            "data-event-mousedown",
            "Mousedown",
            quote!(::light_fw::vdom::Event::Mousedown(__button)),
            Some(quote!(*__button)),
        )?;
        self.push_event_handler(
            element,
            "@mouseup",
            "data-event-mouseup",
            "Mouseup",
            quote!(::light_fw::vdom::Event::Mouseup(__button)),
            Some(quote!(*__button)),
        )?;
        self.push_event_handler(
            element,
            "@mouseenter",
            "data-event-enter",
            "Mouseenter",
            quote!(::light_fw::vdom::Event::Mouseenter),
            None,
        )?;
        self.push_event_handler(
            element,
            "@mouseleave",
            "data-event-leave",
            "Mouseleave",
            quote!(::light_fw::vdom::Event::Mouseleave),
            None,
        )?;
        self.push_event_handler(
            element,
            "@mousemove",
            "data-event-move",
            "Mousemove",
            quote!(::light_fw::vdom::Event::Mousemove { x: __x, y: __y }),
            Some(quote!(*__x, *__y)),
        )?;
        self.push_event_handler(
            element,
            "@keydown",
            "data-event-keydown",
            "Keydown",
            quote!(::light_fw::vdom::Event::Keydown(__info)),
            Some(quote!(__info.clone())),
        )?;
        self.push_event_handler(
            element,
            "@keyup",
            "data-event-keyup",
            "Keyup",
            quote!(::light_fw::vdom::Event::Keyup(__info)),
            Some(quote!(__info.clone())),
        )?;
        self.push_event_handler(
            element,
            "@scroll",
            "data-event-scroll",
            "Scroll",
            quote!(::light_fw::vdom::Event::Scroll(__info)),
            Some(quote!(__info.clone())),
        )?;
        Ok(())
    }

    /// Регистрирует runtime-ветку `invoke_handler` для обработчика `attr`.
    ///
    /// `variant` — имя варианта `Event` (для ключа дедупликации и для быстрого
    /// выхода в `invoke_handler`, см. §3.3); `event_pattern` — паттерн `Event`
    /// (без `if let`); `payload` — аргументы вызова метода (`None` —
    /// безаргументный обработчик). Сложные обработчики (`self.on(1)`,
    /// `::`-выражения) не диспетчеризуются — без литерального `key` такой шаблон
    /// откатывается на static (§1.4).
    pub(super) fn push_event_handler(
        &mut self,
        element: &Element,
        attr: &str,
        data_attr: &str,
        variant: &str,
        event_pattern: TokenStream,
        payload: Option<TokenStream>,
    ) -> syn::Result<()> {
        let Some(handler) = attr_value(&element.attrs, attr) else {
            return Ok(());
        };
        if !is_plain_mouse_handler(handler) {
            return Ok(());
        }
        let name = normalize_mouse_name(handler);
        if name.is_empty() {
            return Ok(());
        }
        let dedupe = format!("{variant}:{name}");
        if self.event_handlers.iter().any(|(key, _)| key == &dedupe) {
            return Ok(());
        }
        let has_args = payload.is_some() || is_full_handler_call(handler);
        let call = self.handler_call(handler, payload)?;
        // `handler_call` для имени без аргументов возвращает метод-ссылку
        // (`self.on_enter`) — её надо ВЫЗВАТЬ; с payload или для `Dom::…` он
        // возвращает готовый вызов. `#call;` у метод-ссылки — E0615
        // (тот же баг чинили в `event_branches`, см. CHANGELOG 0.19).
        let invocation = if has_args {
            quote!(#call)
        } else {
            quote!(#call())
        };
        let name_lit = LitStr::new(&name, Span::call_site());
        let arm = quote! {
            if let #event_pattern = __event_ref
                && let Some(node) = __root.get(__handler)
                && node.attr(#data_attr).is_some_and(|n| n == #name_lit)
            {
                #invocation;
                return true;
            }
        };
        self.event_handlers.push((dedupe, arm));
        Ok(())
    }

    /// Имя обработчика `@click` для runtime-диспетчеризации по имени.
    ///
    /// Убирает скобки вызова (`"increment()"` → `"increment"`), пробельные
    /// символы вокруг и ведущее `this.` — в runtime-дереве это имя становится
    /// ключом узла, а статический код макроса дотягивается до него через
    /// [`Component::invoke_handler`](crate::component::Component).
    /// Ветви `if`-проверок для всех событийных директив элемента.
    pub(super) fn event_branches(&self, element: &Element) -> syn::Result<Vec<TokenStream>> {
        let mut branches = Vec::new();
        let simple = [
            ("@click", "Click"),
            ("@dblclick", "Dblclick"),
            ("@mouseenter", "Mouseenter"),
            ("@mouseleave", "Mouseleave"),
        ];
        for (attr_name, variant) in simple {
            if let Some(handler) = attr_value(&element.attrs, attr_name) {
                let call = self.handler_call(handler, None)?;
                let variant = Ident::new(variant, Span::call_site());
                // `handler_call` возвращает:
                //  • полновесный вызов для явных аргументов: `self.open('x')`
                //    или для `::`-выражений: `Dom::window().map(...)`
                //  • метод-ссылку для имён и пустых скобок: `self.increment`
                let is_full_call = is_full_handler_call(handler);
                let body = if is_full_call {
                    quote! { #call }
                } else {
                    quote! { #call() }
                };
                branches.push(quote! {
                    if ::std::matches!(&__event, ::light_fw::vdom::Event::#variant) {
                        #body;
                        return true;
                    }
                });
            }
        }
        for (attr_name, variant) in [("@mousedown", "Mousedown"), ("@mouseup", "Mouseup")] {
            if let Some(handler) = attr_value(&element.attrs, attr_name) {
                let call = self.handler_call(handler, Some(quote!(*__button)))?;
                let variant = Ident::new(variant, Span::call_site());
                // `handler_call` с аргументом события уже вернул полновесный вызов.
                branches.push(quote! {
                    if let ::light_fw::vdom::Event::#variant(__button) = &__event {
                        #call;
                        return true;
                    }
                });
            }
        }
        if let Some(handler) = attr_value(&element.attrs, "@mousemove") {
            let call = self.handler_call(handler, Some(quote!(*__x, *__y)))?;
            branches.push(quote! {
                if let ::light_fw::vdom::Event::Mousemove { x: __x, y: __y } = &__event {
                    #call;
                    return true;
                }
            });
        }
        for (attr_name, variant) in [("@keydown", "Keydown"), ("@keyup", "Keyup")] {
            if let Some(handler) = attr_value(&element.attrs, attr_name) {
                let call = self.handler_call(handler, Some(quote!(__info.clone())))?;
                let variant = Ident::new(variant, Span::call_site());
                branches.push(quote! {
                    if let ::light_fw::vdom::Event::#variant(__info) = &__event {
                        #call;
                        return true;
                    }
                });
            }
        }
        // 0.23.0: `@scroll` — как `@keydown`/`@keyup`, но с `ScrollInfo` в
        // аргументах. В static-дерево попадает статическая ветка; runtime-
        // доставка — через `data-event-scroll` (см. `push_event_handler`).
        if let Some(handler) = attr_value(&element.attrs, "@scroll") {
            let call = self.handler_call(handler, Some(quote!(__info.clone())))?;
            branches.push(quote! {
                if let ::light_fw::vdom::Event::Scroll(__info) = &__event {
                    #call;
                    return true;
                }
            });
        }
        Ok(branches)
    }
}

#[cfg(test)]
mod is_skipped_plugin_attr_tests {
    use super::is_skipped_plugin_attr;

    #[test]
    fn skips_framework_directives() {
        // `@*`, `v-*` (кроме `v-model`), `key`, `:id`, `:class` — каркас.
        assert!(is_skipped_plugin_attr("@click"));
        assert!(is_skipped_plugin_attr("@mouseenter"));
        assert!(is_skipped_plugin_attr("v-if"));
        assert!(is_skipped_plugin_attr("v-for"));
        assert!(is_skipped_plugin_attr("key"));
        assert!(is_skipped_plugin_attr(":id"));
        assert!(is_skipped_plugin_attr(":class"));
    }

    #[test]
    fn passes_plugin_attrs() {
        // Обычные атрибуты и `v-model` / `:attr` передаются плагину.
        assert!(!is_skipped_plugin_attr("v-model"));
        assert!(!is_skipped_plugin_attr(":src"));
        assert!(!is_skipped_plugin_attr(":validator"));
        assert!(!is_skipped_plugin_attr("season"));
        assert!(!is_skipped_plugin_attr("name"));
    }
}

#[cfg(test)]
mod content_expr_tests {
    use super::super::parser::Generator;
    use light_fw_html::{Expression, Position, Segment};
    use proc_macro2::TokenStream;
    use quote::quote;

    fn norm(tokens: &TokenStream) -> String {
        tokens
            .to_string()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn expr(raw: &str) -> Segment {
        Segment::Expression(Expression {
            raw: raw.to_owned(),
            position: Position {
                byte_offset: 0,
                line: 1,
                col: 1,
            },
        })
    }

    #[test]
    fn null_expression_is_empty_string() {
        let tokens = Generator::default().content_expr(&[expr("null")]).unwrap();
        assert_eq!(norm(&tokens), norm(&quote!(::std::string::String::new())));
    }

    #[test]
    fn expression_is_to_string() {
        let tokens = Generator::default()
            .content_expr(&[expr("count + 1")])
            .unwrap();
        assert_eq!(
            norm(&tokens),
            norm(&quote!(::std::string::ToString::to_string(
                &(self.count() + 1)
            )))
        );
    }

    #[test]
    fn literal_and_expression() {
        let tokens = Generator::default()
            .content_expr(&[Segment::Literal("Count: ".to_owned()), expr("count")])
            .unwrap();
        assert_eq!(
            norm(&tokens),
            norm(&quote!(::std::format!(
                "Count: {}",
                ::std::string::ToString::to_string(&(self.count()))
            )))
        );
    }

    #[test]
    fn null_in_mixed_is_skipped() {
        let tokens = Generator::default()
            .content_expr(&[
                Segment::Literal("a ".to_owned()),
                expr("null"),
                Segment::Literal("b".to_owned()),
            ])
            .unwrap();
        // `null` не добавляет заглушку: "a " + "" + "b" = "a b"
        // (заключительная запятая в `format!` — допустимая, токены идентичны).
        assert_eq!(norm(&tokens), norm(&quote!(::std::format!("a b",))));
    }
}
