/// Сегмент текстового узла шаблона.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Segment {
    /// Буквальный текст.
    Literal(String),
    /// Путь к реактивному свойству (например, `state.count`).
    Path(String),
    /// Выражение (литералы, арифметика, тернарник, вызовы методов).
    ///
    /// Разрешается на этапе компиляции макросом (`light-fw-macros`); в runtime
    /// интерпретируется интерпретатором light-vdom (S2 0.24.0), а вызовы
    /// методов и ошибки оценки — откат на статическое дерево.
    Expression(Expression),
}

/// Выражение внутри `{{ … }}`: текст с позиции в источнике.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expression {
    /// Текст выражения в источнике (без `{{`/`}}`, обрезанный).
    pub raw: String,
    /// Позиция начала интерполяции (`{{`) в источнике.
    pub position: Position,
}

/// Позиция в источнике шаблона.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    /// Смещение от начала источника (0-based, в байтах).
    pub byte_offset: usize,
    /// Номер строки (1-based).
    pub line: usize,
    /// Номер колонки (1-based, в байтах).
    pub col: usize,
}

/// Атрибут элемента шаблона.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attr {
    /// Имя атрибута (возможно, директива: `@click`, `v-model`, `:disabled`).
    pub name: String,
    /// Значение атрибута в кавычках.
    pub value: String,
}

/// Элемент шаблона.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    /// Имя тега (как в источнике).
    pub name: String,
    /// Атрибуты в порядке появления.
    pub attrs: Vec<Attr>,
    /// Дочерние узлы.
    pub children: Vec<Node>,
}

/// Узел шаблона.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    /// Элемент с атрибутами и детьми.
    Element(Element),
    /// Текст с интерполяцией.
    Text(Vec<Segment>),
}
