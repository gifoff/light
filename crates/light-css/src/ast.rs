//! AST CSS-подмножества Light: stylesheet, правила, селекторы, декларации.

/// Stylesheet — список правил в порядке их появления.
#[derive(Debug, Clone, PartialEq)]
pub struct Stylesheet {
    /// Правила.
    pub rules: Vec<Rule>,
}

impl Stylesheet {
    /// Добавляет правила другого stylesheet в конец.
    ///
    /// `Rule::order` перенумеровывается так, чтобы в объединённом наборе
    /// порядок был непрерывным (`0..rules.len()`) и соответствовал порядку
    /// добавления: правила из `other` идут после правил `self` и при равной
    /// специфичности выигрывают.
    pub fn append(&mut self, other: Stylesheet) {
        let offset = self.rules.len() as u32;
        for (i, rule) in other.rules.into_iter().enumerate() {
            self.rules.push(Rule {
                order: offset + i as u32,
                ..rule
            });
        }
    }
}

/// Rule — список селекторов и деклараций.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    /// Список селекторов (`selector_list`).
    pub selectors: Vec<Selector>,
    /// Декларации.
    pub declarations: Vec<Declaration>,
    /// Порядковый номер правила в stylesheet (0-based).
    pub order: u32,
}

/// Selector — сложное выражение: составные селекторы, связанные комбинаторами.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selector {
    /// Составные селекторы по порядку.
    pub parts: Vec<Compound>,
    /// Комбинаторы между составными (длина = `parts.len() - 1`).
    pub combinators: Vec<Combinator>,
    /// Специфичность.
    pub specificity: Specificity,
}

/// Compound — один «слоб» селектора: тег, универсальный, классы и id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compound {
    /// Тег (например, `div`).
    pub tag: Option<String>,
    /// Идентификатор (`#main`).
    pub id: Option<String>,
    /// Классы (`.card`).
    pub classes: Vec<String>,
    /// Универсальный селектор (`*`).
    pub universal: bool,
}

/// Combinator — как связаны составные селекторы внутри сложного.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Combinator {
    /// Потомок (белый пробел).
    Descendant,
    /// Дети (`>`).
    Child,
}

/// Specificity — вес селектора для каскада.
///
/// Считается как (кол-во `#id`, кол-во `.class`, кол-во tag). Универсальный
/// селектор `*` не учитывается: `*` → (0,0,0), `*.a` → (0,1,0), `*#id` → (1,0,0).
/// Порядок сортировки (`Ord`): сначала id, затем классы, затем типы.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Specificity {
    /// Количество `#id`.
    pub ids: u16,
    /// Количество `.class`.
    pub classes: u16,
    /// Количество tag.
    pub types: u16,
}

impl Specificity {
    /// Нулевая специфичность.
    pub const ZERO: Self = Self {
        ids: 0,
        classes: 0,
        types: 0,
    };
}

/// Declaration — одно «свойство: значение», опционально `!important`.
#[derive(Debug, Clone, PartialEq)]
pub struct Declaration {
    /// Свойство.
    pub property: Property,
    /// Значение.
    pub value: CssValue,
    /// Указано ли `!important`.
    pub important: bool,
}

/// Свойство CSS (whitelist поддерживаемых).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Property {
    /// `width`.
    Width,
    /// `height`.
    Height,
    /// `min-width`.
    MinWidth,
    /// `min-height`.
    MinHeight,
    /// `max-width`.
    MaxWidth,
    /// `max-height`.
    MaxHeight,
    /// `flex-grow`.
    FlexGrow,
    /// `flex-shrink`.
    FlexShrink,
    /// `flex`.
    Flex,
    /// `position`.
    Position,
    /// `top`.
    Top,
    /// `right`.
    Right,
    /// `bottom`.
    Bottom,
    /// `left`.
    Left,
    /// `overflow`.
    Overflow,
    /// `overflow-x`.
    OverflowX,
    /// `overflow-y`.
    OverflowY,
    /// `padding`.
    Padding,
    /// `margin`.
    Margin,
    /// `padding-top`.
    PaddingTop,
    /// `padding-right`.
    PaddingRight,
    /// `padding-bottom`.
    PaddingBottom,
    /// `padding-left`.
    PaddingLeft,
    /// `margin-top`.
    MarginTop,
    /// `margin-right`.
    MarginRight,
    /// `margin-bottom`.
    MarginBottom,
    /// `margin-left`.
    MarginLeft,
    /// `border-width`.
    BorderWidth,
    /// `border-color`.
    BorderColor,
    /// `background`.
    Background,
    /// `background-color`.
    BackgroundColor,
    /// `color`.
    Color,
    /// `font-size`.
    FontSize,
    /// `white-space`.
    WhiteSpace,
    /// `justify-content`.
    JustifyContent,
    /// `align-items`.
    AlignItems,
    /// `z-index`.
    ZIndex,
    /// `pointer-events`.
    PointerEvents,
}

/// Значение CSS.
#[derive(Debug, Clone, PartialEq)]
pub enum CssValue {
    /// Длина (`px`/`%`/`auto`).
    Length(Length),
    /// Дробное число (например, для `flex-grow`).
    Number(f32),
    /// Целое число (например, для `z-index`).
    Integer(i32),
    /// Цвет в формате `0xRRGGBBAA`.
    Color(u32),
    /// Ключевое слово или канонический текст многозначного значения
    /// (`flex`, `padding`, `margin`).
    Ident(String),
}

/// Длина.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Length {
    /// Абсолютный размер в пикселях.
    Px(f32),
    /// Размер в процентах (`0`–`100`).
    Percent(f32),
    /// Размер по содержимому.
    Auto,
}

/// Участие узла в потоке (`position`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PositionKind {
    /// Обычный поток.
    Flow,
    /// Абсолютное позиционирование.
    Absolute,
}

/// Режим переполнения контейнера по оси.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverflowKind {
    /// Содержимое может выходить за границы.
    Visible,
    /// Содержимое обрезается.
    Hidden,
    /// Прокрутка появляется при переполнении.
    Auto,
    /// Полоса прокрутки резервируется всегда.
    Scroll,
}

/// Режим переноса текста (`white-space`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhiteSpaceKind {
    /// Переносить текст по словам.
    Normal,
    /// Не переносить текст.
    Nowrap,
}

/// Выравнивание по оси.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlignKind {
    /// Прижать к началу оси.
    Start,
    /// Центрировать по оси.
    Center,
    /// Прижать к концу оси.
    End,
}

/// Отступы по четырём сторонам (px).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EdgesPx {
    /// Отступ сверху.
    pub top: f32,
    /// Отступ справа.
    pub right: f32,
    /// Отступ снизу.
    pub bottom: f32,
    /// Отступ слева.
    pub left: f32,
}

impl EdgesPx {
    /// Нулевые отступы со всех сторон.
    pub const ZERO: Self = Self {
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    };

    /// Одинаковый отступ со всех сторон.
    pub const fn all(value: f32) -> Self {
        Self {
            top: value,
            right: value,
            bottom: value,
            left: value,
        }
    }
}
