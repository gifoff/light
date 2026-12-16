//! Виджет **List** (0.23.0): кастомный элемент `<list source="…" …>`.
//!
//! ## Модель
//!
//! Список — виртуализируемый скроллер с элементами-текстом. Данные живут в
//! [`ListHandle`] (ищется по `source` через thread-local реестр); сам виджет
//! не хранит постоянного состояния — экземпляр пересоздаётся при каждом
//! рендере, поэтому в `render` он лишь складывает ссылку на handle в `RefCell`
//! и использует её в `on_event`.
//!
//! Атрибуты (все опциональные; дефолты виджета применяются всегда, явный
//! атрибут их переопределяет):
//!
//! | атрибут       | поле            | дефолт              |
//! |---------------|-----------------|---------------------|
//! | `source`      | ключ handle     | (без него — пустой) |
//! | `item-height` | высота элемента (px) | `32`        |
//! | `height`      | высота скроллера (px) | `300`       |
//! | `buffer`      | буфер (элементы)| `3`                 |
//!
//! Данные меняет приложение через методы handle (`set_items` / `append_items`)
//! — они вызывают колбэки и запрашивают перерисовку.
//! События виджета:
//! - `Scroll` (со скроллера) → виджет записывает смещение в handle и у дна
//!   вызывает `on_load_more` (бесконечная подгрузка).

use std::cell::RefCell;
use std::rc::Rc;

use light_fw_core::plugins::{CustomElement, CustomElementFactory, EventCtx};
use light_fw_core::vdom::{Event, NodeKind, Size, VElement, intern_key};

use super::data::math::VirtualWindow;
use super::data::{ListHandle, registry};

mod render;

/// Кастомный элемент `<list>`: виртуализированный список (см. doc модуля).
pub struct List {
    /// Handle, найденный по `source` в `render` (экземпляр пересоздаётся при
    /// каждом рендере, поэтому ссылка хранится здесь и используется в
    /// `on_event`).
    handle: RefCell<Option<Rc<ListHandle>>>,
    /// Конфигурация виджета, записанная в `render` и читаемая в `on_event`.
    config: RefCell<ListConfig>,
}

/// Конфигурация виджета `<list>` (высота элемента, высота скроллера, буфер).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ListConfig {
    /// Высота одного элемента (пиксели).
    pub item_height: f32,
    /// Высота скроллера (пиксели).
    pub height: f32,
    /// Дополнительное количество элементов, отрисовываемых за границами видимой
    /// области (защита от мерцания при прокрутке).
    pub buffer: usize,
}

impl Default for ListConfig {
    fn default() -> Self {
        Self {
            item_height: 32.0,
            height: 300.0,
            buffer: 3,
        }
    }
}

impl List {
    fn new() -> Self {
        Self {
            handle: RefCell::new(None),
            config: RefCell::new(ListConfig::default()),
        }
    }
}

impl CustomElement for List {
    fn tag(&self) -> &'static str
    where
        Self: Sized,
    {
        "list"
    }

    fn render(&self, attrs: &[(&'static str, String)], children: &[VElement]) -> VElement {
        // children намеренно игнорируются: `<list>` строит поддерево по
        // handle, найденному по `source` (см. doc модуля).
        let _ = children;

        // Дефолты виджета (применяются ВСЕГДА; явный атрибут перекрывает).
        let mut config = ListConfig::default();
        let mut source: Option<String> = None;
        for (name, val) in attrs {
            match *name {
                "source" => source = Some(val.clone()),
                "item-height" => config.item_height = parse_f32(val).unwrap_or(config.item_height),
                "height" => config.height = parse_f32(val).unwrap_or(config.height),
                "buffer" => config.buffer = parse_usize(val).unwrap_or(config.buffer),
                // Остальные атрибуты игнорируются.
                _ => {}
            }
        }
        // Защита от нулевых/отрицательных размеров (деление на ноль в
        // виртуализации).
        if config.item_height <= 0.0 {
            config.item_height = ListConfig::default().item_height;
        }
        if config.height <= 0.0 {
            config.height = ListConfig::default().height;
        }

        // Ищем handle по `source` и сохраняем ссылку для `on_event`.
        let handle = source.as_deref().and_then(registry::list);
        *self.handle.borrow_mut() = handle;
        *self.config.borrow_mut() = config;

        if let Some(handle) = self.handle.borrow().as_ref() {
            render::build(handle, &config)
        } else {
            // Нет handle (нет `source` или handle не зарегистрирован): рисуем
            // пустой контейнер, чтобы виджет не падал.
            let mut root = VElement::container(intern_key(""), NodeKind::Column, Vec::new());
            root.style.width = Size::Percent(100.0);
            root
        }
    }

    /// События: `Scroll` (смещение + infinite-подгрузка).
    fn on_event(&mut self, event: &Event, _ctx: &mut EventCtx<'_>) {
        let handle_ref = self.handle.borrow();
        let Some(handle) = handle_ref.as_ref() else {
            return;
        };
        if let Event::Scroll(info) = event {
            handle.set_scroll_offset(info.y);
            // У дна (в пределах 100 px) запрашиваем подгрузку.
            let config = self.config.borrow();
            let window = VirtualWindow::new(
                handle.len(),
                config.item_height,
                config.height,
                config.buffer,
            );
            if window.near_bottom(info.y, 100.0) {
                handle.load_more();
            }
        }
    }
}

/// Фабрика плагина: регистрирует кастомный элемент `list`
/// (distributed-slice). `const`: все поля — `&'static`/`fn pointer`.
///
/// `core_version_req: "^0.22"` — согласовано с другими виджетами light-fw-ui.
const LIST: CustomElementFactory = CustomElementFactory {
    tag: "list",
    core_version_req: "^0.22",
    crate_name: "light-fw-ui",
    provides: &["list"],
    factory: || Box::new(List::new()),
};

#[linkme::distributed_slice(light_fw_core::plugins::REGISTERED_COMPONENTS)]
static LIST_ENTRY: CustomElementFactory = LIST;

/// Парсит `px`/число в `f32` (`"32"` или `"32px"` → `32.0`).
fn parse_f32(value: &str) -> Option<f32> {
    let v = value.trim().strip_suffix("px").unwrap_or(value).trim();
    if v.is_empty() {
        return None;
    }
    v.parse::<f32>().ok()
}

/// Парсит целое в `usize` (`"3"` → `Some(3)`).
fn parse_usize(value: &str) -> Option<usize> {
    value.trim().parse::<usize>().ok()
}

#[cfg(test)]
mod tests {
    //! Unit-тесты List: дефолты, виртуализация, пустое состояние,
    //! infinite-подгрузка и регистрация.

    use super::super::data::model::TextItem;
    use super::super::data::theme;
    use super::*;
    use light_fw_core::plugins::lookup;
    use light_fw_core::vdom::{Align, Edges, Overflow, ScrollInfo, WhiteSpace};

    /// Создаёт handle с `n` элементами (id `i0000`.., текст `item <i>`).
    fn make_handle(source: &str, n: usize) -> Rc<ListHandle> {
        let items: Vec<TextItem> = (0..n)
            .map(|i| TextItem::new(format!("i{i:04}"), format!("item {i}")))
            .collect();
        ListHandle::new(source, items)
    }

    /// Рендерит `<list source="l-test">` с `rows` элементами и атрибутами,
    /// возвращает корень.
    fn render_with(rows: usize, attrs: &[(&'static str, &str)]) -> VElement {
        // Сильная ссылка на handle должна жить во время render: реестр хранит
        // только `Weak`.
        let _handle = make_handle("l-test", rows);
        let mut raw: Vec<(&'static str, String)> = vec![("source", "l-test".to_string())];
        raw.extend(attrs.iter().map(|(k, v)| (*k, (*v).to_string())));
        let t = List::new();
        t.render(&raw, &[])
    }

    /// Собирает скроллер из корня.
    fn scroller_of(root: &VElement) -> &VElement {
        root.children
            .iter()
            .find(|c| c.key.contains("scroller"))
            .expect("скроллер найден")
    }

    /// Собирает количество элементов в скроллере (узы с ключом `item-`).
    fn item_count(scroller: &VElement) -> usize {
        scroller
            .children
            .iter()
            .filter(|c| c.key.contains("item-"))
            .count()
    }

    /// Без атрибутов: высота скроллера 300, элементы 32px, буфер 3; скроллер
    /// содержит элементы.
    #[test]
    fn default_values() {
        let root = render_with(5, &[]);
        let scroller = scroller_of(&root);
        assert_eq!(scroller.style.height, Size::Px(300.0));
        assert_eq!(scroller.style.overflow_y, Overflow::Auto);
        // 5 элементов: все отрисованы (меньше видимого числа), спейсеры не
        // нужны.
        assert_eq!(item_count(scroller), 5);
        assert!(
            scroller
                .children
                .iter()
                .all(|c| !c.key.contains("top") && !c.key.contains("bottom"))
        );
    }

    /// Виртуализация: 100 элементов, viewport 300, item-height 32 →
    /// отрисовывается `visible + 2*buffer` элементов, а не все 100.
    #[test]
    fn virtual_mode_renders_subset() {
        let root = render_with(100, &[]);
        let scroller = scroller_of(&root);
        // visible = ceil(300/32) = 10, buffer = 3 → end = 10 + 3 = 13.
        assert_eq!(
            item_count(scroller),
            13,
            "отрисовано только видимое + буфер"
        );
        // Нижний спейсер занимает место под остальные элементы.
        assert!(scroller.children.iter().any(|c| c.key.contains("bottom")));
    }

    /// Пустой список: скроллер содержит `Column` `:empty` (ширина 100%,
    /// padding 16, по центру) с текстом `:empty:text` «Нет данных».
    #[test]
    fn empty_state() {
        let root = render_with(0, &[]);
        let scroller = scroller_of(&root);
        assert_eq!(scroller.children.len(), 1);
        let empty = &scroller.children[0];
        assert!(empty.key.contains(":empty"));
        assert_eq!(empty.style.width, Size::Percent(100.0));
        assert_eq!(empty.style.padding, Edges::all(16.0));
        assert_eq!(empty.style.align_items, Align::Center);
        assert_eq!(empty.children.len(), 1);
        assert_eq!(empty.children[0].content(), Some("Нет данных"));
        assert_eq!(empty.children[0].style.font_color, Some(0x64748BFF));
    }

    /// Атрибуты размеров: `item-height`/`height`/`buffer`.
    #[test]
    fn size_attrs() {
        let root = render_with(
            10,
            &[("height", "400"), ("item-height", "40"), ("buffer", "5")],
        );
        let scroller = scroller_of(&root);
        assert_eq!(scroller.style.height, Size::Px(400.0));
        // Каждый элемент имеет высоту item-height (40px).
        let item = scroller
            .children
            .iter()
            .find(|c| c.key.contains("item-"))
            .expect("элемент найден");
        assert_eq!(item.style.height, Size::Px(40.0));
    }

    /// Скролл у дна вызывает `on_load_more` с числом элементов.
    #[test]
    fn scroll_infinite_loads_more() {
        let handle = make_handle("l-test", 100);
        let loaded = Rc::new(RefCell::new(usize::MAX));
        let cb = loaded.clone();
        handle.set_on_load_more(move |count| *cb.borrow_mut() = count);
        let raw: Vec<(&'static str, String)> = vec![("source", "l-test".to_string())];
        let mut t = List::new();
        t.render(&raw, &[]);
        // 100 элементов * 32px = 3200px; viewport 300 → max_scroll = 2900.
        let info = ScrollInfo {
            x: 0.0,
            y: 2900.0,
            max_x: 0.0,
            max_y: 2900.0,
        };
        let redraw = || {};
        let mut ctx = EventCtx::with_target(&redraw, "lst:l-test:scroller");
        t.on_event(&Event::Scroll(info), &mut ctx);
        assert_eq!(
            *loaded.borrow(),
            100,
            "on_load_more получил текущее количество элементов"
        );
    }

    /// Скролл вверху — `on_load_more` не вызывается.
    #[test]
    fn scroll_top_no_load_more() {
        let handle = make_handle("l-test", 100);
        let loaded = Rc::new(RefCell::new(usize::MAX));
        let cb = loaded.clone();
        handle.set_on_load_more(move |count| *cb.borrow_mut() = count);
        let raw: Vec<(&'static str, String)> = vec![("source", "l-test".to_string())];
        let mut t = List::new();
        t.render(&raw, &[]);
        let info = ScrollInfo {
            x: 0.0,
            y: 0.0,
            max_x: 0.0,
            max_y: 2900.0,
        };
        let redraw = || {};
        let mut ctx = EventCtx::with_target(&redraw, "lst:l-test:scroller");
        t.on_event(&Event::Scroll(info), &mut ctx);
        assert_eq!(
            *loaded.borrow(),
            usize::MAX,
            "вверху on_load_more не вызывается"
        );
    }

    /// D3 (list): после `set_items` смещение прокрутки клампится к новому
    /// содержимому, а не сбрасывается — окно остаётся видимым.
    #[test]
    fn list_set_items_clamps_scroll_window() {
        let handle = make_handle("l-test", 10_000);
        // Прокрутка до конца полного списка: 10000 * 32 - 300 = 319700.
        handle.set_scroll_offset(319_700.0);
        // Сокращаем до 500 элементов (фильтрация).
        let items: Vec<TextItem> = (0..500)
            .map(|i| TextItem::new(format!("i{i:04}"), format!("item {i}")))
            .collect();
        handle.set_items(items);

        let raw: Vec<(&'static str, String)> = vec![("source", "l-test".to_string())];
        let t = List::new();
        let root = t.render(&raw, &[]);
        let scroller = scroller_of(&root);
        // После клампинга: first_visible = 490, visible = 10, buffer = 3 →
        // 487..500 → 13 элементов (без клампинга было бы 3).
        assert_eq!(
            item_count(scroller),
            13,
            "после set_items отрисовано 13 элементов, а не 3"
        );
        // Верхний спейсер = render_start * item_height = 487 * 32.
        let top = scroller
            .children
            .iter()
            .find(|c| c.key.contains("top"))
            .expect("верхний спейсер найден");
        assert_eq!(top.style.height, Size::Px(487.0_f32 * 32.0));
        // Последний видимый элемент (i0499) присутствует в скроллере.
        assert!(
            scroller
                .children
                .iter()
                .any(|c| c.key.contains("item-i0499")),
            "i0499 должен быть виден после set_items + клампинга"
        );
    }

    /// Тег зарегистрирован в distributed-slice.
    #[test]
    fn list_registered_in_distributed_slice() {
        let Some(factory) = lookup("list") else {
            panic!("фабрика 'list' не найдена в REGISTERED_COMPONENTS");
        };
        assert_eq!(factory.tag, "list");
        assert_eq!(factory.crate_name, "light-fw-ui");
        assert_eq!(factory.provides, &["list"]);
        assert_eq!(factory.core_version_req, "^0.22");
    }

    /// B-UI-3: тема — корень: ширина 100%, фон ROW_BG, рамка 1px BORDER.
    #[test]
    fn list_root_theme() {
        let root = render_with(5, &[]);
        assert_eq!(root.style.width, Size::Percent(100.0));
        assert_eq!(root.style.background, Some(theme::ROW_BG));
        assert_eq!(root.style.border_size, 1.0);
        assert_eq!(root.style.border_color, Some(theme::BORDER));
    }

    /// B-UI-3: тема — элемент: `Row`, высота item_height, отступы слева/справа
    /// 12px, по центру, зебра по индексу рендера.
    #[test]
    fn list_item_theme() {
        let root = render_with(5, &[]);
        let scroller = scroller_of(&root);
        let items: Vec<_> = scroller
            .children
            .iter()
            .filter(|c| c.key.contains("item-"))
            .collect();
        assert_eq!(items.len(), 5);
        let item = &items[0];
        assert_eq!(item.style.height, Size::Px(32.0));
        assert_eq!(
            item.style.padding,
            Edges {
                top: 0.0,
                right: 12.0,
                bottom: 0.0,
                left: 12.0,
            }
        );
        assert_eq!(item.style.align_items, Align::Center);
        assert_eq!(item.style.background, Some(theme::ROW_BG));
        assert_eq!(items[1].style.background, Some(theme::ROW_ALT_BG));
    }

    /// B-UI-3: тема — текст элемента: FONT_SIZE, TEXT_MUTED, Nowrap.
    #[test]
    fn list_item_text_theme() {
        let root = render_with(5, &[]);
        let scroller = scroller_of(&root);
        let item = scroller
            .children
            .iter()
            .find(|c| c.key.contains("item-"))
            .expect("элемент найден");
        let text = &item.children[0];
        assert_eq!(text.style.font_size, Some(theme::FONT_SIZE));
        assert_eq!(text.style.font_color, Some(theme::TEXT_MUTED));
        assert_eq!(text.style.white_space, Some(WhiteSpace::Nowrap));
    }
}
