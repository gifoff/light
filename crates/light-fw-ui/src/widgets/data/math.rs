//! Математика виртуального окна: вычисление видимого диапазона строк (или
//! элементов) при виртуальной прокрутке.
//!
//! Модель: содержимое — последовательность строк одинаковой высоты
//! `row_height`. Скроллер отображает «окно» высоты `viewport`. По смещению
//! `offset` вычисляется, какие строки нужно отрисовать (видимые + буфер для
//! защиты от мерцания), а какой высоты должны быть верхний и нижний спейсер,
//! чтобы общая высота содержимого равнялась `total * row_height` и прокрутка
//! работала как у «полного» списка.
//!
//! Виртуализация: отрисовываются только строки из диапазона
//! [`render_start`](VirtualWindow::render_start)..[`render_end`](VirtualWindow::render_end),
//! остальной контент занимает место через спейсеры. Это позволяет работать с
//! десятками тысяч строк, не создавая для них узлы VDOM.

/// Виртуальное окно: знает общее количество элементов, высоту строки,
/// высоту видимой области и размер буфера, и вычисляет, какие строки нужно
/// отрисовать для заданного смещения прокрутки.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VirtualWindow {
    /// Общее количество элементов (строк).
    pub total: usize,
    /// Высота одной строки (пиксели).
    pub row_height: f32,
    /// Высота видимой области скроллера (пиксели).
    pub viewport: f32,
    /// Дополнительное количество строк, отрисовываемых за границами видимой
    /// области (защита от мерцания при прокрутке).
    pub buffer: usize,
}

impl VirtualWindow {
    /// Создаёт виртуальное окно.
    pub fn new(total: usize, row_height: f32, viewport: f32, buffer: usize) -> Self {
        Self {
            total,
            row_height,
            viewport,
            buffer,
        }
    }

    /// Количество строк, помещающихся в видимую область (без учёта буфера).
    ///
    /// При некорректной высоте строки или нулевой видимой области — `0`.
    pub fn visible_count(&self) -> usize {
        if self.row_height <= 0.0 || self.viewport <= 0.0 {
            return 0;
        }
        (self.viewport / self.row_height).ceil() as usize
    }

    /// Индекс первой видимой строки по смещению прокрутки.
    ///
    /// Строка, верхняя граница которой совпадает с верхней границей видимой
    /// области. Значение зажато в `[0, total]`. При пустом списке или
    /// некорректной высоте строки — `0`.
    pub fn first_visible(&self, offset: f32) -> usize {
        if self.total == 0 || self.row_height <= 0.0 {
            return 0;
        }
        let offset = offset.max(0.0);
        ((offset / self.row_height).floor() as usize).min(self.total)
    }

    /// Индекс первой отрисовываемой строки (с учётом буфера сверху).
    ///
    /// Не меньше `0`, не больше [`first_visible`](VirtualWindow::first_visible).
    /// Если видимых строк нет (нулевая высота строки или viewport) — совпадает
    /// с `first_visible` (диапазон отрисовки пуст).
    pub fn render_start(&self, offset: f32) -> usize {
        let first = self.first_visible(offset);
        if self.visible_count() == 0 {
            return first.min(self.total);
        }
        first.saturating_sub(self.buffer).min(self.total)
    }

    /// Индекс первой строки **после** последней отрисовываемой (с учётом
    /// буфера снизу). Диапазон отрисовки — `render_start..render_end`.
    /// Если видимых строк нет — совпадает с `first_visible` (пустой диапазон).
    pub fn render_end(&self, offset: f32) -> usize {
        let first = self.first_visible(offset);
        if self.visible_count() == 0 {
            return first.min(self.total);
        }
        (first + self.visible_count() + self.buffer).min(self.total)
    }

    /// Высота верхнего спейсера (пиксели) — место под строки, расположенные
    /// выше первой отрисовываемой.
    pub fn top_spacer_height(&self, offset: f32) -> f32 {
        self.render_start(offset) as f32 * self.row_height
    }

    /// Высота нижнего спейсера (пиксели) — место под строки, расположенные
    /// ниже последней отрисовываемой.
    pub fn bottom_spacer_height(&self, offset: f32) -> f32 {
        (self.total - self.render_end(offset)) as f32 * self.row_height
    }

    /// Общая высота содержимого (пиксели): `total * row_height`.
    pub fn content_height(&self) -> f32 {
        self.total as f32 * self.row_height
    }

    /// Максимальное смещение прокрутки (пиксели); не меньше `0`.
    pub fn max_scroll(&self) -> f32 {
        (self.content_height() - self.viewport).max(0.0)
    }

    /// Близко ли текущее смещение к низу содержимого (для бесконечной
    /// подгрузки): разница между максимальным смещением и текущим не больше
    /// `threshold` пикселей. Для пустого списка — всегда `false`.
    pub fn near_bottom(&self, offset: f32, threshold: f32) -> bool {
        if self.total == 0 {
            return false;
        }
        (self.max_scroll() - offset.max(0.0)) <= threshold
    }
}

#[cfg(test)]
mod tests {
    use super::VirtualWindow;

    /// Строит виртуальное окно с типичными параметрами таблицы.
    fn win(total: usize, row_height: f32, viewport: f32, buffer: usize) -> VirtualWindow {
        VirtualWindow::new(total, row_height, viewport, buffer)
    }

    /// Первая видимая строка: смещение 0 → строка 0.
    #[test]
    fn first_visible_at_top_is_zero() {
        let w = win(100, 32.0, 400.0, 2);
        assert_eq!(w.first_visible(0.0), 0);
    }

    /// Первая видимая строка: смещение ровно в несколько строк.
    #[test]
    fn first_visible_mid() {
        let w = win(100, 32.0, 400.0, 2);
        assert_eq!(w.first_visible(320.0), 10); // 320 / 32 = 10
        assert_eq!(w.first_visible(321.0), 10); // 321 / 32 = 10.03 → 10
        assert_eq!(w.first_visible(1000.0), 31); // 1000 / 32 = 31.25 → 31
    }

    /// Первая видимая строка зажимается в `total` (не выходит за границу).
    #[test]
    fn first_visible_clamped_to_total() {
        let w = win(100, 32.0, 400.0, 2);
        assert_eq!(w.first_visible(1_000_000.0), 100);
        assert_eq!(w.first_visible(3200.0), 100); // ровно в конце
    }

    /// Отрицательное смещение трактуется как `0`.
    #[test]
    fn first_visible_negative_offset_is_zero() {
        let w = win(100, 32.0, 400.0, 2);
        assert_eq!(w.first_visible(-50.0), 0);
    }

    /// Количество видимых строк: `ceil(viewport / row_height)`.
    #[test]
    fn visible_count_is_ceil() {
        let w = win(100, 32.0, 400.0, 2);
        assert_eq!(w.visible_count(), 13); // 400 / 32 = 12.5 → 13
        let w2 = win(100, 32.0, 384.0, 2);
        assert_eq!(w2.visible_count(), 12); // 384 / 32 = 12 ровно
    }

    /// Диапазон отрисовки с буфером: `[first - buffer, first + visible + buffer)`.
    #[test]
    fn render_range_with_buffer() {
        let w = win(100, 32.0, 400.0, 2);
        // first = 10, visible = 13 → end = 10 + 13 + 2 = 25; start = 10 - 2 = 8
        assert_eq!(w.render_start(320.0), 8);
        assert_eq!(w.render_end(320.0), 25);
    }

    /// Диапазон отрисовки не уходит за границы списка.
    #[test]
    fn render_range_clamped_to_total() {
        let w = win(10, 32.0, 400.0, 2);
        // first = 0, visible = 13, buffer = 2 → end должен быть 10, а не 15
        assert_eq!(w.render_start(0.0), 0);
        assert_eq!(w.render_end(0.0), 10);
        // В конце: first = 10, start = 8, end = 10
        assert_eq!(w.render_start(320.0), 8);
        assert_eq!(w.render_end(320.0), 10);
    }

    /// Верхний спейсер = `render_start * row_height`.
    #[test]
    fn top_spacer_height() {
        let w = win(100, 32.0, 400.0, 2);
        assert_eq!(w.top_spacer_height(0.0), 0.0); // start = 0
        assert_eq!(w.top_spacer_height(320.0), 8.0_f32 * 32.0_f32); // start = 8
    }

    /// Нижний спейсер = `(total - render_end) * row_height`.
    #[test]
    fn bottom_spacer_height() {
        let w = win(100, 32.0, 400.0, 2);
        // end = (first + visible + buffer).min(total) = (0 + 13 + 2) = 15
        assert_eq!(w.bottom_spacer_height(0.0), (100 - 15) as f32 * 32.0_f32);
        // end = (10 + 13 + 2) = 25
        assert_eq!(w.bottom_spacer_height(320.0), (100 - 25) as f32 * 32.0_f32);
    }

    /// Общая высота содержимого = `total * row_height`.
    #[test]
    fn content_height_is_total_times_row_height() {
        let w = win(10000, 32.0, 400.0, 2);
        assert_eq!(w.content_height(), 10000.0_f32 * 32.0_f32);
    }

    /// Максимальное смещение = `content_height - viewport`, не меньше 0.
    #[test]
    fn max_scroll() {
        let w = win(10000, 32.0, 400.0, 2);
        assert_eq!(w.max_scroll(), 10000.0_f32 * 32.0_f32 - 400.0_f32);
        // Короткий список: высота меньше viewport → max_scroll = 0.
        let w2 = win(5, 32.0, 400.0, 2);
        assert_eq!(w2.max_scroll(), 0.0);
    }

    /// Спейсеры + отрисовываемые строки = общая высота содержимого (инвариант
    /// виртуализации).
    #[test]
    fn spacers_cover_full_content() {
        let w = win(100, 32.0, 400.0, 2);
        for offset in [0.0, 100.0, 320.0, 1000.0, w.max_scroll()] {
            let start = w.render_start(offset);
            let end = w.render_end(offset);
            let rendered = (end - start) as f32 * w.row_height;
            let total = w.top_spacer_height(offset) + rendered + w.bottom_spacer_height(offset);
            assert_eq!(total, w.content_height(), "offset = {offset}");
        }
    }

    /// Пустой список: всё нулём, `near_bottom` всегда `false`.
    #[test]
    fn empty_list() {
        let w = win(0, 32.0, 400.0, 2);
        assert_eq!(w.first_visible(0.0), 0);
        assert_eq!(w.render_start(0.0), 0);
        assert_eq!(w.render_end(0.0), 0);
        assert_eq!(w.top_spacer_height(0.0), 0.0);
        assert_eq!(w.bottom_spacer_height(0.0), 0.0);
        assert_eq!(w.content_height(), 0.0);
        assert_eq!(w.max_scroll(), 0.0);
        assert!(!w.near_bottom(0.0, 100.0));
    }

    /// `near_bottom`: `true` когда смещение в пределах `threshold` от низа.
    #[test]
    fn near_bottom() {
        let w = win(100, 32.0, 400.0, 2);
        let max = w.max_scroll();
        assert!(!w.near_bottom(0.0, 100.0)); // вверху — не у дна
        assert!(w.near_bottom(max - 50.0, 100.0)); // у дна
        assert!(w.near_bottom(max, 100.0)); // точно внизу
        assert!(!w.near_bottom(max - 150.0, 100.0)); // не близко
    }

    /// Некорректная высота строки (`0`/отрицательное) не вызывает деления на
    /// ноль и даёт нулевые диапазоны.
    #[test]
    fn zero_row_height_is_safe() {
        let w = win(100, 0.0, 400.0, 2);
        assert_eq!(w.visible_count(), 0);
        assert_eq!(w.first_visible(100.0), 0);
        assert_eq!(w.render_start(100.0), 0);
        assert_eq!(w.render_end(100.0), 0);
        assert_eq!(w.content_height(), 0.0);
        assert_eq!(w.max_scroll(), 0.0);
    }
}
