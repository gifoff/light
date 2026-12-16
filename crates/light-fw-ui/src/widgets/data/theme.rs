//! Палитра виджетов данных (`<table>` / `<list>`) — 0.23.0.
//!
//! Внутренняя (`pub(crate)`): цвета и размеры, общие для рендеринга таблицы
//! и списка. Константы `#[cfg]`-защитуются по фичам: таблица использует
//! полный набор, список — только общие (иначе `dead_code` при одиночном
//! включении фичи).
//!
//! Ограничения `Style` (задокументировано, не чинится): нет
//! `font-weight` / `border-radius` / border по отдельным сторонам / `gap` /
//! `:hover`; CSS-классы не применяются к программно собранному поддереву.

/// Цвет рамки (корень таблицы и списка).
pub(crate) const BORDER: u32 = 0xE2E8F0FF;
/// Фон корня таблицы и списка.
pub(crate) const ROW_BG: u32 = 0xFFFFFFFF;
/// Фон альтернативной строки (зебра).
pub(crate) const ROW_ALT_BG: u32 = 0xF8FAFCFF;
/// Цвет приглушённого текста (клетки таблицы, элементы списка, пустое
/// состояние).
pub(crate) const TEXT_MUTED: u32 = 0x64748BFF;
/// Размер шрифта (клетки таблицы, элементы списка).
pub(crate) const FONT_SIZE: f32 = 13.0;

#[cfg(feature = "widget-table")]
/// Фон заголовочной строки.
pub(crate) const HEADER_BG: u32 = 0xF1F5F9FF;

#[cfg(feature = "widget-table")]
/// Цвет текста заголовочных клеток.
pub(crate) const TEXT: u32 = 0x0F172AFF;

#[cfg(feature = "widget-table")]
/// Фон футера (строка пагинации).
pub(crate) const FOOTER_BG: u32 = 0xF8FAFCFF;

#[cfg(feature = "widget-table")]
/// Высота заголовочной строки (px).
pub(crate) const HEADER_HEIGHT: f32 = 36.0;

#[cfg(feature = "widget-table")]
/// Отступ клетки (px).
pub(crate) const CELL_PAD: f32 = 8.0;
