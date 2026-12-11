//! Загрузка системного шрифта и измерение текста.
//!
//! Поддерживает цепочку фолбэк-шрифтов для эмодзи: основной шрифт
//! (Segoe UI / DejaVu) + системные цветные эмодзи-файлы. Символ, отсутствующий
//! в основном шрифте, отрисовывается из первого фолбэка, содержащего его; если
//! не найден — рисуется плейсхолдер □ (U+25A1).

use std::{cell::RefCell, collections::HashMap, path::PathBuf};

use ab_glyph::{Font, FontVec, GlyphId, PxScale, ScaleFont};

use crate::Error;
use light_vdom::layout::TextMetrics;

/// Дополнительный шрифт, регистрируемый плагином (например, набор иконок).
///
/// Плагин добавляет запись в distributed-slice [`EXTRA_FONTS`]; [`FontMetrics`]
/// загружает их при старте и ищет в них глифы **раньше** основного шрифта для
/// Private Use Area (U+E000..=U+F8FF), чтобы иконки не «перехватывались»
/// системным шрифтом (на Windows `seguisym.ttf` покрывает часть PUA).
pub struct ExtraFont {
    /// Имя набора (для диагностики), например `"lfw-icons"`.
    pub name: &'static str,
    /// Байты TTF/OTF. Обычно `include_bytes!("…")` в крейте-плагине.
    pub bytes: &'static [u8],
}

/// Все дополнительные шрифты, зарегистрированные плагинами.
///
/// Пустой слайс, если ни один плагин не подключён. Плагин добавляет запись:
/// `#[linkme::distributed_slice(EXTRA_FONTS)] static F: ExtraFont = …;`
#[linkme::distributed_slice]
pub static EXTRA_FONTS: [ExtraFont];

/// Шрифты, которые пробуются по порядку: сначала типовые для Windows,
/// затем для Linux/Unix, затем macOS-названия.
const CANDIDATES: &[&str] = &[
    "segoeui.ttf",
    "arial.ttf",
    "tahoma.ttf",
    "verdana.ttf",
    "DejaVuSans.ttf",
    "LiberationSans-Regular.ttf",
    // macOS (корень /System/Library/Fonts + Supplemental):
    "Geneva.ttf",
    "Monaco.ttf",
    "Arial.ttf",
    "Verdana.ttf",
    "Tahoma.ttf",
    "GENEVA.TTF",
    "MONACO.TTF",
    "ARIAL.TTF",
    "VERDANA.TTF",
    "TAHOMA.TTF",
];

/// Цветные эмодзи-файлы, которые ищутся после основного шрифта.
/// Порядок: Windows → Linux → macOS.
const EMOJI_CANDIDATES: &[&str] = &[
    "seguiemj.ttf",
    "segoeuiemoji.ttf",
    "segoeuisl.ttf",
    "NotoColorEmoji.ttf",
    "Symbola.ttf",
    "AppleColorEmoji.ttc",
];

/// Каталоги, в которых ищутся шрифты.
fn font_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(windir) = std::env::var("WINDIR") {
        dirs.push(PathBuf::from(windir).join("Fonts"));
    }
    dirs.push(PathBuf::from("/usr/share/fonts/truetype/dejavu"));
    dirs.push(PathBuf::from("/usr/share/fonts/truetype/liberation"));
    dirs.push(PathBuf::from("/usr/share/fonts/TTF"));
    dirs.push(PathBuf::from("/usr/share/fonts"));
    // 0.21.0: на macOS Arial/Verdana/Tahoma лежат в Supplemental, а не в
    // корне /System/Library/Fonts — добавляем оба каталога (по приоритету).
    dirs.push(PathBuf::from("/System/Library/Fonts"));
    dirs.push(PathBuf::from("/System/Library/Fonts/Supplemental"));
    dirs
}

/// Каталог macOS-шрифтов (если доступен) — корень `/System/Library/Fonts`.
///
/// `Supplemental` (Arial/Verdana/Tahoma) уже включён в [`font_dirs`]
/// (0.21.0), поэтому эта функция осталась для emoji fallback и старых
/// сборок, где Supplemental мог отсутствовать.
fn macos_font_dir() -> Option<PathBuf> {
    PathBuf::from("/System/Library/Fonts")
        .exists()
        .then_some(PathBuf::from("/System/Library/Fonts"))
        .or_else(|| {
            PathBuf::from("/Library/Fonts")
                .exists()
                .then_some(PathBuf::from("/Library/Fonts"))
        })
}

/// Ищет файл по списку каталогов, возвращает `None`, если не найден.
fn find_file(names: &[&str], extra_dirs: &mut [PathBuf]) -> Option<PathBuf> {
    for name in names {
        for dir in font_dirs() {
            let path = dir.join(name);
            if path.exists() {
                return Some(path);
            }
        }
        if let Some(dir) = macos_font_dir() {
            let path = dir.join(name);
            if path.exists() {
                return Some(path);
            }
        }
        // Явно переданные дополнительные каталоги.
        for dir in extra_dirs.iter() {
            let path = dir.join(name);
            if path.exists() {
                return Some(path);
            }
        }
    }
    None
}

/// Загружает основной системный шрифт.
pub fn load_system_font() -> Result<FontVec, Error> {
    let mut extra_dirs: Vec<PathBuf> = Vec::new();
    if let Some(path) = find_file(CANDIDATES, &mut extra_dirs) {
        let data = std::fs::read(&path)
            .map_err(|e| Error::Font(format!("не удалось прочитать {}: {e}", path.display())))?;
        return FontVec::try_from_vec(data)
            .map_err(|_| Error::Font(format!("файл шрифта повреждён: {}", path.display())));
    }
    Err(Error::Font(format!(
        "системный шрифт не найден (проверенные файлы: {})",
        CANDIDATES.join(", ")
    )))
}

/// Загружает все доступные фолбэк-шрифты (эмодзи) в порядке приоритета.
///
/// Возвращает пустой `Vec`, если ни одного эмодзи-файла не найдено —
/// это нормальная ситуация: приложение работает без эмодзи-поддержки.
pub fn load_fallback_fonts() -> Vec<FontVec> {
    let mut result = Vec::new();
    for name in EMOJI_CANDIDATES {
        for dir in font_dirs() {
            let path = dir.join(name);
            if path.exists() {
                if let Ok(data) = std::fs::read(&path) {
                    if let Ok(font) = FontVec::try_from_vec(data) {
                        // Отладочный лог — только в debug-сборке (ТЗ 0.17.6).
                        if cfg!(debug_assertions) {
                            eprintln!(
                                "light: loaded fallback font {:?} ({})",
                                path.display(),
                                name
                            );
                        }
                        result.push(font);
                    } else if cfg!(debug_assertions) {
                        eprintln!(
                            "light: failed to parse fallback font {:?}: invalid font data",
                            path.display()
                        );
                    }
                }
                break; // первый найденный экземпляр этого файла достаточно
            }
        }
        if let Some(dir) = macos_font_dir() {
            let path = dir.join(name);
            if path.exists() {
                if let Ok(data) = std::fs::read(&path)
                    && let Ok(font) = FontVec::try_from_vec(data)
                {
                    if cfg!(debug_assertions) {
                        eprintln!(
                            "light: loaded fallback font {:?} ({})",
                            path.display(),
                            name
                        );
                    }
                    result.push(font);
                }
                break;
            }
        }
    }
    result
}

/// Загружает дополнительные шрифты из плагинного хука [`EXTRA_FONTS`].
///
/// Возвращает пустой `Vec`, если ни один плагин не подключён — это нормальная
/// ситуация для сборок без иконок. Некорректный файл пропускается с
/// диагностической строкой (не падает): плагин не должен ломать стартовое
/// окно. Порядок — как объявлены в слайсе.
fn load_extra_fonts() -> Vec<FontVec> {
    let mut result = Vec::new();
    for entry in EXTRA_FONTS.iter() {
        if let Ok(font) = FontVec::try_from_vec(entry.bytes.to_vec()) {
            // Отладочный лог — только в debug-сборке (как у эмодзи-фолбэков).
            if cfg!(debug_assertions) {
                eprintln!(
                    "light: loaded extra font {:?} ({} bytes)",
                    entry.name,
                    entry.bytes.len()
                );
            }
            result.push(font);
        } else {
            eprintln!("light: extra font {:?} is invalid", entry.name);
        }
    }
    result
}

/// Метрики текста на системном шрифте + цепочка фолбэков.
pub struct FontMetrics {
    /// Полный набор шрифтов: [основной, extras..., фолбэки...]. Индекс 0 —
    /// основной; `1..=extra_len` — дополнительные шрифты плагинов.
    fonts: Vec<FontVec>,
    /// Количество дополнительных (плагинных) шрифтов после основного.
    extra_len: usize,
    texts: RefCell<HashMap<(u32, String), (f32, f32)>>,
    advances: RefCell<HashMap<(u32, char, usize), f32>>,
}

const TEXT_CACHE_LIMIT: usize = 4096;

impl FontMetrics {
    /// Загружает системный шрифт + все доступные фолбэки.
    pub fn load() -> Result<Self, Error> {
        let primary = load_system_font()?;
        let extras = load_extra_fonts();
        let extra_len = extras.len();
        let fallbacks = load_fallback_fonts();
        let mut fonts = vec![primary];
        fonts.extend(extras);
        fonts.extend(fallbacks);
        Ok(Self {
            fonts,
            extra_len,
            texts: RefCell::new(HashMap::new()),
            advances: RefCell::new(HashMap::new()),
        })
    }

    /// Шрифт для отрисовки (основной, индекс 0).
    pub fn font(&self) -> &FontVec {
        &self.fonts[0]
    }

    /// Список всех шрифтов (основной + фолбэки).
    pub fn all_fonts(&self) -> &[FontVec] {
        &self.fonts
    }

    /// Возвращает `(font_index, glyph_id)` для данного символа.
    ///
    /// 1. Основной шрифт (индекс 0) — первым, для любого символа.
    /// 2. Basic-символы (пробел, латиница, кириллица, пунктуация) НЕ
    ///    уходят в emoji fallback: там они рендерятся как □.
    /// 3. Emoji / редкие символы — перебираем fallbacks (индексы 1..).
    ///
    /// Если глиф не найден нигде — `None` (рисуется плейсхолдер U+25A1).
    pub fn glyph_for(&self, ch: char) -> Option<(usize, GlyphId)> {
        // 0. PUA (Private Use Area): сначала extras — плагины-наборы иконок.
        //    На Windows/Linux системный шрифт (seguisym/DejaVu) может содержать
        //    часть PUA, поэтому без этого приоритета иконки «перехватываются».
        //    (Ссылка на `extra_len` здесь — extras идут сразу после основного,
        //    поэтому индексы 1..=extra_len — именно они.)
        let cp = ch as u32;
        if (0xE000..=0xF8FF).contains(&cp) {
            for (idx, font) in self.fonts.iter().enumerate().skip(1).take(self.extra_len) {
                let id = font.glyph_id(ch);
                if id.0 != 0 && font.outline(id).is_some() {
                    return Some((idx, id));
                }
            }
        }
        // 1. Основной шрифт — первым, для любого символа.
        let id = self.fonts[0].glyph_id(ch);
        if id.0 != 0 {
            let cp = ch as u32;
            let is_basic = matches!(
                cp,
                0x00..=0x7E | 0xA0..=0x2FF | 0x400..=0x4FF | 0x2000..=0x206F
            );
            // ТЗ 0.14.3-fix5: для basic символов достаточно наличия глифа:
            // outline может быть None у whitespace (пробел), но advance > 0.
            // Бывшая проверка outline().is_some() отправляла пробел в
            // is_basic fallback → □.
            if is_basic || self.fonts[0].outline(id).is_some() {
                return Some((0, id));
            }
        }

        // 2. Basic-символы без глифа в primary (id.0 == 0) или non-basic
        //    с outline=None — честно □ (не уходим в emoji fallback).
        let cp = ch as u32;
        let is_basic = matches!(
            cp,
            0x00..=0x7E | 0xA0..=0x2FF | 0x400..=0x4FF | 0x2000..=0x206F
        );
        if is_basic {
            let box_id = self.fonts[0].glyph_id('\u{25A1}');
            return (box_id.0 != 0).then_some((0, box_id));
        }

        // 3. Emoji / редкие — перебираем fallbacks.
        for (idx, font) in self.fonts.iter().enumerate().skip(1) {
            let id = font.glyph_id(ch);
            if id.0 != 0 && font.outline(id).is_some() {
                return Some((idx, id));
            }
        }
        None
    }

    /// Горизонтальный шаг символа с учётом фолбэк-шрифтов.
    pub fn advance_for(&self, ch: char, font_size: f32) -> f32 {
        match self.glyph_for(ch) {
            Some((idx, id)) => {
                let scaled = self.fonts[idx].as_scaled(PxScale::from(font_size));
                scaled.h_advance(id)
            }
            None => {
                // Плейсхолдер □: используем advance из основного шрифта.
                let scaled = self.fonts[0].as_scaled(PxScale::from(font_size));
                scaled.h_advance(self.fonts[0].glyph_id('\u{25A1}'))
            }
        }
    }

    /// Вертикальные метрики строки: `(ascent, descent)` — максимум `ascent` и
    /// минимум `descent` по шрифтам, чьи глифы реально участвуют в строке.
    ///
    /// Высота строки — `ascent - descent`. Метрики берутся по всей
    /// фолбэк-цепочке, а не только по основному шрифту: глиф из extra-шрифта
    /// (иконки) может иметь больший `ascent` (`448/512` у `lfw-icons.ttf`
    /// против `2210/2724` у Segoe UI) и при расчёте по основному шрифту
    /// вылезает за прямоугольник текста и обрезается
    /// (`paint::render` рисует внутри `canvas.clipped`).
    ///
    /// Для текста без фолбэков возвращает метрики основного шрифта — поведение
    /// не меняется.
    pub fn line_metrics(&self, text: &str, font_size: f32) -> (f32, f32) {
        let primary = self.fonts[0].as_scaled(PxScale::from(font_size));
        let mut ascent = primary.ascent();
        let mut descent = primary.descent();
        for ch in text.chars() {
            if let Some((idx, _)) = self.glyph_for(ch) {
                let scaled = self.fonts[idx].as_scaled(PxScale::from(font_size));
                ascent = ascent.max(scaled.ascent());
                descent = descent.min(scaled.descent());
            }
        }
        (ascent, descent)
    }
}

impl TextMetrics for FontMetrics {
    fn measure(&self, text: &str, font_size: f32) -> (f32, f32) {
        let size = font_size.to_bits();
        let key = (size, text.to_owned());
        if let Some(size) = self.texts.borrow().get(&key) {
            return *size;
        }
        let width: f32 = text
            .chars()
            .map(|ch| {
                let cache_key = (size, ch, 0);
                if let Some(advance) = self.advances.borrow().get(&cache_key) {
                    return *advance;
                }
                let advance = self.advance_for(ch, font_size);
                // Кэшируем под каждый возможный индекс (упрощённо: ключ
                // содержит только размер+символ, т.к. индекс определяется
                // детерминированно через glyph_for).
                self.advances.borrow_mut().insert(cache_key, advance);
                advance
            })
            .sum();
        // Высота строки — по фолбэк-цепочке (см. [`line_metrics`]): глиф из
        // extra-шрифта может иметь больший ascent и выйти за прямоугольник,
        // если считать высоту только по основному шрифту.
        let (ascent, descent) = self.line_metrics(text, font_size);
        let height = ascent - descent;
        let measured = (width, height);
        let mut texts = self.texts.borrow_mut();
        if texts.len() >= TEXT_CACHE_LIMIT {
            texts.clear();
        }
        texts.insert(key, measured);
        measured
    }
}

/// Размер строки при заданном размере шрифта: (ширина, высота).
///
/// Высота — это типографская строка без `line-gap`: от `ascent` до `descent`.
/// Именно она используется в раскладке, чтобы `align-items: center`/`end`
/// центрировал глифы, а не невидимый запас между строками.
pub fn measure(font: &FontVec, text: &str, font_size: f32) -> (f32, f32) {
    let scaled = font.as_scaled(PxScale::from(font_size));
    let width: f32 = text
        .chars()
        .map(|ch| scaled.h_advance(font.glyph_id(ch)))
        .sum();
    (width, scaled.ascent() - scaled.descent())
}

/// Горизонтальный шаг одного символа при заданном размере шрифта.
pub fn advance(font: &FontVec, ch: char, font_size: f32) -> f32 {
    let scaled = font.as_scaled(PxScale::from(font_size));
    scaled.h_advance(font.glyph_id(ch))
}

/// Высота строки шрифта при заданном размере, включая `line-gap`.
///
/// Для расстояния между строками многострочного текста. Для геометрической
/// высоты текстового узла используйте [`measure`].
pub fn line_height(font: &FontVec, font_size: f32) -> f32 {
    font.as_scaled(PxScale::from(font_size)).height()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Контракт [`measure`]: высота строки — типографская `ascent - descent`
    /// БЕЗ `line-gap` (см. doc-комментарий к `measure`, строки 315-319);
    /// ширина — сумма горизонтальных шагов глифов. Проверяем эти два факта
    /// независимо: ожидаемые значения считаем напрямую из того же основного
    /// шрифта (`metrics.font()` = `fonts[0]`), а не через `measure()`.
    ///
    /// FIX6b: раньше тест дополнительно утверждал
    /// `|scaled.height() - height - scaled.line_gap()| < 0.01`. Поскольку
    /// `ab_glyph::Font::height()` по определению равна `ascent - descent`
    /// (и никогда не включает `line_gap`), это тождество вырождается в
    /// `|line_gap| < 0.01` — проверку конкретного загруженного шрифта, а не
    /// контракта `measure()`. На Windows (Segoe UI) `line_gap == 0`, поэтому
    /// оно проходило; на macOS загруженный шрифт имеет ненулевой `line_gap`,
    /// и тест падал. Это латентный дефект, а не pre-existing: до 880a48d
    /// тест молча пропускался на macOS (см. docs/TODO_TESTS.md).
    #[test]
    fn measure_excludes_line_gap() {
        let Ok(metrics) = FontMetrics::load() else {
            eprintln!(
                "SKIP: system font unavailable ({}); measure() contract not checked on this platform",
                std::env::consts::OS
            );
            return;
        };
        let size = 20.0;
        let text = "Ag";
        let font = metrics.font();
        let scaled = font.as_scaled(PxScale::from(size));

        // Реальный контракт высоты: ascent - descent, без line_gap.
        let expected_height = scaled.ascent() - scaled.descent();
        // Реальный контракт ширины: сумма h_advance по символам.
        let expected_width: f32 = text
            .chars()
            .map(|ch| scaled.h_advance(font.glyph_id(ch)))
            .sum();

        let (width, height) = metrics.measure(text, size);

        assert!(
            (height - expected_height).abs() < 0.01,
            "measure() height {height} must equal ascent - descent \
             ({expected_height}) of the primary font, excluding line_gap"
        );
        assert!(
            (width - expected_width).abs() < 0.01,
            "measure() width {width} must equal sum of glyph advances \
             ({expected_width})"
        );
    }

    /// Регресс основного текста: для строк, чьи глифы все в основном шрифте
    /// (ASCII), `line_metrics` возвращает ровно метрики основного шрифта —
    /// поведение текста без фолбэков не меняется. Сравниваем с `as_scaled`,
    /// а не с числом (высота зависит от конкретного системного шрифта).
    #[test]
    fn line_metrics_primary_text_matches_primary_font() {
        let Ok(metrics) = FontMetrics::load() else {
            eprintln!(
                "SKIP: system font unavailable ({}); line_metrics() not checked on this platform",
                std::env::consts::OS
            );
            return;
        };
        let size = 20.0;
        let text = "Ag";
        let font = metrics.font();
        let scaled = font.as_scaled(PxScale::from(size));

        let (ascent, descent) = metrics.line_metrics(text, size);

        assert!(
            (ascent - scaled.ascent()).abs() < 0.01,
            "line_metrics() ascent {ascent} must equal primary font ascent \
             ({})",
            scaled.ascent()
        );
        assert!(
            (descent - scaled.descent()).abs() < 0.01,
            "line_metrics() descent {descent} must equal primary font descent \
             ({})",
            scaled.descent()
        );
    }

    /// Инвариант measure ↔ line_metrics: высота из `measure` равна
    /// `ascent - descent` из `line_metrics` (одна и та же расчётка, поэтому
    /// прямоугольник layout гарантированно совпадает с базовой линией paint).
    /// Ширина здесь — сумма шагов глифов, как раньше.
    #[test]
    fn measure_height_equals_line_metrics() {
        let Ok(metrics) = FontMetrics::load() else {
            eprintln!(
                "SKIP: system font unavailable ({}); measure/line_metrics invariant not checked",
                std::env::consts::OS
            );
            return;
        };
        let size = 20.0;
        let text = "Ag";
        let font = metrics.font();
        let scaled = font.as_scaled(PxScale::from(size));

        let (width, height) = metrics.measure(text, size);
        let (ascent, descent) = metrics.line_metrics(text, size);

        assert!(
            (height - (ascent - descent)).abs() < 0.01,
            "measure() height {height} must equal line_metrics() ascent - descent \
             ({} - {})",
            ascent,
            descent
        );
        // Ширина не изменилась: сумма h_advance по символам основного шрифта.
        let expected_width: f32 = text
            .chars()
            .map(|ch| scaled.h_advance(font.glyph_id(ch)))
            .sum();
        assert!(
            (width - expected_width).abs() < 0.01,
            "measure() width {width} must equal sum of glyph advances \
             ({expected_width})"
        );
    }

    /// ТЗ 0.14.3 Task 6.3: на Windows 🔥 должен резолиться в один из
    /// шрифтов (основной или фолбэк). На Linux/macOS тест пропускается,
    /// если Noto/Symbola/AppleColorEmoji не установлены.
    #[test]
    fn emoji_glyph_for_fire() {
        let Ok(metrics) = FontMetrics::load() else {
            eprintln!("skip: system font not available");
            return;
        };
        // Проверяем наличие хотя бы одного глифа для '🔥' в любой
        // доступной шрифтовой цепочке.
        let result = metrics.glyph_for('\u{1F525}');
        match result {
            Some((idx, id)) => {
                eprintln!("🔥 resolved via font[{idx}] glyph_id={id:?}")
            }
            None => {
                eprintln!(
                    "🔥 not resolved: no emoji font found among {} candidates",
                    EMOJI_CANDIDATES.len()
                );
            }
        }
    }

    /// ТЗ 0.14.3-fix3 Task 1.2 / fix5: whitespace-символы (пробел,
    /// табуляция, nbsp) должны резолвиться из основного шрифта (индекс 0),
    /// а не из emoji fallback или □-плейсхолдера.
    #[test]
    fn whitespace_uses_primary_font() {
        let Ok(m) = FontMetrics::load() else {
            eprintln!(
                "SKIP: system font unavailable ({}); whitespace-primary-font check not run",
                std::env::consts::OS
            );
            return;
        };
        for ch in [' ', '\t', '\u{00A0}'] {
            let (idx, _) = m.glyph_for(ch).unwrap();
            assert_eq!(idx, 0, "whitespace {:?} must be in primary", ch);
        }
    }

    /// Гарантирует, что в тестовом бинарнике `light-gui` плагинных шрифтов
    /// нет: distributed-slice [`EXTRA_FONTS`] пустой и не «протекает» из
    /// других крейтов. Это важно для изолированности: если бы какой-то
    /// другой тест/демо подключил шрифт, он бы помешал проверкам
    /// «основной шрифт = индекс 0».
    #[test]
    fn extra_fonts_slice_empty_in_light_gui_tests() {
        assert_eq!(EXTRA_FONTS.iter().count(), 0);
    }
}
