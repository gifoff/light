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
//!     core_version_req: "^0.24",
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
    /// Требуемая версия ядра в semver-формате (например `^0.24`). Проверяется
    /// [`check_core_version`] перед созданием экземпляра; поддерживаются
    /// любые требования [`semver::VersionReq`], а «голые» версии (`0.24`)
    /// semver трактует как caret (`^0.24`).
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
/// Требование разбирается как [`semver::VersionReq`]: поддерживаются любые
/// требования semver (`^`, `~`, `=`, `>=`, `<=`, `>`, `<`, диапазоны), а так же
/// «голые» версии без оператора (например `0.24`) — semver трактует их как
/// caret-требование (`^0.24`).
///
/// **Единое правило pre-release**: pre-release (`-…`) и build-метаданные
/// (`+…`) текущей версии ядра игнорируются при проверке — ядро
/// `0.24.0-alpha.1` считается `0.24.0`. Требование применяется как есть.
/// Известное ограничение: точное pre-release-требование
/// (`=0.24.0-alpha.1`) не матчит нормализованную текущую версию
/// (`0.24.0`); в манифестах компонентов используются caret-требования.
///
/// Возвращает `Ok(())`, если требование выполнено, иначе `Err` с причиной.
pub fn check_core_version(req: &str) -> Result<(), String> {
    let current = env!("CARGO_PKG_VERSION");
    if matches_core(req, current)? {
        Ok(())
    } else {
        Err(format!(
            "требуемая версия ядра {req:?} несовместима с текущей {current:?}"
        ))
    }
}

/// Чистая проверка требования `req` против версии ядра `current`.
///
/// - Требование разбирается как [`semver::VersionReq`] (голые версии,
///   например `0.24`, semver трактует как caret-требование); ошибка
///   разбора — `Err`.
/// - Текущая версия разбирается как [`semver::Version`]; ошибка разбора —
///   `Err`.
/// - У текущей версии обнуляются `pre` и `build` (см. правило
///   pre-release в [`check_core_version`]).
/// - Возвращает результат `req.matches(effective_current)`.
pub(crate) fn matches_core(req: &str, current: &str) -> Result<bool, String> {
    let version_req = semver::VersionReq::parse(req)
        .map_err(|_| format!("неподдерживаемый формат требования версии ядра: {req:?}"))?;
    let mut current = semver::Version::parse(current)
        .map_err(|_| format!("не удалось разобрать версию ядра {current:?}"))?;
    current.pre = semver::Prerelease::EMPTY;
    current.build = semver::BuildMetadata::EMPTY;
    Ok(version_req.matches(&current))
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

    /// Требование к версии ядра для тестовых фабрик: выводится из
    /// `CARGO_PKG_VERSION`, чтобы после bump не ломаться (true semver).
    const TEST_CORE_REQ: &str = concat!("^", env!("CARGO_PKG_VERSION"));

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
        core_version_req: TEST_CORE_REQ,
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
        core_version_req: TEST_CORE_REQ,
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
        core_version_req: TEST_CORE_REQ,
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

    /// Текущая версия ядра как тройка (без pre-release/build — см. правило
    /// pre-release в doc [`check_core_version`]).
    fn cur_version_triple() -> (u64, u64, u64) {
        let v = env!("CARGO_PKG_VERSION");
        let parsed = semver::Version::parse(v)
            .unwrap_or_else(|_| panic!("не удалось разобрать CARGO_PKG_VERSION {v:?}"));
        (parsed.major, parsed.minor, parsed.patch)
    }

    /// Таблица границ настоящего semver-матчера (T17/S3): `matches_core`
    /// применяется к версии ядра через [`semver::VersionReq`], у текущей
    /// версии pre/build срезаются, requirement — как есть.
    #[test]
    fn matches_core_boundary_table() {
        // `^0.24` принимает 0.24.0, 0.24.9, 0.24.0-alpha.1, 0.24.9+build.
        assert!(matches_core("^0.24", "0.24.0").unwrap());
        assert!(matches_core("^0.24", "0.24.9").unwrap());
        assert!(matches_core("^0.24", "0.24.0-alpha.1").unwrap());
        assert!(matches_core("^0.24", "0.24.9+build").unwrap());
        // `^0.24` отклоняет 0.23.9, 0.25.0, 1.0.0.
        assert!(!matches_core("^0.24", "0.23.9").unwrap());
        assert!(!matches_core("^0.24", "0.25.0").unwrap());
        assert!(!matches_core("^0.24", "1.0.0").unwrap());
        // `^0.24.5` принимает 0.24.5, 0.24.9; отклоняет 0.24.4.
        assert!(matches_core("^0.24.5", "0.24.5").unwrap());
        assert!(matches_core("^0.24.5", "0.24.9").unwrap());
        assert!(!matches_core("^0.24.5", "0.24.4").unwrap());
        // `^1.2.3` принимает 1.2.3, 1.9.0; отклоняет 1.2.2, 2.0.0.
        assert!(matches_core("^1.2.3", "1.2.3").unwrap());
        assert!(matches_core("^1.2.3", "1.9.0").unwrap());
        assert!(!matches_core("^1.2.3", "1.2.2").unwrap());
        assert!(!matches_core("^1.2.3", "2.0.0").unwrap());
        // `^0.0.3` принимает 0.0.3; отклоняет 0.0.4.
        assert!(matches_core("^0.0.3", "0.0.3").unwrap());
        assert!(!matches_core("^0.0.3", "0.0.4").unwrap());
        // `0.24` (без `^`) — валидный caret-эквивалент: принимает 0.24.0.
        assert!(matches_core("0.24", "0.24.0").unwrap());
        // Неверные требования — Err.
        assert!(matches_core("", "0.24.0").is_err());
        assert!(matches_core("^", "0.24.0").is_err());
        assert!(matches_core("not-a-version", "0.24.0").is_err());
        assert!(matches_core(">=", "0.24.0").is_err());
        // Битая текущая версия — Err.
        assert!(matches_core("^0.24", "not-a-version").is_err());
        // `^0.24.0-alpha.1` + текущая `0.24.0` — true (release выше pre).
        assert!(matches_core("^0.24.0-alpha.1", "0.24.0").unwrap());
        // Точное `=0.24.0-alpha.1` + текущая `0.24.0-alpha.1` — false:
        // это известное ограничение единого правила pre-release (текущая
        // версия нормализуется до release, а точное pre-требование к ней
        // не матчит). В манифестах компонентов используются caret-требования.
        assert!(!matches_core("=0.24.0-alpha.1", "0.24.0-alpha.1").unwrap());
    }

    /// `check_core_version` на текущей `CARGO_PKG_VERSION`: caret-требование
    /// к текущему minor проходит; ошибка содержит исходную текущую версию.
    #[test]
    fn check_core_version_on_current_version() {
        let (cur_major, cur_minor, cur_patch) = cur_version_triple();
        let cur = env!("CARGO_PKG_VERSION");
        // `^MAJOR.MINOR` текущей тройки — совместимо.
        let req_current = format!("^{cur_major}.{cur_minor}");
        assert!(
            check_core_version(&req_current).is_ok(),
            "^{cur_major}.{cur_minor} должно пройти"
        );
        // `^MAJOR.MINOR.(PATCH+1)` — несовместимо (регресс на старый матчер).
        let req_patch = cur_patch + 1;
        let req_patch_above = format!("^{cur_major}.{cur_minor}.{req_patch}");
        assert!(check_core_version(&req_patch_above).is_err());
        // Ошибка содержит исходную CARGO_PKG_VERSION.
        let err = check_core_version(&req_patch_above).unwrap_err();
        assert!(
            err.contains(cur),
            "ошибка {err:?} должна содержать исходную версию ядра {cur:?}"
        );
    }

    /// Регресс-тест на старый самописный матчер (T17/S3): он сравнивал для
    /// 0.x только `cur_minor >= req_minor`, поэтому предыдущий minor
    /// (`^0.23` на ядре 0.24.0) ошибочно проходил. Настоящий semver должен
    /// отклонять его: `^0.23` := `>=0.23.0, <0.24.0`.
    #[test]
    fn check_core_version_rejects_previous_minor() {
        let (cur_major, cur_minor, _) = cur_version_triple();
        assert!(
            cur_major == 0 && cur_minor > 0,
            "тест предполагает ядро 0.(minor>0).x, получено {cur_major}.{cur_minor}"
        );
        let prev = format!("^0.{}", cur_minor - 1);
        assert!(
            check_core_version(&prev).is_err(),
            "{prev} несовместимо с 0.{cur_minor}.0 по настоящему semver \
             (старый матчер возвращал Ok)"
        );
    }

    /// Регресс-тест на старый матчер: для 0.x он игнорировал patch, поэтому
    /// `^0.24.1` на ядре 0.24.0 ошибочно проходил. Настоящий semver:
    /// `^0.24.1` := `>=0.24.1, <0.25.0` — отклоняется.
    #[test]
    fn check_core_version_rejects_patch_above_current() {
        let (_, cur_minor, cur_patch) = cur_version_triple();
        let req_patch = cur_patch + 1;
        let req = format!("^0.{cur_minor}.{req_patch}");
        assert!(
            check_core_version(&req).is_err(),
            "{req} выше текущей патч-версии: настояшний semver отклоняет \
             (старый матчер игнорировал patch)"
        );
    }

    /// Регресс-тест на старый матчер: `^0.0` проходил на любой 0.x
    /// (`cur_minor >= 0`). Настоящий semver: `^0.0` := `>=0.0.0, <0.1.0` —
    /// для ядра 0.(minor>0).x несовместимо.
    #[test]
    fn check_core_version_rejects_zero_zero() {
        let (cur_major, cur_minor, _) = cur_version_triple();
        assert!(
            cur_major == 0 && cur_minor > 0,
            "тест предполагает ядро 0.(minor>0).x, получено {cur_major}.{cur_minor}"
        );
        assert!(
            check_core_version("^0.0").is_err(),
            "^0.0 несовместимо с 0.{cur_minor}.0 по настоящему semver \
             (старый матчер возвращал Ok)"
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
