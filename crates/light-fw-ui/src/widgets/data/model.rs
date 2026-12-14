//! Модели данных для виджетов таблицы и списка (0.23.0).
//!
//! Конкретные строки/элементы реализуют трейты [`Row`] / [`ListItem`]; виджеты
//! хранят их в эрased-виде (`Box<dyn Row>` / `Box<dyn ListItem>`), поэтому
//! пользователь может передавать собственные структуры.
//!
//! В v1 клетки — только текст (`Vec<String>`), элементы — только текст.

use std::fmt::Debug;

/// Строка таблицы.
///
/// Объектно-безопасный: хранится в виде `Box<dyn Row>`. `clone_row` — копия
/// строки в эрased-виде (нужна для `impl Clone for Box<dyn Row>`).
pub trait Row: Debug + 'static {
    /// Идентификатор строки (используется для ключа VDOM и колбэков).
    fn row_id(&self) -> &str;

    /// Клетки строки (текст).
    fn cells(&self) -> &[String];

    /// Копия строки в эрased-виде.
    fn clone_row(&self) -> Box<dyn Row>;
}

/// `Box<dyn Row>` клонируется через [`Row::clone_row`] (стд. `impl<T: Clone> Clone
/// for Box<T>` к этому типу не применимо — `dyn Row` не `Clone`).
impl Clone for Box<dyn Row> {
    fn clone(&self) -> Box<dyn Row> {
        self.clone_row()
    }
}

/// Элемент списка.
///
/// Объектно-безопасный: хранится в виде `Box<dyn ListItem>`. `clone_item` —
/// копия элемента в эрased-виде (нужна для `impl Clone for Box<dyn ListItem>`).
pub trait ListItem: Debug + 'static {
    /// Идентификатор элемента (используется для ключа VDOM и колбэков).
    fn item_id(&self) -> &str;

    /// Текст элемента.
    fn text(&self) -> &str;

    /// Копия элемента в эрased-виде.
    fn clone_item(&self) -> Box<dyn ListItem>;
}

/// `Box<dyn ListItem>` клонируется через [`ListItem::clone_item`] (стд.
/// `impl<T: Clone> Clone for Box<T>` к этому типу не применимо — `dyn ListItem`
/// не `Clone`).
impl Clone for Box<dyn ListItem> {
    fn clone(&self) -> Box<dyn ListItem> {
        self.clone_item()
    }
}

/// Простая текстовая строка таблицы (удобный конкретный тип для примеров и
/// тестов).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextRow {
    /// Идентификатор строки.
    pub id: String,
    /// Клетки (текст).
    pub cells: Vec<String>,
}

impl TextRow {
    /// Создаёт строку с id и клетками.
    pub fn new(id: impl Into<String>, cells: impl Into<Vec<String>>) -> Self {
        Self {
            id: id.into(),
            cells: cells.into(),
        }
    }
}

impl Row for TextRow {
    fn row_id(&self) -> &str {
        &self.id
    }

    fn cells(&self) -> &[String] {
        &self.cells
    }

    fn clone_row(&self) -> Box<dyn Row> {
        Box::new(TextRow {
            id: self.id.clone(),
            cells: self.cells.clone(),
        })
    }
}

/// Простой текстовый элемент списка (удобный конкретный тип для примеров и
/// тестов).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextItem {
    /// Идентификатор элемента.
    pub id: String,
    /// Текст элемента.
    pub text: String,
}

impl TextItem {
    /// Создаёт элемент с id и текстом.
    pub fn new(id: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
        }
    }
}

impl ListItem for TextItem {
    fn item_id(&self) -> &str {
        &self.id
    }

    fn text(&self) -> &str {
        &self.text
    }

    fn clone_item(&self) -> Box<dyn ListItem> {
        Box::new(TextItem {
            id: self.id.clone(),
            text: self.text.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `Box<dyn Row>` клонируется и сохраняет id/клетки.
    #[test]
    fn box_row_clones_via_clone_row() {
        let row: Box<dyn Row> =
            Box::new(TextRow::new("r1", vec!["a".to_string(), "b".to_string()]));
        let clone = row.clone();
        assert_eq!(clone.row_id(), "r1");
        assert_eq!(clone.cells(), &["a", "b"]);
    }

    /// `Box<dyn ListItem>` клонируется и сохраняет id/текст.
    #[test]
    fn box_item_clones_via_clone_item() {
        let item: Box<dyn ListItem> = Box::new(TextItem::new("i1", "hello".to_string()));
        let clone = item.clone();
        assert_eq!(clone.item_id(), "i1");
        assert_eq!(clone.text(), "hello");
    }
}
