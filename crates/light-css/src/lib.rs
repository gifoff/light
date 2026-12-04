//! Разбор CSS-подмножества Light.
//!
//! Поддерживаемый синтаксис:
//! * правила `selector { declaration; ... }` в произвольном порядке;
//! * списки селекторов через запятую (`a, b { ... }`);
//! * сложные селекторы: составные части, связанные комбинаторами
//!   потомка (пробел) и детей (`>`);
//! * составные селекторы: тег, универсальный (`*`), классы (`.a`),
//!   идентификаторы (`#b`);
//! * 38 свойств с валидацией значений (px/%/auto, числа, hex-цвета,
//!   ключевые слова); `!important`;
//! * комментарии `/* ... */` в любом месте;
//! * специфичность селекторов `(ids, classes, types)`.
//!
//! Не поддерживаются (с ошибкой): `display`, `flex-direction`, `gap`,
//! `opacity`, `border-radius`, `box-shadow`, `transition`, `visibility`,
//! at-правила, псевдоклассы, атрибутные селекторы, комбинаторы `+` и `~`,
//! named-цвета и `rgb()`/`hsl()`.
//!
//! Пример:
//! ```rust
//! use light_css::{parse, StylePatch};
//!
//! let sheet = parse("div.card { width: 100px; color: #fff; }").unwrap();
//! assert_eq!(sheet.rules.len(), 1);
//!
//! let mut patch = StylePatch::default();
//! for decl in &sheet.rules[0].declarations {
//!     patch.apply(decl).unwrap();
//! }
//! assert_eq!(patch.width, Some(light_css::Length::Px(100.0)));
//! ```

#![deny(missing_docs)]
#![forbid(unsafe_code)]

/// Базовые типы данных CSS (stylesheet, правила, селекторы, декларации).
pub mod ast;
/// Матчинг селекторов и каскад.
pub mod cascade;
/// Ошибки разбора и применения CSS.
pub mod error;
/// Парсер stylesheet.
pub mod parser;
/// `StylePatch` — плоское подмножество `Style` для применения CSS.
pub mod patch;
/// Вспомогательные функции записи значений в `StylePatch`.
mod patch_helpers;
/// Карта имён свойств и разбор значений.
pub mod property;
/// Разбор селекторов.
mod selector;
/// Токенизатор CSS.
pub mod tokenizer;

pub use ast::*;
pub use cascade::{ElementView, MatchedDeclaration, cascade, cascade_patch};
pub use error::CssError;
pub use parser::{ParseOutcome, parse, parse_recover};
pub use patch::StylePatch;
