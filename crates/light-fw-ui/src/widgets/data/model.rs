//! Модели данных для виджетов таблицы и списка (0.23.0).
//!
//! Конкретные строки/элементы реализуют трейты [`Row`] / [`ListItem`]; виджеты
//! хранят их в erased-виде (`Rc<dyn Row>` / `Rc<dyn ListItem>`), поэтому
//! пользователь может передавать собственные структуры.
//!
//! `Rc` — общая ссылка: при рендере строка читается без копирования.
//!
//! В v1 клетки — только текст (`Vec<String>`), элементы — только текст.

use std::fmt::Debug;

/// Строка таблицы.
///
/// Объектно-безопасный: хранится в виде `Rc<dyn Row>`.
#[cfg(feature = "widget-table")]
pub trait Row: Debug + 'static {
    /// Идентификатор строки (используется для ключа VDOM и колбэков).
    fn row_id(&self) -> &str;

    /// Клетки строки (текст).
    fn cells(&self) -> &[String];
}

/// Элемент списка.
///
/// Объектно-безопасный: хранится в виде `Rc<dyn ListItem>`.
#[cfg(feature = "widget-list")]
pub trait ListItem: Debug + 'static {
    /// Идентификатор элемента (используется для ключа VDOM и колбэков).
    fn item_id(&self) -> &str;

    /// Текст элемента.
    fn text(&self) -> &str;
}

/// Простая текстовая строка таблицы (удобный конкретный тип для примеров и
/// тестов).
#[cfg(feature = "widget-table")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextRow {
    /// Идентификатор строки.
    pub id: String,
    /// Клетки (текст).
    pub cells: Vec<String>,
}

#[cfg(feature = "widget-table")]
impl TextRow {
    /// Создаёт строку с id и клетками.
    pub fn new(id: impl Into<String>, cells: impl Into<Vec<String>>) -> Self {
        Self {
            id: id.into(),
            cells: cells.into(),
        }
    }
}

#[cfg(feature = "widget-table")]
impl Row for TextRow {
    fn row_id(&self) -> &str {
        &self.id
    }

    fn cells(&self) -> &[String] {
        &self.cells
    }
}

/// Простой текстовый элемент списка (удобный конкретный тип для примеров и
/// тестов).
#[cfg(feature = "widget-list")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextItem {
    /// Идентификатор элемента.
    pub id: String,
    /// Текст элемента.
    pub text: String,
}

#[cfg(feature = "widget-list")]
impl TextItem {
    /// Создаёт элемент с id и текстом.
    pub fn new(id: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
        }
    }
}

#[cfg(feature = "widget-list")]
impl ListItem for TextItem {
    fn item_id(&self) -> &str {
        &self.id
    }

    fn text(&self) -> &str {
        &self.text
    }
}
