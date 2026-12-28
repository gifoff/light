//! Построение одного элемента (контейнер или лист): тип узла, базовый
//! размер шрифта заголовков, CSS-каскад, стиль и атрибуты.
//!
//! Вынесено из [`crate::runtime::parse`], чтобы держать размер файла в
//! пределах разумных (лимит ~500 строк).

use light_css::{ElementView, StylePatch, Stylesheet, cascade_patch};

use crate::{
    component::{Component, WindowConfig},
    vdom::{Align, NodeKind, Overflow, VElement, intern_key},
};

#[cfg(feature = "image-support")]
use crate::vdom::ImageData;

use super::css::element_view;
use super::custom::build_children;
use super::diag::{orphan_else_once, unsupported_directive_once};
use super::fields::{build_checkbox, build_radio, build_select, build_text_field};
use super::parse::{
    build_custom_element, eval_v_if, is_plain_event_handler, normalize_event_handler, parse_fail,
};
use super::style::{
    attr_value, build_style, collect_meta, is_unsupported_directive, resolve_button_type,
    resolve_disabled,
};

const HEADING_SIZES: [(u8, f32); 5] = [(1, 32.0), (2, 24.0), (3, 20.0), (4, 18.0), (5, 16.0)];

/// Базовый размер шрифта для заголовков `h1`–`h5`.
fn heading_font(tag: &str) -> Option<f32> {
    let num = tag.strip_prefix('h')?.parse::<u8>().ok()?;
    HEADING_SIZES
        .iter()
        .find(|(n, _)| *n == num)
        .map(|(_, size)| *size)
}

enum ElementKind {
    Container(NodeKind),
    TextLeaf,
    Checkbox,
    Radio,
    Select,
    /// Изображение (`<image>`): PNG-данные и `alt`.
    #[cfg(feature = "image-support")]
    Image(ImageData, String),
}

/// Строит один элемент (контейнер или лист) вместе со стилем, тегом, атрибутами
/// и, если задан `window_config`, настройками окна.
///
/// `stylesheet` — CSS-каскад (0.22.0): совпавшие правила применяются к стилю
/// элемента через [`StylePatch`] (приоритет: дефолт → CSS → инлайн-атрибуты).
/// `ancestors` — цепочка предков (от корня к непосредственному родителю) для
/// матчинга селекторов с комбинаторами; сам элемент добавляется в неё
/// перед сборкой дочерних узлов.
/// Внутренний: фабрика элемента (используется кастомными элементами).
pub(crate) fn build_element<'a, C: Component + ?Sized>(
    element: &'a light_fw_html::Element,
    key: &str,
    window_config: Option<WindowConfig>,
    component: &C,
    stylesheet: Option<&Stylesheet>,
    ancestors: &mut Vec<ElementView<'a>>,
) -> Option<VElement> {
    build_element_inner(
        element,
        key,
        window_config,
        component,
        stylesheet,
        ancestors,
        false,
    )
}

/// Строит элемент, выбранный как ветка цепочки `v-if`/`v-else-if`/`v-else`.
///
/// Отличается от [`build_element`] только тем, что атрибуты цепочки
/// (`v-else-if`/`v-else`) допустимы: условие ветки уже проверено в
/// [`build_children`](super::custom::build_children). При обычном вызове
/// [`build_element`] `v-else-if`/`v-else` без `v-if` — ошибка разбора (откат).
pub(crate) fn build_branch_element<'a, C: Component + ?Sized>(
    element: &'a light_fw_html::Element,
    key: &str,
    window_config: Option<WindowConfig>,
    component: &C,
    stylesheet: Option<&Stylesheet>,
    ancestors: &mut Vec<ElementView<'a>>,
) -> Option<VElement> {
    build_element_inner(
        element,
        key,
        window_config,
        component,
        stylesheet,
        ancestors,
        true,
    )
}

#[allow(clippy::too_many_arguments)]
fn build_element_inner<'a, C: Component + ?Sized>(
    element: &'a light_fw_html::Element,
    key: &str,
    window_config: Option<WindowConfig>,
    component: &C,
    stylesheet: Option<&Stylesheet>,
    ancestors: &mut Vec<ElementView<'a>>,
    allow_chain_attrs: bool,
) -> Option<VElement> {
    // `v-else-if`/`v-else` без предшествующего `v-if` — ошибка разбора
    // (откат на статическое дерево) с однократным info-сообщением.
    if !allow_chain_attrs
        && (attr_value(&element.attrs, "v-else-if").is_some()
            || attr_value(&element.attrs, "v-else").is_some())
    {
        orphan_else_once();
        return None;
    }
    // Директива `v-if` (compile-time и runtime): если условие явно ложно — узел
    // не строится вообще (видимость «скрываем»). Поддерживаются простое поле
    // (`v-if="is_maximized"`), его инверсия (`v-if="!is_maximized"`) и
    // сложное выражение (`v-if="count > 0"`, S2 0.24.0) — см. [`eval_v_if`].
    // Если условие не удалось оценить (вызов метода, неизвестное поле, ошибка)
    // — откат на статическое дерево, где выражение скомпилировано и работает.
    if let Some(cond) = attr_value(&element.attrs, "v-if") {
        match eval_v_if(component, cond) {
            Some(false) => return None,
            Some(true) => {}
            None => {
                parse_fail(&element.name, "v-if", cond);
                return None;
            }
        }
    }
    // Литеральный `key="..."` делает статический арм `if __key == "<key>"`
    // рабочим и в runtime-дереве (ключи совпадают), поэтому сложный обработчик
    // с ключом диспетчеризуется штатно. Без ключа ключом узла стала бы строка
    // выражения — ветки для неё нет: откатываемся на static, где выражение
    // скомпилировано (это же лечит потерю клика у `@click="f(1)"`).
    let has_explicit_key = attr_value(&element.attrs, "key").is_some_and(|k| {
        let k = k.trim();
        !k.is_empty() && !k.starts_with(':')
    });
    for attr in &element.attrs {
        // `v-if` уже обработан выше; атрибуты ветки цепочки проверены в
        // `build_children` — пропускаем их здесь.
        if attr.name == "v-if"
            || (allow_chain_attrs && (attr.name == "v-else-if" || attr.name == "v-else"))
        {
            continue;
        }
        if is_unsupported_directive(&attr.name) {
            unsupported_directive_once(&attr.name);
            return None;
        }
        // Сложный обработчик (`f(1)`, `Dom::…`) runtime не диспетчеризует
        // (ветки `invoke_handler` генерируются только для простых имён).
        // Без литерального ключа это молчаливая потеря события — откатываемся
        // на статическое дерево, где выражение работает.
        if attr.name.starts_with('@') && !has_explicit_key && !is_plain_event_handler(&attr.value) {
            parse_fail(&element.name, &attr.name, &attr.value);
            return None;
        }
    }
    let (kind, default_font) = match element.name.as_str() {
        "div" | "span" => {
            let direction = attr_value(&element.attrs, "direction");
            let node_kind = match direction {
                // `vertical` и отсутствие атрибута — стандартная колонка (по
                // умолчанию); `horizontal` — ряд. Любое другое значение не
                // является ошибкой: родитель выравнивает его через `align-items`.
                None | Some("vertical") => NodeKind::Column,
                Some("horizontal") => NodeKind::Row,
                Some(bad) => {
                    parse_fail(&element.name, "direction", bad);
                    NodeKind::Column
                }
            };
            (ElementKind::Container(node_kind), None)
        }
        "h1" | "h2" | "h3" | "h4" | "h5" => {
            let font = heading_font(&element.name)?;
            (ElementKind::Container(NodeKind::Column), Some(font))
        }
        "titlebar" => (ElementKind::Container(NodeKind::TitleBar), None),
        "template" => (ElementKind::Container(NodeKind::Column), None),
        "window" => (ElementKind::Container(NodeKind::Window), None),
        "button" => {
            let disabled = resolve_disabled(&element.attrs, component)?;
            let button_type = resolve_button_type(&element.attrs, component)?;
            (
                ElementKind::Container(NodeKind::Button {
                    disabled,
                    button_type,
                }),
                None,
            )
        }
        "text" | "password" => (ElementKind::TextLeaf, None),
        "checkbox" => (ElementKind::Checkbox, None),
        "radio" => (ElementKind::Radio, None),
        "select" => (ElementKind::Select, None),
        // `<image>`: PNG читается с диска в runtime; `width`/`height` обрабатываются
        // общим путём стилей ниже (layout берёт их против intrinsic-размера).
        #[cfg(feature = "image-support")]
        "image" => {
            let src = attr_value(&element.attrs, "src")
                .map(str::trim)
                .filter(|s| !s.is_empty());
            // Атрибут обязателен (тот же контракт, что в compile-time макросе).
            let Some(src) = src else {
                parse_fail(&element.name, "src", "");
                return None;
            };
            // Слэш-направление допускаем: шаблон может писать `assets\x.png`.
            let src = src.replace('\\', "/");
            let alt = attr_value(&element.attrs, "alt")
                .unwrap_or_default()
                .to_owned();
            // Файл читается относительно CWD — `light dev` работает в каталоге
            // проекта (как и macro: путь из `src` относителен к Cargo.toml).
            let bytes = match std::fs::read(&src) {
                Ok(bytes) => bytes,
                Err(e) => {
                    eprintln!("light: <image> не удалось прочитать файл {src:?}: {e}");
                    return None;
                }
            };
            let image = match ImageData::from_png(bytes) {
                Ok(image) => image,
                Err(e) => {
                    eprintln!("light: <image> не удалось декодировать PNG {src:?}: {e}");
                    return None;
                }
            };
            (ElementKind::Image(image, alt), None)
        }
        #[cfg(not(feature = "image-support"))]
        "image" => {
            // Явное сообщение вместо «неподдерживаемый тег»: тег известен, но
            // фича выключена. Формулировка как в compile-time макросе.
            eprintln!(
                "light: тег <image> недоступен: Cargo-фича `image-support` выключена\n \
                 help: включите её в зависимости, например \
                 `light-fw = {{ features = [\"image-support\"] }}`"
            );
            return None;
        }
        // Нестандартный тег: ищем зарегистрированную фабрику плагина (Plugin API,
        // Этап 3). Если плагин подключён — строим кастомный элемент через его
        // render(); если нет — это неподдерживаемый тег (откат как раньше).
        _ => match build_custom_element(element, key, component, stylesheet, ancestors) {
            Some(custom) => return Some(custom),
            None => {
                parse_fail(&element.name, "tag", &element.name);
                return None;
            }
        },
    };
    // CSS-каскад (0.22.0): применяем совпавшие правила к стилю элемента.
    // Ошибка `patch.apply` — откат на статическое дерево.
    let view = element_view(element);
    let patch: Option<StylePatch> = match stylesheet {
        Some(sheet) => {
            let (p, errors) = cascade_patch(sheet, &view, ancestors);
            if !errors.is_empty() {
                let msg = errors
                    .iter()
                    .map(|e| e.message.as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                parse_fail(&element.name, "css", &msg);
                return None;
            }
            Some(p)
        }
        None => None,
    };
    let leaf = match &kind {
        ElementKind::Container(node_kind) => {
            // Сам элемент — родитель для дочерних узлов (цепочка предков).
            ancestors.push(view);
            let children = build_children(
                &element.children,
                key,
                node_kind,
                component,
                stylesheet,
                ancestors,
            )?;
            ancestors.pop();
            VElement::container(intern_key(key), node_kind.clone(), children)
        }
        ElementKind::TextLeaf => build_text_field(element, key, component)?,
        ElementKind::Checkbox => build_checkbox(element, key, component)?,
        ElementKind::Radio => build_radio(element, key, component)?,
        ElementKind::Select => build_select(element, key, component)?,
        #[cfg(feature = "image-support")]
        ElementKind::Image(image, alt) => {
            // `ImageData` — дешёвый clone (Arc-подложка), alt — короткий String.
            VElement::leaf(
                intern_key(key),
                NodeKind::RuntimeImage {
                    image: image.clone(),
                    alt: alt.clone(),
                },
            )
        }
    };
    let style = build_style(
        &element.name,
        &element.attrs,
        default_font,
        component,
        patch.as_ref(),
    )?;
    let (raw_tag, raw_attrs) = collect_meta(&element.attrs, &element.name);
    let tag = intern_key(&raw_tag);
    let mut attrs: Vec<(&'static str, String)> = raw_attrs
        .into_iter()
        .map(|(name, value)| (intern_key(&name), value))
        .collect();
    // Для элементов с v-model сохраняем имя поля как data-атрибут, чтобы
    // макрос-генерируемый dispatch_vmodel мог написать новое значение
    // по ключу узла (runtime-дерево использует позиционные ключи).
    if let Some(model) = attr_value(&element.attrs, "v-model") {
        attrs.push(("data-v-model", model.to_owned()));
    }
    // Для radio дополнительно сохраняем data-value (значение этого варианта).
    if element.name == "radio"
        && let Some(val) = attr_value(&element.attrs, "value")
    {
        attrs.push(("data-value", val.to_owned()));
    }
    // Runtime-обработчики ВСЕХ событий (0.22.0): имя каждого обработчика
    // сохраняется в узле отдельным атрибутом `data-event-<event>`. Общий
    // атрибут `data-event` не годится: `VElement::attr` возвращает ПЕРВУЮ
    // совпадающую пару, и второй обработчик (например `@mouseleave`) оставался
    // невидимым (баг 6-го раунда E2E). Окно доставляет событие через
    // `Component::invoke_handler` (devtools.rs L454–483), где сгенерированные
    // ветки читают свой атрибут и вызывают СВОЙ метод по каждому варианту
    // независимо от ключа узла. Атрибуты покрывают 9 событий; `@click` не
    // дублируется: для него работает существующий путь `dispatch_by_name`
    // (ключ узла = имя обработчика).
    for (attr, data_attr) in [
        ("@dblclick", "data-event-dblclick"),
        ("@mousedown", "data-event-mousedown"),
        ("@mouseup", "data-event-mouseup"),
        ("@mouseenter", "data-event-enter"),
        ("@mouseleave", "data-event-leave"),
        ("@mousemove", "data-event-move"),
        ("@keydown", "data-event-keydown"),
        ("@keyup", "data-event-keyup"),
        ("@scroll", "data-event-scroll"),
    ] {
        if let Some(handler) = attr_value(&element.attrs, attr) {
            let name = normalize_event_handler(handler);
            if !name.is_empty() {
                attrs.push((intern_key(data_attr), name));
            }
        }
    }
    let mut elem = leaf.with_style(style).with_tag(tag).with_attrs(attrs);
    if let Some(cfg) = window_config {
        elem = elem.with_window(cfg);
    }
    // Заголовки `h1`–`h5`: текст внутри центрируется (`justify-content="center"`),
    // чтобы заголовок отображался по центру, когда родитель имеет
    // `align-items="center"`. Ширина остаётся auto (max-content) — layout.rs
    // сам решает stretch через `flow.stretch` (stretch только при
    // `align_items == Start`).
    let is_heading = matches!(element.name.as_str(), "h1" | "h2" | "h3" | "h4" | "h5");
    if is_heading
        && matches!(&kind, ElementKind::Container(NodeKind::Column))
        && let Some(child) = elem.children.first_mut()
    {
        child.style.justify_content = Align::Center;
    }
    // Button клипит содержимое по своим границам (аналог overflow:hidden в CSS),
    // но ТОЛЬКО при явном width: без width кнопка Auto по max-content и overflow
    // ломает intrinsic-размер (схлопывается до min-content).
    if matches!(&kind, ElementKind::Container(NodeKind::Button { .. }))
        && attr_value(&element.attrs, "width").is_some()
    {
        let mut s = elem.style;
        s.overflow_x = Overflow::Hidden;
        s.overflow_y = Overflow::Hidden;
        elem = elem.with_style(s);
    }
    Some(elem)
}
