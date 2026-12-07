//! # Light Icons (0.22.0)
//!
//! Кастомный элемент `<icon>`:
//!
//! ```html
//! <icon name="user" size="24" color="#2563EB" />
//! ```
//!
//! * `name` — имя иконки из набора (1001 шт.; таблица — `assets/icons.tsv`).
//!   Неизвестное имя → плейсхолдер `□` и предупреждение в debug.
//! * `size` — размер шрифта в px (по умолчанию наследуется от контейнера).
//! * `color` — `#RGB`/`#RGBA`/`#RRGGBB`/`#RRGGBBAA`/`0xRRGGBB[AA]`.
//!
//! ## Подключение
//!
//! ```toml
//! [dependencies]
//! light-fw-icons = "0.22"
//!
//! [package.metadata.light.provides]
//! elements = ["icon"]
//! ```
//!
//! ```rust,ignore
//! use light_fw_icons as _; // linkme: иначе фабрика не зарегистрируется
//! ```
//!
//! Шрифт подключается через generic-хук `light_gui::window::font::EXTRA_FONTS`;
//! ядро про иконки ничего не знает.
#![deny(missing_docs)]

use std::collections::HashSet;
use std::sync::{LazyLock, Mutex};

use light_fw_core::plugins::{CustomElement, CustomElementFactory, REGISTERED_COMPONENTS};
use light_fw_core::vdom::{NodeKind, VElement, parse_color};
use light_gui::window::font::{EXTRA_FONTS, ExtraFont};

pub mod table;

pub use table::{COUNT, lookup, names};

/// Тег кастомного элемента.
pub const TAG: &str = "icon";

/// Имя набора в [`EXTRA_FONTS`].
pub const FONT_NAME: &str = "lfw-icons";

/// Плейсхолдер для неизвестного имени (U+25A1).
const PLACEHOLDER: char = '\u{25A1}';

/// Шрифт набора иконок в generic-хуке [`EXTRA_FONTS`].
#[linkme::distributed_slice(EXTRA_FONTS)]
static ICONS_FONT: ExtraFont = ExtraFont {
    name: FONT_NAME,
    bytes: include_bytes!("../assets/lfw-icons.ttf"),
};

/// Кастомный элемент `<icon>`.
pub struct Icon;

impl CustomElement for Icon {
    fn tag(&self) -> &'static str {
        TAG
    }

    fn render(&self, attrs: &[(&'static str, String)], _children: &[VElement]) -> VElement {
        // `name` — имя иконки. Отсутствует или пустое → предупреждение и
        // плейсхолдер (не паника).
        let name = attrs
            .iter()
            .find(|(n, _)| *n == "name")
            .map(|(_, v)| v.trim())
            .unwrap_or("");

        let ch = if name.is_empty() {
            warn_name(name);
            PLACEHOLDER
        } else if let Some(glyph) = lookup(name) {
            glyph
        } else {
            warn_name(name);
            PLACEHOLDER
        };

        // Лист с глифом: финализация (`finish_custom_render`) обернёт его в
        // `Column` и перекрасит в `Custom("icon")` — одинаково в dev и release.
        let mut root = VElement::leaf(
            "icon",
            NodeKind::Text {
                content: ch.to_string(),
            },
        );

        // `size`: валидное число > 0 → размер; иначе — наследуем от родителя
        // (желаемое поведение: не форсим 16).
        if let Some((_, v)) = attrs.iter().find(|(n, _)| *n == "size")
            && let Ok(px) = v.trim().parse::<f32>()
            && px > 0.0
        {
            root.style.font_size = Some(px);
        }

        // `color`: парсим и ставим. Невалидный цвет — `parse_color` сам
        // `debug_assert`-ит (не глушим); в release вернёт `None` и цвет не
        // применится.
        if let Some((_, v)) = attrs.iter().find(|(n, _)| *n == "color")
            && let Some(c) = parse_color(v.trim())
        {
            root.style.font_color = Some(c);
        }

        root
    }
}

/// Фабрика `<icon>`: регистрируется в `REGISTERED_COMPONENTS` через linkme.
#[linkme::distributed_slice(REGISTERED_COMPONENTS)]
static ICON_FACTORY: CustomElementFactory = CustomElementFactory {
    tag: TAG,
    core_version_req: "^0.21", // TODO(release): "^0.22"
    crate_name: env!("CARGO_PKG_NAME"),
    provides: &[TAG],
    factory: || Box::new(Icon),
};

/// Подсчёт предупреждений: каждое имя не более одного раза (чтобы не залить
/// stderr). Печатает и в release: молчаливый `□` в релизной сборке — это баг
/// UX, пользователь не поймёт, почему иконка пустая.
static WARNED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

/// Печатает предупреждение об имени иконки (один раз на имя).
fn warn_name(name: &str) {
    let mut guard = WARNED.lock().unwrap_or_else(|guard| guard.into_inner());
    if !guard.insert(name.to_owned()) {
        return;
    }
    if name.is_empty() {
        eprintln!("light: icon: атрибут name обязателен");
    } else {
        eprintln!(
            "light: icon: неизвестное имя \"{}\"; проверьте name ({} имя, docs/guide.md)",
            name, COUNT
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ab_glyph::{Font, ScaleFont};
    use light_gui::window::font::FontMetrics;

    /// Иконный шрифт зарегистрирован ровно один раз в generic-хуке, и PUA-глифы
    /// берутся из extras (индекс 1), а не из системного шрифта.
    #[test]
    fn icons_font_is_registered_and_priority_for_pua() {
        // 1. Ровно одна запись в generic-хуке.
        let fonts: Vec<_> = EXTRA_FONTS.iter().collect();
        assert_eq!(fonts.len(), 1);
        assert_eq!(fonts[0].name, FONT_NAME);
        assert_eq!(fonts[0].bytes.len(), 202_744);
        assert!(ab_glyph::FontVec::try_from_vec(fonts[0].bytes.to_vec()).is_ok());

        // 2. PUA-иконка берётся из extras (индекс 1), а не из системного шрифта.
        let Ok(metrics) = FontMetrics::load() else {
            eprintln!("SKIP: системный шрифт недоступен");
            return;
        };
        assert_eq!(
            metrics.glyph_for('\u{f007}').map(|(i, _)| i),
            Some(1),
            "user → extras"
        );
        assert!(metrics.advance_for('\u{f007}', 24.0) > 0.0);

        // 3. Обычный текст остаётся в основном шрифте.
        assert_eq!(metrics.glyph_for('A').map(|(i, _)| i), Some(0));
    }

    /// PHASE4-02: метрики строки с иконным глифом должны вмещать весь глиф:
    /// `ascent` >= ascent шрифта иконок (24.5 px при size=28), иначе paint
    /// (clipped по прямоугольнику текста) обрежет верх глифа на ~1.8 px.
    #[test]
    fn icon_line_metrics_fit_glyph() {
        // Как в существующем тесте крейта: без системного шрифта — SKIP.
        let Ok(m) = FontMetrics::load() else {
            eprintln!("SKIP: системный шрифт недоступен");
            return;
        };
        let (ascent, descent) = m.line_metrics("\u{F007}", 28.0);
        // Глиф user: bbox top 448/512 em → 24.5 px при size=28. Верх строки обязан
        // быть не выше верха глифа — иначе paint обрежет его (canvas.clipped).
        // Descent берётся из основного шрифта (Segoe UI −5.28, DejaVu −5.67, ...),
        // поэтому не хардкодим высоту — проверяем только нижнюю границу.
        assert!((ascent - 24.5).abs() < 0.01, "ascent={ascent}");
        assert!(ascent - descent >= 27.99, "height={}", ascent - descent);

        // Обычный текст: высота не изменилась — `line_metrics` возвращает ровно
        // метрики основного шрифта (сравниваем с `as_scaled`, не с числом).
        let primary = m.font().as_scaled(ab_glyph::PxScale::from(28.0));
        let (a, d) = m.line_metrics("Hello", 28.0);
        assert!(
            (a - primary.ascent()).abs() < 0.01,
            "ascent for plain text {a} must equal primary ascent {}",
            primary.ascent()
        );
        assert!(
            (d - primary.descent()).abs() < 0.01,
            "descent for plain text {d} must equal primary descent {}",
            primary.descent()
        );
    }
}
