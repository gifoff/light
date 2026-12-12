//! Ошибки разбора и применения CSS.

/// Ошибка разбора или применения CSS.
///
/// Позиция (`line`, `column`) указывает на место в исходном CSS, где обнаружена
/// ошибка (1-based).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{line}:{column}: {message}")]
pub struct CssError {
    /// Текст ошибки.
    pub message: String,
    /// Строка в исходном CSS (1-based).
    pub line: u32,
    /// Столбец в исходном CSS (1-based).
    pub column: u32,
}

impl CssError {
    /// Создаёт ошибку с указанием строки и столбца.
    pub fn new(message: impl Into<String>, line: u32, column: u32) -> Self {
        Self {
            message: message.into(),
            line,
            column,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::CssError;

    #[test]
    fn error_display() {
        let err = CssError::new("неизвестное свойство", 3, 5);
        assert_eq!(err.to_string(), "3:5: неизвестное свойство");
        assert_eq!(err.message, "неизвестное свойство");
        assert_eq!(err.line, 3);
        assert_eq!(err.column, 5);
    }
}
