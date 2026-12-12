//! Trybuild: `<style>` с неподдерживаемым свойством → ошибка разбора CSS.
//!
//! Свойство `display` не входит в поддерживаемое CSS-подмножество Light,
//! поэтому `#[template]` выдаёт ошибку с именем файла, строкой и столбцом.
//! Путь к шаблону — относительный от корня trybuild-проекта
//! (`target/tests/trybuild/light-fw-macros/`), где `CARGO_MANIFEST_DIR`
//! указывает на этот каталог при компиляции.

use light_fw_core::template;

#[template("../../../../crates/light-core/tests/templates/ui_invalid_css.html")]
struct CssInvalidApp {}

fn main() {}
