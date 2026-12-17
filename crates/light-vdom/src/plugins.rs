//! Plugin API: регистрация кастомных элементов (Этап 3).
//!
//! Плагин объявляет фабрику [`CustomElementFactory`] и кладёт её в
//! distributed-slice [`REGISTERED_COMPONENTS`] через атрибут
//! `#[linkme::distributed_slice]`. Сборка бинарника склеивает слайсы всех
//! крейтов, поэтому каждый подключённый плагин доступен ядру без явной
//! регистрации: [`lookup`] находит фабрику по тегу, а
//! [`crate::runtime::build_element`] вызывает его [`CustomElement::render`],
//! чтобы подставить результат как узел дерева вида
//! [`crate::vdom::NodeKind::Custom`].
//!
//! Примечание о `unsafe_code`: макрос `linkme::distributed_slice`
//! генерирует `#[link_section]`, что формально требует `unsafe`. В `lib.rs`
//! crate-level lint `unsafe_code` намеренно НЕ установлен (см. комментарий
//! в `lib.rs`) — единственный работающий вариант, не требующий выносить
//! реестр в отдельный sub-crate. Модуль сам по себе не содержит
//! `unsafe`-операторов.
//!
//! Примечание о `Send + Sync`: [`CustomElement`] реализует только `Any`.
//! Экземпляры живут в потоке отрисовки (ядро создаёт и использует их там же,
//! см. [`crate::runtime::build_custom_element`]), а реактивные `Property`
//! используют `Rc<RefCell<_>>` — межпоточные маркеры не нужны и ломали бы
//! типичный плагин с `Property`.
//!
//! ```ignore
//! struct Datepicker { selected: Option<String> }
//! impl CustomElement for Datepicker {
//!     fn tag(&self) -> &'static str where Self: Sized { "datepicker" }
//!     fn render(&self, attrs: &[(&'static str, String)], children: &[VElement]) -> VElement {
//!         // собрать из children/attrs произвольное поддерево
//!         unimplemented!()
//!     }
//! }
//! #[linkme::distributed_slice(REGISTERED_COMPONENTS)]
//! static DATEPICKER: CustomElementFactory = CustomElementFactory {
//!     tag: "datepicker",
//!     core_version_req: "^0.18",
//!     crate_name: "my-datepicker-plugin",
//!     provides: &["datepicker"],
//!     factory: || Box::new(Datepicker { selected: None }),
//! };
//! ```

use std::any::Any;
use std::collections::HashSet;
use std::sync::{LazyLock, Mutex};

use crate::runtime::custom::finish_custom_render;
use crate::vdom::{Event, NodeKind, VElement};

/// Кастомный элемент, регистрируемый плагином.
///
/// Объектно-безопасный (object-safe): экземпляр хранится в
/// `Box<dyn CustomElement>` и создаётся фабрикой
/// [`CustomElementFactory::factory`]. Тег фиксируется статически
/// ([`tag`](Self::tag)), рендер — [`render`](Self::render), реакция на
/// события — необязательный [`on_event`](Self::on_event).
///
/// Границы: **только [`Any`]** — без `Send + Sync`. Реактивные свойства
/// (`Property`) используют `Rc<RefCell<_>>` и живут исключительно в потоке
/// отрисовки; ядро создаёт/вызывает экземпляры в том же потоке и не держит их
/// между кадрами, поэтому межпоточные маркеры не требуются. Плагин с
/// собственным состоянием должен хранить его в `RwLock`/`Atomic*`, только
/// если он реально передаёт данные в другие потоки.
pub trait CustomElement: Any {
    /// Имя тега элемента (например `"datepicker"`). Статически, чтобы
    /// сравнивать при поиске фабрики по тегу.
    fn tag(&self) -> &'static str
    where
        Self: Sized;

    /// Строит виртуальное поддерево для этого элемента.
    ///
    /// `attrs` — атрибуты тега (имя + значение); `children` — уже разобранные
    /// дочерние узлы. Возвращаемое дерево должно иметь
    /// [`crate::vdom::NodeKind::Custom`] (обёртку накладывает runtime).
    fn render(&self, attrs: &[(&'static str, String)], children: &[VElement]) -> VElement;

    /// Реагирует на событие, доставленное этому элементу.
    ///
    /// По умолчанию ничего не делает; переопределяется элементами, которым
    /// нужна реактивность внутри. Перерисовка запрашивается через
    /// [`EventCtx::schedule_redraw`].
    ///
    /// **Собственное состояние** (Этап 5): ядро сохраняет экземпляр по ключу
    /// родительского узла и передаёт его в `on_event` как `&mut self`. Плагин
    /// может мутировать собственное состояние — например, `downcast_mut::<T>()`
    /// из [`Any`], чтобы привести `self` к конкретному типу и изменить поле, а
    /// затем вызвать `ctx.schedule_redraw()`. Следующий рендер увидит обновлённое
    /// состояние (макрос `#[component]` создаёт новый экземпляр при каждом
    /// `render`, поэтому мутации должны быть видны на следующем кадре).
    fn on_event(&mut self, _event: &Event, _ctx: &mut EventCtx<'_>) {}
}

/// Даункаст `dyn CustomElement` к конкретному типу.
///
/// Псевдоним для читаемости тестов и отладочного кода. В production-коде
/// не нужен — плагин уже знает свой тип внутри `on_event` (через `&mut self`).
///
/// ```rust
/// use light_vdom::plugins::{CustomElement, downcast_custom};
/// use std::cell::Cell;
///
/// struct Counter { count: Cell<i32> }
/// impl CustomElement for Counter {
///     fn tag(&self) -> &'static str { "counter" }
///     fn render(&self, _: &[(&str, String)], _: &[light_vdom::vdom::VElement]) -> light_vdom::vdom::VElement { unimplemented!() }
///     fn on_event(&mut self, e: &light_vdom::vdom::Event, ctx: &mut light_vdom::plugins::EventCtx) {
///         if matches!(e, light_vdom::vdom::Event::Click) {
///             self.count.set(self.count.get() + 1);
///             ctx.schedule_redraw();
///         }
///     }
/// }
/// let mut box_elem: Box<dyn CustomElement> = Box::new(Counter { count: Cell::new(0) });
/// let counter = downcast_custom::<Counter>(&*box_elem).expect("должен быть Counter");
/// assert_eq!(counter.count.get(), 0);
/// ```
pub fn downcast_custom<T: 'static>(elem: &dyn CustomElement) -> Option<&T> {
    // `CustomElement: Any`, therefore `&dyn CustomElement` coerces to `&dyn Any`
    // (unsize_coercion, stable since Rust 1.86).
    let any: &dyn Any = elem;
    any.downcast_ref::<T>()
}

/// Контекст события, передаваемый в [`CustomElement::on_event`].
///
/// Единственное действие, доступное элементу, — запросить перерисовку окна
/// ([`schedule_redraw`](Self::schedule_redraw)). Поле `redraw` скрыто
/// (`pub(crate)`): плагин не имеет прямого доступа к компоненту. Поле
/// `target` — ключ узла, на который доставлялось событие: плагин использует
/// его, чтобы понять, какой именно элемент поддерева получил событие.
pub struct EventCtx<'a> {
    /// Замыкание, вызываемое при перерисовке (внутреннее).
    pub redraw: &'a dyn Fn(),
    /// Ключ узла, получившего событие (внутри кастомного элемента — ключ
    /// узла кастомного элемента в дереве окна).
    pub target: String,
}

impl<'a> EventCtx<'a> {
    /// Создаёт новый контекст событий без указания целевого узла.
    ///
    /// `redraw` — замыкание, которое вызывается при
    /// [`schedule_redraw`](Self::schedule_redraw). В production-коде ядро
    /// создаёт этот экземпляр самостоятельно; публичный конструктор нужен
    /// для тестов и интеграционных примеров.
    pub fn new(redraw: &'a dyn Fn()) -> Self {
        Self {
            redraw,
            target: String::new(),
        }
    }

    /// Создаёт новый контекст событий с целевым узлом `target`.
    ///
    /// `target` — ключ узла, которому доставляется событие; передаётся
    /// плагину в [`EventCtx::target`](Self::target).
    pub fn with_target(redraw: &'a dyn Fn(), target: impl Into<String>) -> Self {
        Self {
            redraw,
            target: target.into(),
        }
    }

    /// Запрашивает перерисовку окна (вызывается оконным бэкендом после
    /// обработки всех событий текущего кадра).
    pub fn schedule_redraw(&self) {
        (self.redraw)();
    }
}

/// Фабрика кастомного элемента: метаданные + функция создания экземпляра.
///
/// Хранится в distributed-slice [`REGISTERED_COMPONENTS`]. Все поля
/// `&'static`, чтобы фабрика могла жить в статическом слайсе.
#[derive(Debug)]
pub struct CustomElementFactory {
    /// Тег, под которым элемент ищется (`lookup`).
    pub tag: &'static str,
    /// Требуемая версия ядра в semver-формате (например `^0.18`). Проверяется
    /// [`check_core_version`] перед созданием экземпляра.
    pub core_version_req: &'static str,
    /// Название крейта-плагина (для диагностики).
    pub crate_name: &'static str,
    /// Теги/возможности, предоставляемые этим крейтом.
    pub provides: &'static [&'static str],
    /// Функция создания экземпляра элемента.
    pub factory: fn() -> Box<dyn CustomElement>,
}

/// Distributed-slice всех зарегистрированных плагинов.
///
/// Пустой, если ни один плагин не подключён. Плагин добавляет фабрику:
/// `#[linkme::distributed_slice(REGISTERED_COMPONENTS)]`.
#[linkme::distributed_slice]
pub static REGISTERED_COMPONENTS: [CustomElementFactory];

/// Находит зарегистрированную фабрику по тегу.
///
/// Линейный поиск: количество плагинов невелико (единицы-десятки), так что
/// хэш-таблица не нужна.
pub fn lookup(tag: &str) -> Option<&'static CustomElementFactory> {
    REGISTERED_COMPONENTS
        .iter()
        .find(|factory| factory.tag == tag)
}

/// Проверяет, удовлетворяет ли текущая версия ядра требование `req`.
///
/// Поддерживается префикс `^MAJOR.MINOR[.PATCH]` (semver caret). Считает
/// версию `[MAJOR, MINOR, PATCH]` из [`env!("CARGO_PKG_VERSION")`] и
/// сравнивает:
/// - `MAJOR == 0`: совместимо, если текущий `MINOR >= req_minor` (patch
///   игнорируется, как принято для 0.x версий);
/// - `MAJOR > 0`: `MAJOR` равны, `MINOR >= req_minor`, при равенстве `MINOR`
///   — `PATCH >= req_patch` (если patch задан в требовании).
///
/// Валидным считается только формат `^N.N[N]` — всё остальное (включая
/// пустую строку и опечатки) ошибается.
///
/// Возвращает `Ok(())`, если требование выполнено, иначе `Err` с причиной.
pub fn check_core_version(req: &str) -> Result<(), String> {
    let Some(caret) = req.strip_prefix('^') else {
        return Err(format!(
            "неподдерживаемый формат версии: {req:?} (ожидалось ^MAJOR.MINOR)"
        ));
    };
    let parts: Vec<&str> = caret.split('.').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return Err(format!(
            "неподдерживаемый формат версии: {req:?} (ожидалось ^MAJOR.MINOR)"
        ));
    }
    let req_major: u64 = parts[0]
        .parse()
        .map_err(|_| format!("неверная major-версия: {req:?}"))?;
    let req_minor: u64 = parts[1]
        .parse()
        .map_err(|_| format!("неверная minor-версия: {req:?}"))?;
    // Patch: опционален; по умолчанию 0.
    let req_patch: u64 = parts
        .get(2)
        .and_then(|p| p.trim().parse::<u64>().ok())
        .unwrap_or(0);

    let cur = env!("CARGO_PKG_VERSION");
    let (cur_major, cur_minor, cur_patch): (u64, u64, u64) =
        parse_triple(cur).ok_or_else(|| format!("не удалось разобрать версию ядра {cur:?}"))?;

    let ok = if req_major == 0 {
        // ^0.N: совместимо при MINOR >= N (patch игнорируется).
        cur_major == 0 && cur_minor >= req_minor
    } else {
        // ^N.N(.P) при N > 0: MAJOR равны, MINOR >= N, при равенстве MINOR —
        // PATCH >= P.
        cur_major == req_major
            && (cur_minor > req_minor || (cur_minor == req_minor && cur_patch >= req_patch))
    };
    if ok {
        Ok(())
    } else {
        Err(format!(
            "требуемая версия ядра {req:?} несовместима с текущей {cur:?}"
        ))
    }
}

/// Разбирает `MAJOR.MINOR.PATCH` в тройку чисел.
///
/// Pre-release (`-…`) и build-метаданные (`+…`) игнорируются для тройки
/// совместимости: alpha-ядро `0.21.0-alpha.1` считается своим release-триплетом
/// `(0, 21, 0)`. Это осознанное упрощение кастомного матчера (настоящая
/// semver-семантика — отдельный ticket); формат требования остаётся
/// `^MAJOR.MINOR[.PATCH]`.
fn parse_triple(s: &str) -> Option<(u64, u64, u64)> {
    let base = s.split(['-', '+']).next().unwrap_or(s);
    let mut nums = base.split('.').take(3).map(str::trim);
    let major = nums.next()?.parse::<u64>().ok()?;
    let minor = nums.next()?.parse::<u64>().ok()?;
    let patch = nums.next()?.parse::<u64>().ok()?;
    Some((major, minor, patch))
}

/// Строит кастомный элемент в **статическом** пути (`#[template]`, без
/// `runtime-templates`).
///
/// Вызывается сгенерированным кодом макроса. Повторяет семантику
/// [`crate::runtime::parse::build_custom_element`]:
/// 1. `lookup(tag)` + `check_core_version` (иначе — деградация: пустой
///    `Custom(tag)` с детьми и атрибутами, предупреждение один раз на тег);
/// 2. `instance.render(&attrs, &children)`;
/// 3. перекраска корня в `NodeKind::Custom(tag)` (лист оборачивается в
///    `Column`);
/// 4. `store_custom_instance(key, instance)` — чтобы окно могло доставлять
///    `on_event` так же, как в runtime-пути.
pub fn render_custom_static(
    tag: &'static str,
    key: &'static str,
    attrs: Vec<(&'static str, String)>,
    children: Vec<VElement>,
) -> VElement {
    let factory = match lookup(tag) {
        Some(factory) => factory,
        None => {
            warn_once(
                tag,
                "плагин не подключён; добавьте `use <crate> as _;` в main.rs (linkme)",
            );
            return VElement::container(key, NodeKind::Custom(tag), children)
                .with_tag(tag)
                .with_attrs(attrs);
        }
    };
    if let Err(msg) = check_core_version(factory.core_version_req) {
        warn_once(tag, &msg);
        return VElement::container(key, NodeKind::Custom(tag), children)
            .with_tag(tag)
            .with_attrs(attrs);
    }
    let instance = (factory.factory)();
    let rendered = instance.render(&attrs, &children);
    finish_custom_render(instance, rendered, tag, key)
}

/// Отмечен ли уже факт предупреждения по тегу (однократная диагностика).
static REPORTED: LazyLock<Mutex<HashSet<&'static str>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));

/// Печатает предупреждение об интеграции кастомного элемента, не чаще одного
/// раза на тег. Печатает и в release: это ошибка интеграции, её надо видеть.
fn warn_once(tag: &'static str, msg: &str) {
    let mut guard = REPORTED.lock().unwrap_or_else(|guard| guard.into_inner());
    if guard.insert(tag) {
        eprintln!("light: {tag}: {msg}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::custom::drain_custom_instances;
    use crate::vdom::NodeKind;

    /// Фиктивный плагин «datepicker», зарегистрированный в slice.
    ///
    /// Не содержит состояния: достаточно для проверки, что runtime
    /// действительно вызывает `render` и оборачивает результат в
    /// `NodeKind::Custom`. Реальные плагины хранят состояние в
    /// реактивных `Property` (один поток отрисовки) или в `RwLock`/
    /// `AtomicUsize`, если данные уходят в другие потоки.
    struct FakeDatepicker;

    impl CustomElement for FakeDatepicker {
        fn tag(&self) -> &'static str
        where
            Self: Sized,
        {
            "datepicker"
        }

        fn render(&self, attrs: &[(&'static str, String)], children: &[VElement]) -> VElement {
            let _ = (attrs, children);
            // Строим простое поддерево: Column с одним Text.
            VElement::container(
                "",
                NodeKind::Column,
                vec![VElement::leaf(
                    "",
                    NodeKind::Text {
                        content: "DatePicker".to_string(),
                    },
                )],
            )
        }
    }

    /// Фабрика фиктивного datepicker'а.
    ///
    /// Возвращает новый `Box` для каждого вызова (как в реальном плагине).
    const FAKE_DATEPICKER: CustomElementFactory = CustomElementFactory {
        tag: "datepicker",
        core_version_req: "^0.18",
        crate_name: "fake-datepicker",
        provides: &["datepicker"],
        factory: || Box::new(FakeDatepicker),
    };

    #[linkme::distributed_slice(REGISTERED_COMPONENTS)]
    static FAKE_DATEPICKER_ENTRY: CustomElementFactory = FAKE_DATEPICKER;

    /// Фиктивный плагин, записывающий attrs первым Text-узлом.
    struct AttrWriter;

    impl CustomElement for AttrWriter {
        fn tag(&self) -> &'static str
        where
            Self: Sized,
        {
            "attr-writer"
        }

        fn render(&self, attrs: &[(&'static str, String)], children: &[VElement]) -> VElement {
            let attrs_text = attrs
                .iter()
                .map(|(n, v)| format!("{n}={v}"))
                .collect::<Vec<_>>()
                .join(";");
            let mut children = children.to_vec();
            children.insert(
                0,
                VElement::leaf(
                    "",
                    NodeKind::Text {
                        content: attrs_text,
                    },
                ),
            );
            VElement::container("", NodeKind::Column, children)
        }
    }

    /// Фабрика фиктивного attr-writer'а.
    const FAKE_ATTR_WRITER: CustomElementFactory = CustomElementFactory {
        tag: "attr-writer",
        core_version_req: "^0.18",
        crate_name: "fake-attr-writer",
        provides: &["attr-writer"],
        factory: || Box::new(AttrWriter),
    };

    #[linkme::distributed_slice(REGISTERED_COMPONENTS)]
    static FAKE_ATTR_WRITER_ENTRY: CustomElementFactory = FAKE_ATTR_WRITER;

    /// Фиктивный плагин, возвращающий голый Text-лист (для проверки обёртки
    /// в Column).
    struct LeafPlugin;

    impl CustomElement for LeafPlugin {
        fn tag(&self) -> &'static str
        where
            Self: Sized,
        {
            "leaf"
        }

        fn render(&self, _attrs: &[(&'static str, String)], _children: &[VElement]) -> VElement {
            VElement::leaf(
                "",
                NodeKind::Text {
                    content: "leaf".to_string(),
                },
            )
        }
    }

    /// Фабрика фиктивного leaf-плагина.
    const FAKE_LEAF: CustomElementFactory = CustomElementFactory {
        tag: "leaf",
        core_version_req: "^0.18",
        crate_name: "fake-leaf",
        provides: &["leaf"],
        factory: || Box::new(LeafPlugin),
    };

    #[linkme::distributed_slice(REGISTERED_COMPONENTS)]
    static FAKE_LEAF_ENTRY: CustomElementFactory = FAKE_LEAF;

    /// Есть ли в дереве Text-узел с таким содержимым.
    fn has_text(node: &VElement, text: &str) -> bool {
        if let NodeKind::Text { content } = &node.kind
            && content == text
        {
            return true;
        }
        node.children.iter().any(|c| has_text(c, text))
    }

    #[test]
    fn lookup_finds_registered_datepicker() {
        let factory = lookup("datepicker");
        assert!(factory.is_some(), "datepicker должен быть зарегистрирован");
        let f = factory.unwrap();
        assert_eq!(f.tag, "datepicker");
        assert_eq!(f.crate_name, "fake-datepicker");
        assert_eq!(f.provides, &["datepicker"]);
    }

    #[test]
    fn lookup_unknown_returns_none() {
        assert!(lookup("unknown-tag").is_none());
    }

    #[test]
    fn parse_triple_strips_prerelease_and_build() {
        // Pre-release и build-метаданные игнорируются для тройки совместимости.
        assert_eq!(parse_triple("0.21.0-alpha.1"), Some((0, 21, 0)));
        assert_eq!(parse_triple("1.2.3+build.5"), Some((1, 2, 3)));
        assert_eq!(parse_triple("1.2.3"), Some((1, 2, 3)));
        // Мусор (не число на первой позиции) → None.
        assert_eq!(parse_triple("abc"), None);
        // Пустая строка: нет ни major, ни minor → None.
        assert_eq!(parse_triple(""), None);
    }

    /// Текущая версия ядра как тройка (без pre-release/build — см. doc `parse_triple`).
    fn cur_version_triple() -> (u64, u64, u64) {
        let v = env!("CARGO_PKG_VERSION");
        parse_triple(v).unwrap_or_else(|| panic!("не удалось разобрать CARGO_PKG_VERSION {v:?}"))
    }

    #[test]
    fn check_core_version_accepts_compatible() {
        // Ожидания выводятся из текущей версии ядра (env! CARGO_PKG_VERSION),
        // а не хардкодятся: после bump до 0.21.x старый хардкод ^0.18 падал.
        let (cur_major, cur_minor, _) = cur_version_triple();
        // ^MAJOR.MINOR текущей тройки — всегда совместимо (minor-floor совпадает).
        let req_current = format!("^{cur_major}.{cur_minor}");
        assert!(
            check_core_version(&req_current).is_ok(),
            "^{cur_major}.{cur_minor} должно пройти"
        );
        // ^0.0 проходит при любой 0.x версии (minor >= 0).
        assert!(check_core_version("^0.0").is_ok());
        // Для 0.x с cur_minor > 0: предшествующий минор тоже совместим
        // (minor-floor: cur_minor >= cur_minor - 1).
        if cur_major == 0 && cur_minor > 0 {
            let prev = format!("^0.{}", cur_minor - 1);
            assert!(
                check_core_version(&prev).is_ok(),
                "{prev} должно проходить (0.x minor-floor)"
            );
        }
    }

    #[test]
    fn check_core_version_rejects_incompatible() {
        let (cur_major, cur_minor, _) = cur_version_triple();
        // Минор вперёд на один — несовместимо (требование выше текущей версии).
        let ahead = format!("^{}.{cur_minor}", cur_major + 1);
        assert!(check_core_version(&ahead).is_err());
        // Для 0.x: требование следующего минора тоже несовместимо.
        if cur_major == 0 {
            let next = format!("^0.{}", cur_minor + 1);
            assert!(
                check_core_version(&next).is_err(),
                "{next} должно ошибаться (0.x minor-floor)"
            );
        }
        // ^1.0.0 при cur_major == 0: MAJOR не совпадает → несовместимо.
        if cur_major == 0 {
            assert!(check_core_version("^1.0.0").is_err());
        }
        // Без карета и пустая строка — неподдерживаемый формат.
        assert!(check_core_version("0.18").is_err());
        assert!(check_core_version("").is_err());
    }

    #[test]
    fn check_core_version_semantics_by_major() {
        // Семантика матчера `check_core_version` (loose, не formальный semver):
        //
        //   major == 0 (0.x):     cur_minor >= req_minor
        //   major >= 1 (N.x):     same major && (cur_minor > req_minor ||
        //                           (cur_minor == req_minor && cur_patch >= req_patch))
        //
        // Тест строится без хардкода версий: все значения выводятся из
        // `CARGO_PKG_VERSION` через `cur_version_triple()`.
        let (cur_major, cur_minor, cur_patch) = cur_version_triple();

        if cur_major == 0 {
            // 0.x: любое ^N.M.P (N >= 1) — несовместимо из-за разности major.
            assert!(
                check_core_version("^1.0.0").is_err(),
                "0.x ядро: ^1.0.0 должно быть err"
            );
            assert!(
                check_core_version("^2.3.4").is_err(),
                "0.x ядро: ^2.3.4 должно быть err"
            );
            // Текущий minor — совместим (cur_minor >= cur_minor).
            assert!(
                check_core_version(&format!("^{cur_major}.{cur_minor}")).is_ok(),
                "0.x ядро: ^{cur_major}.{cur_minor} должно быть ok"
            );
        } else {
            // N.x (major >= 1):
            let req_minor = cur_minor + 1;
            let req_patch = cur_patch + 1;
            // 1. `^{M}.{cur_minor+1}.0` — req_minor > cur_minor → err.
            assert!(
                check_core_version(&format!("^{cur_major}.{req_minor}.0")).is_err(),
                "N.x ядро: ^{cur_major}.{req_minor}.0 должно быть err (req_minor > cur_minor)"
            );
            // 2. `^{M}.{cur_minor}.{cur_patch+1}` — req_patch > cur_patch → err (floor по patch).
            assert!(
                check_core_version(&format!("^{cur_major}.{cur_minor}.{req_patch}")).is_err(),
                "N.x ядро: ^{cur_major}.{cur_minor}.{req_patch} должно быть err (req_patch > cur_patch)"
            );

            // 3. `^{M}.0` — req = M.0.0: cur_minor > 0 → cur_minor > req_minor(0) → ok;
            //    cur_minor == 0 (т.е. 1.0.0) → cur_minor == req_minor, cur_patch >= 0 → тоже ok.
            //    Поэтому при ЛЮБОМ cur_minor этот запрос совместим.
            assert!(
                check_core_version(&format!("^{cur_major}.0")).is_ok(),
                "N.x ядро: ^{cur_major}.0 должно быть ok (cur_minor >= 0 всегда)"
            );
        }
    }

    #[test]
    fn check_core_version_tolerates_prerelease_kernel() {
        // Regression-тест к BUG 0c: на pre-release ядре (например
        // 0.21.0-alpha.1) parse_triple отдаёт release-триплет (0, 21, 0),
        // поэтому "^0.21" должен проходить, хотя в строке есть "-alpha.1".
        // Triple игнорирует pre-release — это осознанное упрощение матчера.
        let (cur_major, cur_minor, _) = cur_version_triple();
        let req = format!("^{cur_major}.{cur_minor}");
        assert!(
            check_core_version(&req).is_ok(),
            "^{cur_major}.{cur_minor} должно проходить на ядре {cur:?} (pre-release игнорируется)",
            cur = env!("CARGO_PKG_VERSION")
        );
    }

    // ------------------------------------------------------------------
    // render_custom_static (статический путь, PHASE4-00)
    //
    // Карта экземпляров thread-local и общая для всех тестов — очищаем
    // до/после каждого вызова (паттерн из light-core/tests/custom_elements.rs).
    // ------------------------------------------------------------------

    #[test]
    fn render_custom_static_renders_and_repaints_root() {
        drain_custom_instances();
        let children = vec![VElement::leaf(
            "",
            NodeKind::Text {
                content: "child".to_string(),
            },
        )];
        let el = render_custom_static(
            "datepicker",
            "0.1",
            vec![("name", "user".to_string())],
            children,
        );
        assert!(
            matches!(el.kind, NodeKind::Custom("datepicker")),
            "корень обязан быть перекрашен в Custom"
        );
        assert!(
            has_text(&el, "DatePicker"),
            "контент плагина обязан быть в дереве"
        );
        drain_custom_instances();
    }

    #[test]
    fn render_custom_static_passes_attrs_to_plugin() {
        drain_custom_instances();
        let children = vec![VElement::leaf(
            "",
            NodeKind::Text {
                content: "child".to_string(),
            },
        )];
        let el = render_custom_static(
            "attr-writer",
            "0.2",
            vec![("a", "1".to_string()), ("b", "2".to_string())],
            children,
        );
        // AttrWriter пишет attrs первым Text-узлом в порядке передачи.
        assert!(
            has_text(&el, "a=1;b=2"),
            "attrs обязаны дойти до плагина в порядке"
        );
        drain_custom_instances();
    }

    #[test]
    fn render_custom_static_wraps_leaf_in_column() {
        drain_custom_instances();
        let el = render_custom_static("leaf", "0.3", Vec::new(), Vec::new());
        assert!(matches!(el.kind, NodeKind::Custom("leaf")));
        // Плагин вернул лист: корень перекрашен в Custom (контейнер), а лист
        // остаётся его единственным ребёнком.
        assert_eq!(el.children.len(), 1);
        assert!(matches!(el.children[0].kind, NodeKind::Text { .. }));
        drain_custom_instances();
    }

    #[test]
    fn render_custom_static_unknown_tag_degrades() {
        drain_custom_instances();
        let children = vec![VElement::leaf(
            "",
            NodeKind::Text {
                content: "child".to_string(),
            },
        )];
        let el = render_custom_static("unknown-tag", "0.4", vec![("a", "1".to_string())], children);
        // Деградация: Custom(tag) с детьми и атрибутами, без паники.
        assert!(matches!(el.kind, NodeKind::Custom("unknown-tag")));
        assert_eq!(el.tag, "unknown-tag");
        assert_eq!(el.attrs, vec![("a", "1".to_string())]);
        assert_eq!(el.children.len(), 1);
        drain_custom_instances();
    }

    #[test]
    fn render_custom_static_stores_instance_by_key() {
        drain_custom_instances();
        let children = vec![VElement::leaf(
            "",
            NodeKind::Text {
                content: "child".to_string(),
            },
        )];
        render_custom_static("datepicker", "0.5", Vec::new(), children);
        let map = drain_custom_instances();
        assert!(
            map.contains_key("0.5"),
            "реестр обязан содержать запись по ключу"
        );
        drain_custom_instances();
    }
}
