//! ТЗ 0.25.0 S2.3: чистая валидация `SELECT <key> <value>` для `<select>`.
//!
//! Отделена от UI-обработчика, чтобы проверяться unit-тестами на `VElement`
//! без winit. Применение значения (`dispatch_checked(key, TextChange(value))`)
//! делает `window/devtools.rs`.

/// Причина отказа `SELECT` (сообщения совпадают с ответом провода).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectError {
    /// Узел с ключом не найден или не является `<select>`.
    NotASelect,
    /// Значение отсутствует среди `options` узла.
    OptionNotFound,
    /// `<select disabled>`.
    Disabled,
}

impl SelectError {
    /// Ответ провода (`error: ...`, как у остальных ошибок команд).
    pub fn wire_message(self) -> &'static str {
        match self {
            Self::NotASelect => "error: not a select",
            Self::OptionNotFound => "error: option not found",
            Self::Disabled => "error: select disabled",
        }
    }
}

/// Проверяет, что узел `key` — включённый `<select>`, содержащий опцию
/// `value`. Значение может быть уже выбрано — проверка всё равно `Ok(())`.
#[cfg(feature = "elements-select")]
pub fn validate_select(
    tree: &light_vdom::VElement,
    key: &str,
    value: &str,
) -> Result<(), SelectError> {
    use light_vdom::NodeKind;
    let Some(el) = tree.get(key) else {
        return Err(SelectError::NotASelect);
    };
    let NodeKind::Select {
        options, disabled, ..
    } = &el.kind
    else {
        return Err(SelectError::NotASelect);
    };
    if *disabled {
        return Err(SelectError::Disabled);
    }
    if options.iter().any(|option| option.value == value) {
        Ok(())
    } else {
        Err(SelectError::OptionNotFound)
    }
}

/// Без фичи `elements-select` команда `SELECT` не поддерживается.
#[cfg(not(feature = "elements-select"))]
pub fn validate_select(
    _tree: &light_vdom::VElement,
    _key: &str,
    _value: &str,
) -> Result<(), SelectError> {
    Err(SelectError::NotASelect)
}

#[cfg(all(test, feature = "elements-select"))]
mod tests {
    use super::*;
    use light_vdom::vdom::SelectOption;
    use light_vdom::{NodeKind, VElement};

    fn tree(disabled: bool) -> VElement {
        let select = VElement::leaf(
            "sel",
            NodeKind::Select {
                value: "a".to_owned(),
                options: vec![
                    SelectOption {
                        label: "Альфа".to_owned(),
                        value: "a".to_owned(),
                    },
                    SelectOption {
                        label: "Бета".to_owned(),
                        value: "with space".to_owned(),
                    },
                ],
                disabled,
            },
        )
        .with_tag("select");
        let label = VElement::leaf(
            "btn",
            NodeKind::Text {
                content: "not select".to_owned(),
            },
        );
        VElement::container("0", NodeKind::Window, vec![select, label])
    }

    /// Значение есть в options → Ok; уже выбранное значение тоже Ok.
    #[test]
    fn validate_select_accepts_existing_option() {
        let t = tree(false);
        assert_eq!(validate_select(&t, "sel", "a"), Ok(()));
        assert_eq!(validate_select(&t, "sel", "with space"), Ok(()));
    }

    /// Не `<select>` / неизвестный ключ → `NotASelect`; нет опции →
    /// `OptionNotFound`; disabled → `Disabled`.
    #[test]
    fn validate_select_rejects() {
        let t = tree(false);
        assert_eq!(
            validate_select(&t, "missing", "a"),
            Err(SelectError::NotASelect)
        );
        assert_eq!(
            validate_select(&t, "btn", "a"),
            Err(SelectError::NotASelect)
        );
        assert_eq!(validate_select(&t, "0", "a"), Err(SelectError::NotASelect));
        assert_eq!(
            validate_select(&t, "sel", "nope"),
            Err(SelectError::OptionNotFound)
        );
        assert_eq!(
            validate_select(&tree(true), "sel", "a"),
            Err(SelectError::Disabled)
        );
        assert_eq!(
            SelectError::NotASelect.wire_message(),
            "error: not a select"
        );
        assert_eq!(
            SelectError::OptionNotFound.wire_message(),
            "error: option not found"
        );
        assert_eq!(
            SelectError::Disabled.wire_message(),
            "error: select disabled"
        );
    }
}
