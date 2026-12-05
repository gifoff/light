use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex, MutexGuard},
    time::Duration,
};

use light_css::{ElementView, Stylesheet};

use crate::{
    component::Component,
    plugins,
    vdom::{NodeKind, VElement, intern_key},
};

#[cfg(feature = "runtime-templates")]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(feature = "runtime-templates")]
use std::time::SystemTime;

#[cfg(feature = "runtime-templates")]
use super::css::collect_css_deps;
use super::css::{collect_styles, element_view};
use super::custom::{build_children, store_custom_instance};
/// Перенесено в [`super::element`]; реэкспортируется, чтобы путь
/// `crate::runtime::parse::build_element` оставался стабильным (используется в
/// тестах и в [`super::custom`]).
pub(crate) use super::element::build_element;
use super::fields::ROOT_KEY;
use super::style::{build_window_config, eval_simple, interpolate_attr_value};

/// Кэш одного шаблона: HTML-строка, её mtime, собранный stylesheet (если в
/// шаблоне есть CSS) и зависимости CSS-файлов (`<link rel="stylesheet">`)
/// для hot-reload.
///
/// [`VElement`] в кэш не кладётся: дерево пересобирается при каждом рендере,
/// чтобы `{{ поле }}` всегда вычислялось из актуального state компонента.
#[derive(Clone)]
#[cfg_attr(not(feature = "runtime-templates"), allow(dead_code))]
pub(crate) struct CachedTemplate {
    /// Содержимое HTML-шаблона.
    html: String,
    /// mtime файла шаблона (ср. hot-reload).
    template_mtime: Duration,
    /// Собранный stylesheet (`None`, если CSS-блоков нет).
    stylesheet: Option<Arc<Stylesheet>>,
    /// Зависимости CSS: `(путь, mtime)` для каждого `<link>`.
    css_deps: Vec<(PathBuf, Option<Duration>)>,
}

#[cfg_attr(not(feature = "runtime-templates"), allow(dead_code))]
/// Внутренний: кэш шаблонов (используется кастомными элементами).
pub(crate) static CACHE: LazyLock<Mutex<HashMap<&'static str, CachedTemplate>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[cfg_attr(not(feature = "runtime-templates"), allow(dead_code))]
/// Внутренний: доступ к кэшу (используется кастомными элементами).
pub(crate) fn cache() -> MutexGuard<'static, HashMap<&'static str, CachedTemplate>> {
    // Отравленное мутекс не является ошибкой, требующим возврата: мы просто
    // теряем кэш (разбор происходит заново) — допустимая деградация.
    CACHE.lock().unwrap_or_else(|guard| guard.into_inner())
}

/// Отмечен ли уже факт отката к статическому дереву (однократная диагностика).
#[cfg(feature = "runtime-templates")]
static FALLBACK_LOGGED: AtomicBool = AtomicBool::new(false);

/// Записывает однократный лог о том, что runtime-шаблон не разобрался и
/// используется статическое дерево из бинарника.
#[cfg(feature = "runtime-templates")]
fn log_fallback_once() {
    let _ = FALLBACK_LOGGED.compare_exchange(false, true, Ordering::Relaxed, Ordering::Relaxed);
}

/// Логирует ошибку разбора конкретного атрибута элемента.
/// В debug-сборках выводит диагностику; в release — тихо возвращает None.
#[cfg(debug_assertions)]
/// Внутренний: диагностика ошибки разбора (используется другими подмодулями).
#[cfg(debug_assertions)]
pub(crate) fn parse_fail(element: &str, attr_name: &str, attr_value: &str) {
    eprintln!(
        "light: runtime parse failed at {:?} (attr {:?}={:?})",
        element, attr_name, attr_value
    );
}
#[cfg(not(debug_assertions))]
/// Внутренний: диагностика ошибки разбора (release — тихо).
#[cfg(not(debug_assertions))]
pub(crate) fn parse_fail(_element: &str, _attr_name: &str, _attr_value: &str) {}

/// Имя обработчика события для runtime-диспетчеризации по имени.
///
/// Убирает скобки вызова (`"show_tip()"` → `"show_tip"`), пробельные
/// символы вокруг и ведущее `this.` — макрос-генерированный
/// [`Component::invoke_handler`](crate::component::Component::invoke_handler)
/// сопоставляет именно это имя. Аналог `normalize_click` в `custom.rs`,
/// но для мышиных событий (0.21.0: `@mouseenter`/`@mouseleave` на
/// контейнерах в runtime-шаблонах).
pub(crate) fn normalize_event_handler(handler: &str) -> String {
    let trimmed = handler.trim();
    let trimmed = trimmed.strip_prefix("this.").unwrap_or(trimmed);
    trimmed
        .strip_suffix("()")
        .map(str::trim)
        .unwrap_or(trimmed)
        .to_owned()
}

/// Читает HTML-шаблон с диска и разбирает его в [`VElement`], используя mtime-кэш.
///
/// `path` — `'static` путь к файлу (генерируется макросом); `fallback` — текст
/// шаблона, встроенный в бинарник через `include_str!`, он разбирается, если файл
/// прочитать не удалось; `component` — инстанс, чьи поля читаются при разрешении
/// `{{ … }}`, а методы вызываются из `dispatch_by_name`.
///
/// Кэшируются **HTML-строка и stylesheet**, а не [`VElement`]: при каждом
/// вызове шаблон повторно разбирается (через [`parse_template`]), так что
/// `{{ поле }}` всегда вычисляется с актуальным state компонента. Hot-reload:
/// если mtime шаблона изменился — HTML перечитывается и CSS пересобирается;
/// если изменился только CSS-файл (`<link>`) — перечитывается он, а HTML
/// берётся из кэша.
///
/// Возвращает `None`, если шаблон содержит неподдерживаемую на этапе выполнения
/// конструкцию или не читается, и fallback тоже не разбирается; в этом случае
/// сгенерированный макросом статический код [`Component::render`] продолжает работу.
///
/// Без фичи `runtime-templates` сразу возвращает `None`.
pub fn render_dynamic<C: Component + ?Sized>(
    path: &'static str,
    fallback: &'static str,
    component: &C,
) -> Option<VElement> {
    #[cfg(feature = "runtime-templates")]
    {
        let base_dir = Path::new(path).parent();
        // mtime шаблона: если файла нет или mtime недоступен — fallback.
        let template_mtime = match std::fs::metadata(path) {
            Ok(metadata) => metadata
                .modified()
                .ok()
                .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())?,
            Err(_) => return parse_template(fallback, component),
        };

        // Заглянуть в кэш не держит мутекс во время I/O: копируем запись
        // (или её отсутствие) и сразу освобождаем.
        let cached = {
            let cache = cache();
            cache.get(path).cloned()
        };

        // HTML: из кэша, если mtime не изменился, иначе перечитываем с диска.
        let html = match &cached {
            Some(c) if c.template_mtime == template_mtime => c.html.clone(),
            _ => match std::fs::read_to_string(path) {
                Ok(html) => html,
                Err(_) => return parse_template(fallback, component),
            },
        };
        let nodes = match light_fw_html::parse(&html) {
            Ok(nodes) => nodes,
            Err(_) => return parse_template(fallback, component),
        };

        // Stylesheet и зависимости CSS: из кэша, если ничего не изменилось;
        // иначе пересобираем из (возможно перечитанного) HTML.
        let (stylesheet, css_deps) = match &cached {
            Some(c) if c.template_mtime == template_mtime => {
                // Проверка mtime каждого CSS-файла (I/O — вне мутекса).
                let changed = c.css_deps.iter().any(|(dep_path, dep_mtime)| {
                    match std::fs::metadata(dep_path) {
                        Ok(metadata) => {
                            let new_mtime = metadata
                                .modified()
                                .ok()
                                .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok());
                            *dep_mtime != new_mtime
                        }
                        // Файл исчез — считаем изменённым.
                        Err(_) => true,
                    }
                });
                if changed {
                    match collect_styles(&nodes, base_dir) {
                        Ok(sheet) => (sheet.map(Arc::new), collect_css_deps(&nodes, base_dir)),
                        Err(_) => return parse_template(fallback, component),
                    }
                } else {
                    (c.stylesheet.clone(), c.css_deps.clone())
                }
            }
            _ => match collect_styles(&nodes, base_dir) {
                Ok(sheet) => (sheet.map(Arc::new), collect_css_deps(&nodes, base_dir)),
                Err(_) => return parse_template(fallback, component),
            },
        };

        let result = parse_template_with_nodes(&nodes, component, base_dir, stylesheet.as_deref());
        // Обновляем кэш (без I/O под замком).
        {
            let mut cache = cache();
            cache.insert(
                path,
                CachedTemplate {
                    html,
                    template_mtime,
                    stylesheet,
                    css_deps,
                },
            );
        }
        if result.is_none() {
            log_fallback_once();
            let result = parse_template(fallback, component);
            if result.is_none() {
                log_fallback_once();
            }
            return result;
        }
        result
    }
    #[cfg(not(feature = "runtime-templates"))]
    {
        let _ = (path, fallback, component);
        None
    }
}

/// Разбирает текст HTML-шаблона в корневой [`VElement`].
///
/// Это строгое runtime-подмножество синтаксиса шаблонов. Поддерживается:
/// - корень `<window>` (одиночный) или произвольная последовательность узлов;
/// - контейнеры `div`/`span` (`direction="horizontal"` → ряд), `h1`–`h5`
///   (заголовочные контейнеры с базовым размером шрифта), `titlebar`;
/// - `button` (`@click`, `type`, `:disabled`), `text`/`password`
///   (`v-model`, `placeholder`, `textarea`, `resize`, `:disabled`);
/// - `checkbox`/`radio`/`select` — только при включённых соответствующих фичах
///   элементов, иначе `None`;
/// - интерполяция `{{ поле }}` (простой идентификатор, без точек), атрибуты
///   раскладки из [`Style`], статические атрибуты (без директив);
/// - CSS-каскад: `<style>` и `<link rel="stylesheet">` (0.22.0).
///
/// `<link>` без базового каталога не поддерживается (см.
/// [`parse_template_in_dir`]) — возвращает `None`.
///
/// Неподдерживаемые конструкции возвращают `None` — без panics.
pub fn parse_template<C: Component + ?Sized>(html: &str, component: &C) -> Option<VElement> {
    parse_template_in_dir(html, component, None)
}

/// Разбирает текст HTML-шаблона в корневой [`VElement`], разрешая
/// `<link rel="stylesheet">` относительно `base_dir`.
///
/// `base_dir` — каталог файла шаблона (например, [`Path::new(path).parent()`]);
/// `None` — только `<style>` поддерживается, `<link>` — ошибка.
///
/// Всё остальное совпадает с [`parse_template`].
pub fn parse_template_in_dir<C: Component + ?Sized>(
    html: &str,
    component: &C,
    base_dir: Option<&Path>,
) -> Option<VElement> {
    let nodes = match light_fw_html::parse(html) {
        Ok(nodes) => nodes,
        Err(_) => {
            return None;
        }
    };
    parse_template_with_nodes(&nodes, component, base_dir, None)
}

/// Разбирает уже разобранное дерево в корневой [`VElement`].
///
/// `sheet` — уже собранный stylesheet (из кэша в [`render_dynamic`]); если
/// `None`, собирается из дерева через [`collect_styles`].
fn parse_template_with_nodes<C: Component + ?Sized>(
    nodes: &[light_fw_html::Node],
    component: &C,
    base_dir: Option<&Path>,
    sheet: Option<&Stylesheet>,
) -> Option<VElement> {
    // Собираем stylesheet, если не передан. `collected` живёт до конца
    // функции, чтобы заимствовать его в `sheet`.
    let collected: Option<Stylesheet> = match sheet {
        Some(_) => None,
        None => match collect_styles(nodes, base_dir) {
            Ok(s) => s,
            Err(msg) => {
                parse_fail("style", "css", &msg);
                return None;
            }
        },
    };
    let sheet = sheet.or(collected.as_ref());
    // `<style>`/`<link>` не рендерятся и не занимают место в дереве (так же,
    // как в compile-time макросе, где они вынимаются из списка узлов до
    // генерации). Отфильтровываем до определения корня: иначе `<style>` как
    // sibling `<window>` добавил бы лишнюю Column-обёртку и сдвинул ключи.
    let visible: Vec<light_fw_html::Node> = nodes
        .iter()
        .filter(|n| {
            !matches!(
                n,
                light_fw_html::Node::Element(el) if el.name == "style" || el.name == "link"
            )
        })
        .cloned()
        .collect();
    match visible.len() {
        0 => Some(VElement::container("", NodeKind::Column, Vec::new())),
        1 => {
            let is_window = matches!(
                &visible[0],
                light_fw_html::Node::Element(el) if el.name == "window"
            );
            if is_window {
                let light_fw_html::Node::Element(window) = &visible[0] else {
                    unreachable!();
                };
                build_element(
                    window,
                    ROOT_KEY,
                    Some(build_window_config(window)),
                    component,
                    sheet,
                    &mut Vec::new(),
                )
            } else {
                wrap_nodes(&visible, component, sheet, &mut Vec::new())
            }
        }
        _ => wrap_nodes(&visible, component, sheet, &mut Vec::new()),
    }
}

/// Оборачивает плоскую последовательность узлов (без корневого `<window>`)
/// в колонку-корень.
fn wrap_nodes<'a, C: Component + ?Sized>(
    nodes: &'a [light_fw_html::Node],
    component: &C,
    sheet: Option<&Stylesheet>,
    ancestors: &mut Vec<ElementView<'a>>,
) -> Option<VElement> {
    let column_kind = NodeKind::Column;
    let children = build_children(nodes, ROOT_KEY, &column_kind, component, sheet, ancestors)?;
    Some(VElement::container(ROOT_KEY, NodeKind::Column, children))
}

// ---------------------------------------------------------------------------
// Построение дерева
// ---------------------------------------------------------------------------

/// Эвалюирует директиву `v-if` в runtime-режиме.
///
/// Поддерживаются два синтаксиса (как и в compile-time макро):
/// 1. **Простое булево поле** (`v-if="show"`, `v-if="!show"`): значение
///    читается через [`Component::eval_field`] / [`eval_simple`](super::style::eval_simple),
///    нормализуется булевыми токенами `true/1/yes/on` по правилу
///    [`parse_bool`](crate::vdom::parse::parse_bool). Пустая строка или
///    нераспознанное слово → «показать» (compile-time семантика).
/// 2. **Метод-геттер без аргументов** (`v-if="is_home"`, `v-if="!is_home"`):
///    если имя не совпадает с полем, но совпадает с именем ноль-аргументного
///    метода, возвращающего `bool`, он вызывается через
///    [`Component::eval_bool_field`]. Это позволяет использовать пользовательские
///    методы для условной видимости в runtime.
///
/// Любой более сложный синтаксис (точки, аргументы, логические операторы)
/// **не** распознаётся — трактуется как «показать», чтобы узел не исчезал из-за
/// неподдерживаемой записи. Возвращаем `false` (скрыть) только когда условие
/// **явно** ложно.
#[cfg_attr(not(feature = "runtime-templates"), allow(dead_code))]
pub(crate) fn eval_v_if<C: Component + ?Sized>(component: &C, value: &str) -> bool {
    let v = value.trim();
    let (negate, name) = match v.strip_prefix('!') {
        Some(rest) => (true, rest.trim()),
        None => (false, v),
    };
    // 1) Простое булево поле (`eval_field`) — базовый путь.
    let raw = eval_simple(component, name).unwrap_or_default();
    if !raw.is_empty() {
        let recognized = matches!(
            raw.to_ascii_lowercase().as_str(),
            "true" | "1" | "yes" | "on" | "false" | "0"
        );
        let value_bool = if recognized {
            crate::vdom::parse::parse_bool(&raw)
        } else {
            true
        };
        return if negate { !value_bool } else { value_bool };
    }
    // 2) Метод-геттер (`v-if="is_home"`, `v-if="!is_home"`): `eval_field`
    //    возвращает None для методов (пустая строка в `eval_simple`), поэтому
    //    пробуем `eval_bool_field` — он вызвает ноль-аргументный метод, если
    //    имя совпадает с именем такого метода на компоненте.
    if let Some(value_bool) = component.eval_bool_field(name) {
        return if negate { !value_bool } else { value_bool };
    }
    // 3) Не удалось ни как поле, ни как метод → «показывай» (compile-time
    //    семантика: статическое дерево уже содержит правильную видимость).
    true
}

/// Строит кастомный элемент, зарегистрированный плагином (Plugin API, Этап 3).
///
/// Ищет фабрику по тегу в distributed-slice [`plugins::REGISTERED_COMPONENTS`],
/// проверяет совместимость версии ядра, создаёт экземпляр и вызывает его
/// [`CustomElement::render`](crate::plugins::CustomElement::render) с
/// атрибутами тега (включая `v-model`, если задан — см. Этап 5) и уже
/// разобранными дочерними узлами. Результат оборачивается в
/// [`NodeKind::Custom`] с интернированным ключом — так layout/paint/diff
/// видят его как атомарное целое, а окно может доставлять события плагину.
///
/// Ключ узла (`key`) — ключ родительского тега (например `"0.1"`). С ним
/// связывается созданный экземпляр элемента в карте [`custom_instances`]:
/// при следующем рендере того же дерева запись перезаписывается свежим
/// экземпляром, а при отрисовке окна [`drain_custom_instances`] отдаёт их
/// оконному бэкенду для доставки событий через [`CustomElement::on_event`].
///
/// Возвращает `None`, если тег не зарегистрирован (это обычный
/// «неподдерживаемый тег» — откат к статическому дереву) или если версия
/// ядра несовместима с требованием плагина. В обоих случаях запись в лог идёт
/// через [`parse_fail`].
/// Внутренний: кастомный элемент (Plugin API).
pub(crate) fn build_custom_element<'a, C: Component + ?Sized>(
    element: &'a light_fw_html::Element,
    key: &str,
    component: &C,
    stylesheet: Option<&Stylesheet>,
    ancestors: &mut Vec<ElementView<'a>>,
) -> Option<VElement> {
    let factory = match plugins::lookup(&element.name) {
        Some(f) => f,
        None => {
            parse_fail(&element.name, "<custom-element>", "");
            return None;
        }
    };
    if let Err(msg) = plugins::check_core_version(factory.core_version_req) {
        parse_fail(&element.name, "core-version", &msg.to_string());
        return None;
    }
    // Атрибуты тега (имя + значение) передаются плагину; значения с
    // `{{ поле }}` интерполируются через [`interpolate_attr_value`] (BUG 0e,
    // 0.21.0) — кастомные атрибуты обязаны обновляться так же, как нативные
    // (инвариант ТЗ). Директивы (`@click`/`:attr`/`v-if`) не поддерживаются
    // в runtime-шаблонах и уже отсеяны вызывающим кодом — сюда доходят только
    // простые атрибуты. `v-model` (если задан) уже присутствует в списке —
    // плагин может использовать его как имя поля в `on_event` (Этап 5).
    let attrs: Vec<(&'static str, String)> = element
        .attrs
        .iter()
        .map(|a| {
            (
                intern_key(&a.name),
                interpolate_attr_value(component, &a.value),
            )
        })
        .collect();
    // Дочерние узлы разбираем с обычным компонентом: тексты с `{{ }}`
    // интёрполируются геттером компонента, элементы — рекурсивно. Кастомный
    // тег внутри (если плагин вкладывает свой же тег) снова попадёт в
    // `build_custom_element` через общий путь `build_element`.
    // Сам кастомный элемент — родитель для дочерних узлов (цепочка предков
    // для матчинга CSS-селекторов).
    let view = element_view(element);
    ancestors.push(view);
    let children = build_children(
        &element.children,
        ROOT_KEY,
        &NodeKind::Column,
        component,
        stylesheet,
        ancestors,
    )?;
    ancestors.pop();
    let instance = (factory.factory)();
    let mut rendered = instance.render(&attrs, &children);
    // Плагин вернул произвольное поддерево. Перекрашиваем корень в
    // Custom(tag): ядро узнаёт, что это чужой элемент, и layout/paint/diff
    // обрабатывают его как атомарное целое. Дочерние узлы остаются в
    // поддереве — layout развернёт их как у обычного контейнера.
    // Если плагин вернул лист (Text/Button и т. п.), оборачиваем его в
    // Column, чтобы Custom гарантированно оставался контейнером.
    if !matches!(
        rendered.kind,
        NodeKind::Column
            | NodeKind::Row
            | NodeKind::TitleBar
            | NodeKind::Window
            | NodeKind::Custom(_)
    ) {
        let col = VElement::container(intern_key(ROOT_KEY), NodeKind::Column, vec![rendered]);
        rendered = col;
    }
    let tag = intern_key(&element.name);
    rendered.kind = NodeKind::Custom(tag);
    // Сохраняем экземпляр по ключу родительского узла, чтобы окно могло
    // доставить ему события через on_event (Этап 5). Ключ интернируется:
    // при следующем рендере того же дерева запись перезапишется, при другом
    // дереве — старая запись будет удалена вместе с map при drain в redraw.
    store_custom_instance(key, instance);
    Some(rendered)
}

// ---------------------------------------------------------------------------
// Реестр кастомных элементов (Plugin API, Этап 5: доставка on_event)
// ---------------------------------------------------------------------------
