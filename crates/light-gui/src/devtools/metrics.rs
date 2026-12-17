//! ТЗ 0.23.0 (Phase C): метрики производительности UI.
//!
//! Записывает время перерисовки кадра (`frame_ms`), diff и `damage_regions`
//! (`diff_ms`), раскладки (`layout_ms`), кликов (`click_ms`) и время от
//! клика до `present()` следующего отрисованного кадра (`click_to_frame_ms`),
//! а также FPS и время простоя (`idle_ms`).
//!
//! Данные хранятся в глобальном слоте [`METRICS`] (`OnceLock<Mutex<Metrics>>`):
//! пишутся из UI-потока и читаются из TCP-сервера для команды `SNAPSHOT`.
//! В JSON-ответ они подмешиваются функцией
//! [`crate::devtools::snapshot::snapshot_json_with_metrics`].

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Окно, в котором считают отрисованные кадры для FPS (1 секунда).
pub const FRAME_WINDOW: Duration = Duration::from_millis(1000);
/// Максимальное число хранимых времен кадров (для FPS-окна).
pub const FRAME_CAP: usize = 240;
/// Максимальное число образцов, удерживаемых для статистики (last/avg/max).
pub const STAT_CAP: usize = 120;

/// Статистика по длительности метрики: общий счётчик образцов (`count`) и
/// `last`/`avg`/`max`, вычисляемые по последним [`STAT_CAP`] образцам.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DurationStats {
    /// Общее число образцов метрики (не ограничено [`STAT_CAP`]).
    pub count: u64,
    /// Последний образец (мс); `None`, если образцов ещё не было.
    pub last: Option<f64>,
    /// Среднее по последним [`STAT_CAP`] образцам (мс); `None`, если образцов ещё не было.
    pub avg: Option<f64>,
    /// Максимум по последним [`STAT_CAP`] образцам (мс); `None`, если образцов ещё не было.
    pub max: Option<f64>,
}

/// Метрики производительности интерфейса (FPS, frame, diff, layout, click).
///
/// Поле `metrics` снимка (`DevToolsSnapshot`) сериализуется как `null`/отсутствует
/// (`Option`), поэтому старые JSON-снимки без этого поля разбираются без потерь.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DevToolsMetrics {
    /// Отрисованные кадры в последние 1000 мс (`0`, если окно простое).
    pub fps: f64,
    /// Милисекунды с последнего отрисованного кадра; `None` до первого кадра.
    pub idle_ms: Option<f64>,
    /// Полная перерисовка кадра до `present()`.
    pub frame_ms: DurationStats,
    /// Diff + `damage_regions` (пропускается при full-redraw).
    pub diff_ms: DurationStats,
    /// `Layout::build` + `apply_scroll_offsets`.
    pub layout_ms: DurationStats,
    /// Время диспетчеризации клика.
    pub click_ms: DurationStats,
    /// Время от начала клика до `present()` следующего отрисованного кадра.
    pub click_to_frame_ms: DurationStats,
    /// Общее число записей (кадры + клики).
    pub count: u64,
}

/// Одна метрика: неограниченный общий счётчик образцов и кольцо последних
/// [`STAT_CAP`] образцов.
struct Stat {
    count: u64,
    samples: VecDeque<f64>,
}

impl Stat {
    fn new() -> Self {
        Stat {
            count: 0,
            samples: VecDeque::new(),
        }
    }

    fn push(&mut self, v: f64) {
        self.count += 1;
        if self.samples.len() >= STAT_CAP {
            self.samples.pop_front();
        }
        self.samples.push_back(v);
    }

    fn to_stats(&self) -> DurationStats {
        let (last, avg, max) = if self.samples.is_empty() {
            (None, None, None)
        } else {
            let sum: f64 = self.samples.iter().sum();
            let max = self.samples.iter().cloned().fold(0.0, f64::max);
            (
                self.samples.back().copied(),
                Some(sum / self.samples.len() as f64),
                Some(max),
            )
        };
        DurationStats {
            count: self.count,
            last,
            avg,
            max,
        }
    }
}

/// Записчик метрик: кольца образцов и времена отрисованных кадров.
struct Metrics {
    /// Времена отрисованных кадров (для FPS-окна), предел [`FRAME_CAP`].
    frame_times: VecDeque<Instant>,
    frame_ms: Stat,
    diff_ms: Stat,
    layout_ms: Stat,
    click_ms: Stat,
    click_to_frame_ms: Stat,
    /// Общее число записей (кадры + клики).
    total_count: u64,
    /// Начало последнего неучтённого клика (для `click_to_frame_ms`).
    pending_click_at: Option<Instant>,
}

impl Metrics {
    fn new() -> Self {
        Metrics {
            frame_times: VecDeque::new(),
            frame_ms: Stat::new(),
            diff_ms: Stat::new(),
            layout_ms: Stat::new(),
            click_ms: Stat::new(),
            click_to_frame_ms: Stat::new(),
            total_count: 0,
            pending_click_at: None,
        }
    }

    /// Записывает отрисованный кадр: время полного кадра, раскладки и (опц.)
    /// diff. Если есть ожидающий клик, время от клика до этого кадра пишется
    /// в `click_to_frame_ms`, а клик погашается (дублировать нельзя).
    fn record_frame_at(
        &mut self,
        now: Instant,
        frame_ms: f64,
        layout_ms: f64,
        diff_ms: Option<f64>,
    ) {
        self.frame_times.push_back(now);
        if self.frame_times.len() > FRAME_CAP {
            self.frame_times.pop_front();
        }
        self.frame_ms.push(frame_ms);
        self.layout_ms.push(layout_ms);
        if let Some(d) = diff_ms {
            self.diff_ms.push(d);
        }
        self.total_count += 1;
        if let Some(click_at) = self.pending_click_at.take() {
            let to_frame = duration_ms(now.saturating_duration_since(click_at));
            self.click_to_frame_ms.push(to_frame);
        }
    }

    /// Записывает клик: время диспетчеризации; клик помечается как ожидающий
    /// (время до следующего кадра пишется в [`Metrics::record_frame_at`]).
    fn record_click_at(&mut self, now: Instant, click_ms: f64) {
        self.click_ms.push(click_ms);
        self.pending_click_at = Some(now);
        self.total_count += 1;
    }

    /// Сбрасывает ожидающий клик (кадра после клика не было).
    fn clear_pending_click(&mut self) {
        self.pending_click_at = None;
    }

    /// Снимок метрик на момент времени `now`.
    fn snapshot_at(&self, now: Instant) -> DevToolsMetrics {
        let fps = self
            .frame_times
            .iter()
            .filter(|&t| now.saturating_duration_since(*t) <= FRAME_WINDOW)
            .count() as f64;
        let idle_ms = self
            .frame_times
            .iter()
            .last()
            .map(|t| duration_ms(now.saturating_duration_since(*t)));
        DevToolsMetrics {
            fps,
            idle_ms,
            frame_ms: self.frame_ms.to_stats(),
            diff_ms: self.diff_ms.to_stats(),
            layout_ms: self.layout_ms.to_stats(),
            click_ms: self.click_ms.to_stats(),
            click_to_frame_ms: self.click_to_frame_ms.to_stats(),
            count: self.total_count,
        }
    }
}

/// Глобальное хранилище метрик: создаётся при первом обращении.
static METRICS: OnceLock<Mutex<Metrics>> = OnceLock::new();

fn metrics_slot() -> &'static Mutex<Metrics> {
    METRICS.get_or_init(|| Mutex::new(Metrics::new()))
}

/// `Duration` → миллисекунды как `f64` с дробной частью.
///
/// Округление до целых миллисекунд (`as_millis`) теряет длительности < 1 мс
/// (diff, клики, layout на современных машинах — < 1 мс), поэтому используем
/// `as_secs_f64() * 1000.0`.
pub(crate) fn duration_ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// Записывает отрисованный кадр (время = `Instant::now()`).
///
/// Вызывается из UI-потока после `present()`.
pub(crate) fn record_frame(frame_ms: f64, layout_ms: f64, diff_ms: Option<f64>) {
    let mut guard = metrics_slot().lock().unwrap_or_else(|e| e.into_inner());
    guard.record_frame_at(Instant::now(), frame_ms, layout_ms, diff_ms);
}

/// Записывает клик: время диспетчеризации — в `click_ms`, а `pending_click_at`
/// — момент начала клика (`now - click_ms`), чтобы `click_to_frame_ms`
/// измерялось от начала клика до `present()` следующего кадра.
///
/// Вызывается из UI-потока после диспетчеризации клика.
pub(crate) fn record_click(click_ms: f64) {
    let now = Instant::now();
    let start = now
        .checked_sub(Duration::from_secs_f64(click_ms / 1000.0))
        .unwrap_or(now);
    let mut guard = metrics_slot().lock().unwrap_or_else(|e| e.into_inner());
    guard.record_click_at(start, click_ms);
}

/// Сбрасывает ожидающий клик (кадра после клика не было).
pub(crate) fn clear_pending_click() {
    let mut guard = metrics_slot().lock().unwrap_or_else(|e| e.into_inner());
    guard.clear_pending_click();
}

/// Текущий снимок метрик (время = `Instant::now()`).
pub(crate) fn snapshot() -> DevToolsMetrics {
    let guard = metrics_slot().lock().unwrap_or_else(|e| e.into_inner());
    guard.snapshot_at(Instant::now())
}

#[cfg(test)]
mod tests;
