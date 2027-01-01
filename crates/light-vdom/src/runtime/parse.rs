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

use super::css::{build_stylesheet, element_view};
use super::custom::{acquire_custom_instance, build_children, finish_custom_render};
/// Перенесено в [`super::element`]; реэкспортируется, чтобы путь
/// `crate::runtime::parse::build_element` оставался стабильным (используется в
/// тестах и в [`super::custom`]).
pub(crate) use super::element::build_element;
use super::expr::{ExprError, ExprValue, eval_expression};
use super::fields::ROOT_KEY;
#[cfg(feature = "runtime-templates")]
use super::include::resolve_file;
use super::include::resolve_nodes;
use super::style::{build_window_config, eval_simple, interpolate_attr_value};

/// Кэш одного шаблона: разобранный HTML-дерево (после вставки `<include>`),
/// собранный stylesheet (если в шаблоне есть CSS) и зависимости (само шаблон,
/// все `<include>`, все `.css`) с mtime для hot-reload.
///
/// [`VElement`] в кэш не кладётся: дерево пересобирается при каждом рендере,
/// чтобы `{{ поле }}` всегда вычислялось из актуального state компонента.
#[derive(Clone)]
#[cfg_attr(not(feature = "runtime-templates"), allow(dead_code))]
pub(crate) struct CachedTemplate {
    /// Разобранное HTML-дерево (после вставки `<include>`).
    nodes: Arc<Vec<light_fw_html::Node>>,
    /// Собранный stylesheet (`None`, если CSS-блоков нет).
    stylesheet: Option<Arc<Stylesheet>>,
    /// Зависимости: `(путь, mtime)` для шаблона, всех `<include>` и всех `.css`.
    deps: Vec<(PathBuf, Option<Duration>)>,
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
    if FALLBACK_LOGGED
        .compare_exchange(false, true, Ordering::Relaxed, Ordering::Relaxed)
        .is_ok()
    {
        eprintln!(
            "light: runtime-шаблон не разобрался — используется статическое дерево из бинарника"
        );
    }
}

/// Логирует ошибку разбора конкретного атрибута элемента.
/// В debug-сборках выводит диагностику (один раз на ошибку); в release — тихо.
#[cfg(debug_assertions)]
/// Внутренний: диагностика ошибки разбора (используется другими подмодулями).
pub(crate) fn parse_fail(element: &str, attr_name: &str, attr_value: &str) {
    let key = format!("parse_fail:{element}:{attr_name}:{attr_value}");
    let message =
        format!("light: runtime parse failed at {element:?} (attr {attr_name:?}={attr_value:?})");
    super::diag::debug_once(&key, &message);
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

/// Обработчик, подходящий для runtime-диспетчеризации: простой идентификатор
/// (без аргументов, без `::`, без пробелов), опционально с префиксом `this.`
/// и/или пустыми скобками вызова — `increment`, `this.increment()` и т. п.
/// Сложные выражения не диспетчеризуются во runtime.
///
/// Семантика 1:1 с `light-macros::template::tokens::is_plain_click_handler`:
/// если проверки разойдутся, runtime-ключ перестанет совпадать с ключом,
/// ради которого всё и сделано.
pub(crate) fn is_plain_event_handler(handler: &str) -> bool {
    let trimmed = handler.trim();
    let body = trimmed.strip_prefix("this.").unwrap_or(trimmed);
    let name = body.strip_suffix("()").unwrap_or(body);
    is_plain_ident(name.trim())
}

/// ASCII-идентификатор: начинается буквой или `_`, далее буквы/цифры/`_`.
pub(crate) fn is_plain_ident(text: &str) -> bool {
    let mut chars = text.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Значение `v-if` — простой путь (`show`) или его инверсия (`!show`).
///
/// Литералы (`true`, `false`, `null`) и `self` — не поля: они идут к
/// интерпретатору, который оценивает их как литералы (`true` → видно,
/// `false` → скрыто, `null`/`self` → откат на статическое дерево).
///
/// Всё остальное (`count > 0`, `state.count`, `foo()`) — сложное выражение,
/// которое в S2 (0.24.0) эвалюируется интерпретатором
/// [`super::expr::eval_expression`]: булевой результат даёт видимость, ошибка —
/// откат на статическое дерево.
pub(crate) fn is_simple_v_if(value: &str) -> bool {
    let v = value.trim();
    let v = v.strip_prefix('!').unwrap_or(v).trim();
    is_plain_ident(v) && !matches!(v, "true" | "false" | "null" | "self")
}

/// Читает HTML-шаблон с диска и разбирает его в [`VElement`], используя mtime-кэш.
///
/// `path` — `'static` путь к файлу (генерируется макросом); `fallback` — текст
/// шаблона, встроенный в бинарник через `include_str!`, он разбирается, если файл
/// прочитать не удалось; `component` — инстанс, чьи поля читаются при разрешении
/// `{{ … }}`, а методы вызываются из `dispatch_by_name`.
///
/// Кэшируются **разобранное дерево и stylesheet**, а не [`VElement`]: при каждом
/// вызове VDOM пересобирается, так что `{{ поле }}` всегда вычисляется с
/// актуальным state компонента. Hot-reload: если мtime любой зависимости
/// (самого шаблона, любого `<include>` или любого `.css`) изменился — шаблон
/// перечитывается и пересобирается; если ничего не изменилось — дерево и
/// stylesheet берутся из кэша.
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
        // Основной шаблон обязан существовать; иначе — статическое дерево.
        if std::fs::metadata(path).is_err() {
            return fallback_to_static(fallback, component);
        }

        // Заглянуть в кэш не держит мутекс во время I/O: копируем запись
        // (или её отсутствие) и сразу освобождаем.
        let cached = {
            let cache = cache();
            cache.get(path).cloned()
        };

        // Дерево и stylesheet: из кэша, если mtime всех зависимостей не
        // изменился, иначе перечитываем и пересобираем с диска.
        let (nodes, stylesheet) = match (&cached, deps_changed(&cached)) {
            (Some(c), false) => (c.nodes.clone(), c.stylesheet.clone()),
            _ => {
                let mut stack = Vec::new();
                let resolved = match resolve_file(Path::new(path), &mut stack) {
                    Ok(resolved) => resolved,
                    Err(_) => return fallback_to_static(fallback, component),
                };
                let stylesheet = match build_stylesheet(&resolved.blocks) {
                    Ok(sheet) => sheet.map(Arc::new),
                    Err(_) => return fallback_to_static(fallback, component),
                };
                let nodes = Arc::new(resolved.nodes);
                // Обновляем кэш (без I/O под замком).
                {
                    let mut cache = cache();
                    cache.insert(
                        path,
                        CachedTemplate {
                            nodes: nodes.clone(),
                            stylesheet: stylesheet.clone(),
                            deps: resolved.deps,
                        },
                    );
                }
                (nodes, stylesheet)
            }
        };

        let result = parse_template_with_nodes(&nodes, component, stylesheet.as_deref());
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

/// Изменился ли mtime хотя бы одной из зависимостей кэшированного шаблона
/// (шаблон, `<include>`, `.css`). Кэш не найден — считается изменённым.
#[cfg(feature = "runtime-templates")]
fn deps_changed(cached: &Option<CachedTemplate>) -> bool {
    match cached {
        Some(c) => c.deps.iter().any(|(dep_path, dep_mtime)| {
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
        }),
        None => true,
    }
}

/// Откат к статическому дереву из бинарника (с однократной диагностикой).
#[cfg(feature = "runtime-templates")]
fn fallback_to_static<C: Component + ?Sized>(
    fallback: &'static str,
    component: &C,
) -> Option<VElement> {
    log_fallback_once();
    parse_template(fallback, component)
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
/// - цепочки `v-if`/`v-else-if`/`v-else` (семантика статического макроса);
///   `v-for` не поддерживается — откат на статическое дерево с однократным
///   info-сообщением;
/// - CSS-каскад: `<style>` и `<link rel="stylesheet">` (0.22.0);
/// - `<include src="...">` (0.22.0) — вставка вложенного шаблона.
///
/// `<include>` и `<link>` без базового каталога не поддерживаются (см.
/// [`parse_template_in_dir`]) — возвращают `None`.
///
/// Неподдерживаемые конструкции возвращают `None` — без panics.
pub fn parse_template<C: Component + ?Sized>(html: &str, component: &C) -> Option<VElement> {
    parse_template_in_dir(html, component, None)
}

/// Разбирает текст HTML-шаблона в корневой [`VElement`], разрешая
/// `<include>`, `<style>` и `<link rel="stylesheet">`.
///
/// `base_dir` — каталог файла шаблона (например, [`Path::new(path).parent()`]);
/// используется для разрешения путей `<include>` и `<link>`. `None` — только
/// инлайн-`<style>` поддерживается, `<include>`/`<link>` — ошибка.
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
    // Без base_dir поддерживается только инлайн-`<style>`: `<include>` и
    // `<link>` требуют каталога, чтобы разрешить пути.
    if base_dir.is_none() && has_include_or_link(&nodes) {
        return None;
    }
    let base = base_dir.unwrap_or(Path::new(""));
    let resolved = match resolve_nodes(nodes, base, "<template>", &mut Vec::new()) {
        Ok(resolved) => resolved,
        Err(_) => return None,
    };
    let stylesheet = match build_stylesheet(&resolved.blocks) {
        Ok(sheet) => sheet,
        Err(_) => return None,
    };
    parse_template_with_nodes(&resolved.nodes, component, stylesheet.as_ref())
}

/// Разбирает уже разобранное дерево в корневой [`VElement`].
///
/// Дерево должно быть уже обработано [`resolve_nodes`] (включённые `<include>`
/// вставлены на месте, `<style>`/`<link>` удалены). `sheet` — уже собранный
/// stylesheet (из кэша в [`render_dynamic`] или построенный в
/// [`parse_template_in_dir`]); если `None`, stylesheet не применяется.
fn parse_template_with_nodes<C: Component + ?Sized>(
    nodes: &[light_fw_html::Node],
    component: &C,
    sheet: Option<&Stylesheet>,
) -> Option<VElement> {
    match nodes.len() {
        0 => Some(VElement::container("", NodeKind::Column, Vec::new())),
        1 => {
            let is_window = matches!(
                &nodes[0],
                light_fw_html::Node::Element(el) if el.name == "window"
            );
            if is_window {
                let light_fw_html::Node::Element(window) = &nodes[0] else {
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
                wrap_nodes(nodes, component, sheet, &mut Vec::new())
            }
        }
        _ => wrap_nodes(nodes, component, sheet, &mut Vec::new()),
    }
}

/// Содержит ли дерево (рекурсивно) узел `<include>` или `<link>`.
fn has_include_or_link(nodes: &[light_fw_html::Node]) -> bool {
    for node in nodes {
        if let light_fw_html::Node::Element(element) = node {
            if element.name == "include" || element.name == "link" {
                return true;
            }
            if has_include_or_link(&element.children) {
                return true;
            }
        }
    }
    false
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
/// Возвращает `Some(true)` — показать узел, `Some(false)` — скрыть, `None` —
/// условие не удалось оценить (неизвестное поле в сложном выражении, вызов
/// метода, некорректный синтаксис, арифметическая ошибка) → откат на
/// статическое дерево.
///
/// Поддерживаются три синтаксиса:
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
/// 3. **Сложное выражение** (S2, 0.24.0): интерпретируется
///    [`eval_expression`](super::expr::eval_expression) — арифметика,
///    сравнения, `!`, `&&`/`||`, скобки и тернарник. Только булевой результат
///    определяет видимость; любая ошибка — откат (`None`).
#[cfg_attr(not(feature = "runtime-templates"), allow(dead_code))]
pub(crate) fn eval_v_if<C: Component + ?Sized>(component: &C, value: &str) -> Option<bool> {
    let v = value.trim();
    if is_simple_v_if(v) {
        // 1) Простое булево поле (`eval_field`) — базовый путь.
        let negate = v.starts_with('!');
        let name = v.strip_prefix('!').unwrap_or(v).trim();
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
            return Some(if negate { !value_bool } else { value_bool });
        }
        // 2) Метод-геттер (`v-if="is_home"`, `v-if="!is_home"`): `eval_field`
        //    возвращает None для методов (пустая строка в `eval_simple`), поэтому
        //    пробуем `eval_bool_field` — он вызывает ноль-аргументный метод, если
        //    имя совпадает с именем такого метода на компоненте.
        if let Some(value_bool) = component.eval_bool_field(name) {
            return Some(if negate { !value_bool } else { value_bool });
        }
        // 3) Не удалось ни как поле, ни как метод → «показывай» (compile-time
        //    семантика: статическое дерево уже содержит правильную видимость).
        return Some(true);
    }
    // 4) Сложное выражение (S2, 0.24.0): интерпретатор. Только булевой результат
    //    определяет видимость; ошибка (вызов метода, неизвестное поле, ...) —
    //    откат на статическое дерево.
    match eval_expression(component, v) {
        Ok(ExprValue::Bool(b)) => Some(b),
        _ => None,
    }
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
/// Атрибуты, переданные в `CustomElement::render`, определяются правилом
/// [`is_skipped_plugin_attr`]: каркасные директивы (`@*`, `v-*` кроме
/// `v-model`, `key`, `:id`, `:class`) отбрасываются; `:attr="поле"` резолвится
/// в значение поля через [`resolve_plugin_attr`] (аналог `path_expr` в
/// compile-time); остальные значения интерполируются с `{{ поле }}`. Если
/// `:`-атрибут не резолвился (нет такого поля) — `None` и откат на статическое
/// дерево.
///
/// Ключ узла (`key`) — ключ родительского тега (например `"0.1"`). С ним
/// связывается экземпляр элемента в карте [`custom_instances`]: экземпляр
/// переиспользуется между кадрами при совпадении ключа и тега (состояние
/// `self` сохраняется, см. [`acquire_custom_instance`]), а при отрисовке окна
/// [`drain_custom_instances`] отдаёт их оконному бэкенду для доставки событий
/// через [`CustomElement::on_event`].
///
/// Дочерние узлы получают ключи `<key элемента>.<i>` — как в статическом
/// пути (`gen_custom_element`), иначе дети разных кастомных элементов коллидируют.
///
/// Возвращает `None`, если тег не зарегистрирован (это обычный
/// «неподдерживаемый тег» — откат к статическому дереву), если версия ядра
/// несовместима с требованием плагина или если `:`-атрибут не резолвился (нет
/// такого поля). Во всех случаях запись в лог идёт через [`parse_fail`].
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
    // Атрибуты, передаваемые плагину (единое правило с compile-time путём —
    // `codegen::gen_custom_element`):
    //  - директивы каркаса отбрасываются (`is_skipped_plugin_attr`);
    //  - `:name="expr"` резолвится как значение выражения (S2: интерпретатор,
    //    простой идентификатор — как значение поля в макросе);
    //  - обычный атрибут с `{{ поле }}` интерполируется только для простого
    //    идентификатора (legacy); сложное выражение проходит как raw, как в
    //    compile-time — parity статического и runtime-дерев.
    // Не удалось резолвить `:`-атрибут (неизвестное поле, вызов, ошибка) —
    // `parse_fail` и `None`: дерево откатится на статическое, где значение
    // гарантированно корректно (сгенерировано на этапе компиляции).
    let mut attrs: Vec<(&'static str, String)> = Vec::with_capacity(element.attrs.len());
    for attr in &element.attrs {
        if is_skipped_plugin_attr(&attr.name) {
            continue;
        }
        match attr.name.strip_prefix(':') {
            Some(base) => match resolve_plugin_attr(component, &attr.value) {
                Ok(Some(value)) => attrs.push((intern_key(base), value)),
                // `null` — атрибут отбрасывается (compile-time: атрибут
                // для `null` не генерируется).
                Ok(None) => {}
                Err(_) => {
                    parse_fail(&element.name, &attr.name, &attr.value);
                    return None;
                }
            },
            None => attrs.push((
                intern_key(&attr.name),
                interpolate_attr_value(component, &attr.value),
            )),
        }
    }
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
        key,
        &NodeKind::Column,
        component,
        stylesheet,
        ancestors,
    )?;
    ancestors.pop();
    let tag = intern_key(&element.name);
    let instance = acquire_custom_instance(key, tag, factory.factory);
    let rendered = instance.render(&attrs, &children);
    // Плагин вернул произвольное поддерево: общая финализация для обоих
    // путей (runtime-шаблоны и статический `#[template]`) — перекраска
    // корня в Custom(tag), обёртка листа в Column, сохранение экземпляра
    // для доставки on_event (Этап 5). См. [`finish_custom_render`].
    Some(finish_custom_render(instance, rendered, tag, key))
}

/// Атрибуты, которые **не** передаются плагину (директивы каркаса).
///
/// Правило обязано совпадать с `is_skipped_plugin_attr` в
/// `light-macros/src/template/codegen.rs` (compile-time не может вызвать этот
/// код — список дублируется осознанно, оба места ссылаются друг на друга).
///
/// Передаются: обычные атрибуты, `v-model` (как имя поля для `on_event`),
/// `:attr` (резолвится в значение поля). Не передаются: `@*` (события),
/// `v-*` кроме `v-model`, `key`, `:id` и `:class` (CSS не применяется к корню
/// кастомного элемента).
pub(crate) fn is_skipped_plugin_attr(name: &str) -> bool {
    name.starts_with('@')
        || (name.starts_with("v-") && name != "v-model")
        || name == "key"
        || name == ":id"
        || name == ":class"
}

/// Резолвит `:attr="expr"` кастомного элемента — значение выражения.
///
/// **Не** [`eval_simple`]: она отдаёт `Some("")` для несуществующего поля
/// (это сделано для нативных `:style-*`, где пустая строка — валидное
/// «не задано»), и опечатка в имени молча превратилась бы в пустой атрибут.
///
/// С S2 (0.24.0) значение — произвольное выражение, интерпретируемое
/// [`eval_expression`]: простой идентификатор резолвится как поле, сложное
/// выражение вычисляется. `Ok(None)` — значение `null` → атрибут отбрасывается
/// (compile-time генерирует такое атрибут не даёт); `Err` — «атрибут не
/// резолвится» → откат на статическое дерево.
fn resolve_plugin_attr<C: Component + ?Sized>(
    component: &C,
    name: &str,
) -> Result<Option<String>, ExprError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(ExprError::Malformed("пустое значение `:attr`".to_owned()));
    }
    match eval_expression(component, name) {
        Ok(ExprValue::Null) => Ok(None),
        Ok(value) => Ok(Some(value.to_string())),
        Err(err) => Err(err),
    }
}

// ---------------------------------------------------------------------------
// Реестр кастомных элементов (Plugin API, Этап 5: доставка on_event)
// ---------------------------------------------------------------------------
