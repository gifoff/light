//! ТЗ 0.23.0 (Phase C): тесты метрик через приватные `*_at`-методы
//! (детерминированные времена вместо `Instant::now()`).

use super::*;
use std::time::{Duration, Instant};

fn at(base: Instant, ms: u64) -> Instant {
    base + Duration::from_millis(ms)
}

/// FPS: кадр ровно в 1000 мс от снимка — в окне (`<=`), в 1001 мс — вне.
#[test]
fn fps_window_includes_boundary() {
    let base = Instant::now();
    let mut m = Metrics::new();
    // В момент снимка (base + 2000): кадр base+999 → 1001 мс назад (вне окна),
    // кадр base+1000 → ровно 1000 мс назад (в окне).
    m.record_frame_at(at(base, 999), 1.0, 1.0, None);
    m.record_frame_at(at(base, 1000), 1.0, 1.0, None);
    let snap = m.snapshot_at(at(base, 2000));
    assert_eq!(snap.fps, 1.0);
}

/// idle_ms: `None` до первого отрисованного кадра, FPS = 0.
#[test]
fn idle_ms_none_before_first_frame() {
    let base = Instant::now();
    let m = Metrics::new();
    let snap = m.snapshot_at(base);
    assert_eq!(snap.idle_ms, None);
    assert_eq!(snap.fps, 0.0);
    assert_eq!(snap.count, 0);
}

/// count не обрезается кольцом: 130 образцов → count = 130,
/// last/avg/max — по последним 120 (11..=130 → avg = 70.5, max = 130).
#[test]
fn count_not_cut_by_cap() {
    let base = Instant::now();
    let mut m = Metrics::new();
    for i in 1..=130u64 {
        m.record_frame_at(at(base, i), i as f64, i as f64, None);
    }
    let snap = m.snapshot_at(at(base, 10_000));
    assert_eq!(snap.frame_ms.count, 130);
    assert_eq!(snap.frame_ms.last, Some(130.0));
    assert_eq!(snap.frame_ms.max, Some(130.0));
    assert!((snap.frame_ms.avg.unwrap() - 70.5).abs() < 1e-9);
}

/// Кольцо хранит последние 120: 120 образцов по 1000, затем 120 по 1.0
/// → max/avg/last = 1.0 (старые 1000 выданы из кольца).
#[test]
fn ring_keeps_last_120() {
    let base = Instant::now();
    let mut m = Metrics::new();
    for i in 0..120u64 {
        m.record_frame_at(at(base, i), 1000.0, 0.0, None);
    }
    for i in 0..120u64 {
        m.record_frame_at(at(base, 1000 + i), 1.0, 0.0, None);
    }
    let snap = m.snapshot_at(at(base, 20_000));
    assert_eq!(snap.frame_ms.count, 240);
    assert_eq!(snap.frame_ms.last, Some(1.0));
    assert_eq!(snap.frame_ms.max, Some(1.0));
    assert_eq!(snap.frame_ms.avg, Some(1.0));
}

/// diff_ms = None → образец не пишется.
#[test]
fn diff_none_no_sample() {
    let base = Instant::now();
    let mut m = Metrics::new();
    m.record_frame_at(at(base, 0), 1.0, 1.0, None);
    m.record_frame_at(at(base, 1), 1.0, 1.0, None);
    m.record_frame_at(at(base, 2), 1.0, 1.0, Some(5.0));
    let snap = m.snapshot_at(at(base, 100));
    assert_eq!(snap.diff_ms.count, 1);
    assert_eq!(snap.diff_ms.last, Some(5.0));
    assert_eq!(snap.diff_ms.avg, Some(5.0));
    assert_eq!(snap.diff_ms.max, Some(5.0));
    // Кадры всё равно считаются.
    assert_eq!(snap.frame_ms.count, 3);
    assert_eq!(snap.count, 3);
}

/// Ожидающий клик даёт ровно один click_to_frame, повторные кадры не дублируют.
#[test]
fn pending_click_one_click_to_frame_no_dup() {
    let base = Instant::now();
    let mut m = Metrics::new();
    m.record_click_at(base, 2.0);
    m.record_frame_at(at(base, 50), 100.0, 10.0, None);
    m.record_frame_at(at(base, 100), 100.0, 10.0, None);
    let snap = m.snapshot_at(at(base, 1000));
    assert_eq!(snap.click_ms.count, 1);
    assert_eq!(snap.click_to_frame_ms.count, 1);
    assert_eq!(snap.click_to_frame_ms.last, Some(50.0));
}

/// clear_pending_click: клик без последующего кадра не попадает в click_to_frame.
#[test]
fn clear_pending_click() {
    let base = Instant::now();
    let mut m = Metrics::new();
    m.record_click_at(base, 2.0);
    m.clear_pending_click();
    m.record_frame_at(at(base, 50), 100.0, 10.0, None);
    let snap = m.snapshot_at(at(base, 1000));
    assert_eq!(snap.click_ms.count, 1);
    assert_eq!(snap.click_to_frame_ms.count, 0);
}

/// Пустой записчик → снимок равен `DevToolsMetrics::default()`.
#[test]
fn empty_snapshot_equals_default() {
    let base = Instant::now();
    let m = Metrics::new();
    assert_eq!(m.snapshot_at(base), DevToolsMetrics::default());
}

/// `duration_ms` сохраняет дробную часть: 0 мс → 0.0, 500 мкс → 0.5,
/// 1500 мкс → 1.5 (округление до целых мс дало бы 0.0 / 1.0).
#[test]
fn duration_ms_keeps_fraction() {
    assert_eq!(duration_ms(Duration::from_millis(0)), 0.0);
    assert_eq!(duration_ms(Duration::from_micros(500)), 0.5);
    assert_eq!(duration_ms(Duration::from_micros(1500)), 1.5);
}
