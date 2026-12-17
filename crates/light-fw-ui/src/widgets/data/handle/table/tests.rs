use super::super::super::model::{Row, TextRow};
use super::super::super::registry;
use super::*;

/// Создаёт handle с 3 строками.
fn three_rows() -> Vec<TextRow> {
    (0..3)
        .map(|i| TextRow::new(format!("r{i}"), vec![format!("cell {i}").to_string()]))
        .collect()
}

/// `new` регистрирует handle в реестре; поиск по `source` находит его.
#[test]
fn handle_registered_in_registry() {
    let handle = TableHandle::new("t-test", three_rows());
    assert_eq!(handle.len(), 3);
    let found = registry::table("t-test");
    assert!(found.is_some(), "handle должен быть найден в реестре");
    assert_eq!(found.unwrap().len(), 3);
}

/// `set_rows` заменяет строки.
#[test]
fn set_rows_replaces() {
    let handle = TableHandle::new("t-rows", three_rows());
    let new_rows: Vec<TextRow> = vec![TextRow::new("n0", vec!["a".to_string()])];
    handle.set_rows(new_rows);
    assert_eq!(handle.len(), 1);
    assert_eq!(handle.row_at(0).unwrap().row_id(), "n0");
}

/// `append_rows` добавляет строки к существующим.
#[test]
fn append_rows_appends() {
    let handle = TableHandle::new("t-append", three_rows());
    handle.append_rows(vec![TextRow::new("r3", vec!["d".to_string()])]);
    assert_eq!(handle.len(), 4);
    assert_eq!(handle.row_at(3).unwrap().row_id(), "r3");
}

/// B3.6: рекурсивность — `set_rows` из колбэка handle не приводит к
/// панике `RefCell already borrowed` и применяет новые строки.
#[test]
fn set_rows_is_reentrant_from_callback() {
    let handle = TableHandle::new("t-reentrant", three_rows());
    let handle_for_cb = handle.clone();
    handle.set_on_load_more(move |_| {
        let new_rows: Vec<TextRow> = (0..5)
            .map(|i| TextRow::new(format!("n{i}"), vec!["x".to_string()]))
            .collect();
        handle_for_cb.set_rows(new_rows);
    });
    handle.load_more();
    assert_eq!(handle.len(), 5, "set_rows из колбэка должен примениться");
    assert_eq!(handle.row_at(0).unwrap().row_id(), "n0");
}

/// B3.6: рекурсивность — `append_rows` из колбэка не приводит к панике.
#[test]
fn append_rows_is_reentrant_from_callback() {
    let handle = TableHandle::new("t-reentrant-append", three_rows());
    let handle_for_cb = handle.clone();
    handle.set_on_load_more(move |_| {
        handle_for_cb.append_rows(vec![TextRow::new("r3", vec!["d".to_string()])]);
    });
    handle.load_more();
    assert_eq!(handle.len(), 4);
}

/// Смещение прокрутки записывается и читается.
#[test]
fn scroll_offset_roundtrip() {
    let handle = TableHandle::new("t-offset", three_rows());
    assert_eq!(handle.scroll_offset(), 0.0);
    handle.set_scroll_offset(123.5);
    assert_eq!(handle.scroll_offset(), 123.5);
}

/// `next_page` переходит на следующую страницу и клемпит в последнюю.
#[test]
fn next_page_advances_and_clamps() {
    let handle = TableHandle::new(
        "t-next-page",
        (0..10).map(|_| TextRow::new("r", vec!["x".to_string()])),
    );
    handle.set_config(TableConfig {
        page_size: 4,
        ..TableConfig::default()
    });
    // 10 строк / page_size 4 = ceil(10/4) = 3 страницы (0, 1, 2).
    assert_eq!(handle.current_page(), 0);
    handle.next_page();
    assert_eq!(handle.current_page(), 1);
    handle.next_page();
    assert_eq!(handle.current_page(), 2);
    handle.next_page();
    assert_eq!(handle.current_page(), 2, "не уходит за последнюю страницу");
}

/// `prev_page` переходит на предыдущую страницу и клемпит в первую.
#[test]
fn prev_page_advances_and_clamps() {
    let handle = TableHandle::new(
        "t-prev-page",
        (0..10).map(|_| TextRow::new("r", vec!["x".to_string()])),
    );
    handle.set_config(TableConfig {
        page_size: 4,
        ..TableConfig::default()
    });
    handle.set_page(2);
    handle.prev_page();
    assert_eq!(handle.current_page(), 1);
    handle.prev_page();
    assert_eq!(handle.current_page(), 0);
    handle.prev_page();
    assert_eq!(handle.current_page(), 0, "не уходит ниже первой страницы");
}

/// `set_page` сдвигает смещение прокрутки в нуль: смещение локально для
/// страницы (при смене страницы скроллер рисуется с начала страницы).
#[test]
fn set_page_moves_offset_to_zero_within_page() {
    let handle = TableHandle::new(
        "t-page-offset",
        (0..100).map(|_| TextRow::new("r", vec!["x".to_string()])),
    );
    handle.set_config(TableConfig {
        page_size: 20,
        ..TableConfig::default()
    });
    handle.set_page(1);
    // Смещение локально для страницы: после смены страницы оно всегда 0.
    assert_eq!(handle.scroll_offset(), 0.0);
    handle.set_page(0);
    assert_eq!(handle.scroll_offset(), 0.0);
}

/// `set_page` клампит в последнюю страницу (не уходит за неё).
#[test]
fn set_page_clamps_to_last_page() {
    let handle = TableHandle::new(
        "t-page-clamp",
        (0..10).map(|_| TextRow::new("r", vec!["x".to_string()])),
    );
    handle.set_config(TableConfig {
        page_size: 4,
        ..TableConfig::default()
    });
    // 10 строк / page_size 4 = 3 страницы (0, 1, 2).
    handle.set_page(999);
    assert_eq!(handle.current_page(), 2, "страница клампится в последнюю");
    assert_eq!(handle.scroll_offset(), 0.0);
}

/// `set_rows`: при сокращении строк страница клампится, смещение сбрасывается.
#[test]
fn set_rows_clamps_page() {
    let handle = TableHandle::new(
        "t-rows-page",
        (0..100).map(|_| TextRow::new("r", vec!["x".to_string()])),
    );
    handle.set_config(TableConfig {
        page_size: 20,
        ..TableConfig::default()
    });
    handle.set_page(4);
    assert_eq!(handle.current_page(), 4);
    // 15 строк → 1 страница → страница клампится в 0, смещение сбрасывается.
    handle.set_rows((0..15).map(|_| TextRow::new("r", vec!["x".to_string()])));
    assert_eq!(
        handle.current_page(),
        0,
        "страница клампится после set_rows"
    );
    assert_eq!(handle.scroll_offset(), 0.0);
}

/// `set_page` запрашивает перерисовку (данные не реактивные).
#[test]
fn set_page_requests_repaint() {
    let handle = TableHandle::new("t-repaint", three_rows());
    let count = Rc::new(RefCell::new(0usize));
    let c = count.clone();
    light_fw_core::reactive::set_repaint_requester(move || *c.borrow_mut() += 1);
    handle.set_page(0);
    assert_eq!(*count.borrow(), 1, "set_page запрашивает перерисовку");
}

/// `set_rows` с читающим запросчиком перерисовки: заём `rows` должен
/// освободиться до `request_repaint`, иначе читатель паникует
/// `RefCell already borrowed`.
#[test]
fn set_rows_with_reading_requester() {
    let handle = TableHandle::new("t-rows-reading", three_rows());
    let handle_for_cb = handle.clone();
    let count = Rc::new(RefCell::new(0usize));
    let c = count.clone();
    light_fw_core::reactive::set_repaint_requester(move || {
        *c.borrow_mut() += 1;
        // Чтение во время запроса перерисовки — безопасно только если
        // заём released до вызова обработчика.
        assert!(
            handle_for_cb.row_at(0).is_some(),
            "row_at доступен из обработчика"
        );
    });
    handle.set_rows(three_rows());
    assert_eq!(*count.borrow(), 1, "set_rows запрашивает перерисовку");
}

/// Рекурсивность: переприсваивание `on_row_click` из самого колбэка не
/// должно паниковать — колбэк вызывается по клону `Rc`, заём `RefCell`
/// освобождён до вызова.
#[test]
fn on_row_click_rebind_inside_callback() {
    let handle = TableHandle::new("t-rebind-row", three_rows());
    let handle_cb = handle.clone();
    let calls = Rc::new(RefCell::new(0usize));
    let calls_cb = calls.clone();
    handle.set_on_row_click(move |_id| {
        let calls_inner = calls_cb.clone();
        handle_cb.set_on_row_click(move |_| {
            *calls_inner.borrow_mut() += 1;
        });
    });
    handle.click_row("r0");
    assert_eq!(*calls.borrow(), 0, "до ребинда вызывается старый колбэк");
    handle.click_row("r0");
    assert_eq!(*calls.borrow(), 1, "после ребинда вызывается новый колбэк");
}

/// Рекурсивность: переприсваивание `on_load_more` из самого колбэка.
#[test]
fn on_load_more_rebind_inside_callback() {
    let handle = TableHandle::new("t-rebind-load", three_rows());
    let handle_cb = handle.clone();
    let calls = Rc::new(RefCell::new(0usize));
    let calls_cb = calls.clone();
    handle.set_on_load_more(move |count| {
        assert_eq!(count, 3);
        let calls_inner = calls_cb.clone();
        handle_cb.set_on_load_more(move |count| {
            *calls_inner.borrow_mut() = count;
        });
    });
    handle.load_more();
    assert_eq!(*calls.borrow(), 0, "до ребинда вызывается старый колбэк");
    handle.load_more();
    assert_eq!(*calls.borrow(), 3, "после ребинда вызывается новый колбэк");
}

/// Рекурсивность: переприсваивание `on_page` из самого колбэка.
#[test]
fn on_page_rebind_inside_callback() {
    let handle = TableHandle::new("t-rebind-page", three_rows());
    let handle_cb = handle.clone();
    let calls = Rc::new(RefCell::new(0usize));
    let calls_cb = calls.clone();
    // page_size 1 → 3 страницы, чтобы `set_page(1)` не клампился.
    handle.set_config(TableConfig {
        page_size: 1,
        ..TableConfig::default()
    });
    handle.set_on_page(move |page| {
        assert_eq!(page, 1);
        let calls_inner = calls_cb.clone();
        handle_cb.set_on_page(move |page| {
            *calls_inner.borrow_mut() = page;
        });
    });
    handle.set_page(1);
    assert_eq!(*calls.borrow(), 0, "до ребинда вызывается старый колбэк");
    handle.set_page(1);
    assert_eq!(*calls.borrow(), 1, "после ребинда вызывается новый колбэк");
}

/// Рекурсивность: переприсваивание `on_sort` из самого колбэка.
#[test]
fn on_sort_rebind_inside_callback() {
    let handle = TableHandle::new("t-rebind-sort", three_rows());
    let handle_cb = handle.clone();
    let calls = Rc::new(RefCell::new(0usize));
    let calls_cb = calls.clone();
    handle.set_on_sort(move |column, _direction| {
        assert_eq!(column, 0);
        let calls_inner = calls_cb.clone();
        handle_cb.set_on_sort(move |column, _direction| {
            *calls_inner.borrow_mut() = column;
        });
    });
    handle.sort(0);
    assert_eq!(*calls.borrow(), 0, "до ребинда вызывается старый колбэк");
    handle.sort(1);
    assert_eq!(*calls.borrow(), 1, "после ребинда вызывается новый колбэк");
}

/// `row_at` возвращает общую `Rc<dyn Row>`: повторное чтение даёт тот же
/// экземпляр (копирование не требуется).
#[test]
fn row_at_returns_shared_rc() {
    let handle = TableHandle::new("t-row-rc", three_rows());
    let first: Rc<dyn Row> = handle.row_at(0).expect("строка 0 существует");
    let second: Rc<dyn Row> = handle.row_at(0).expect("строка 0 существует");
    assert_eq!(first.row_id(), "r0");
    assert!(
        std::ptr::eq(&*first as *const dyn Row, &*second as *const dyn Row),
        "row_at возвращает общую ссылку на один экземпляр"
    );
}

/// `should_load_more`: `true` только в режиме `infinite` и у дна.
#[test]
fn should_load_more_infinite_only_near_bottom() {
    let handle = TableHandle::new(
        "t-load-more",
        (0..100).map(|_| TextRow::new("r", vec!["x".to_string()])),
    );
    // 100 строк * 32px = 3200px; viewport 300px; max_scroll = 2900px.
    let config = TableConfig::default();
    handle.set_config(config);
    // Не в infinite — всегда false.
    assert!(!handle.should_load_more(2900.0, 100.0));
    // В infinite, вверху — false.
    handle.set_config(TableConfig {
        mode: TableMode::Infinite,
        ..config
    });
    assert!(!handle.should_load_more(0.0, 100.0));
    // В infinite, у дна (max_scroll - 50) — true.
    assert!(handle.should_load_more(2850.0, 100.0));
    assert!(handle.should_load_more(2900.0, 100.0));
}

/// Колбэки вызваны с правильными аргументами.
#[test]
fn callbacks_invoked() {
    let handle = TableHandle::new("t-callbacks", three_rows());
    let clicked = Rc::new(RefCell::new(String::new()));
    let loaded = Rc::new(RefCell::new(0usize));
    let page = Rc::new(RefCell::new(usize::MAX));
    let sorted = Rc::new(RefCell::new(Option::<(usize, SortDirection)>::None));
    let clicked_cb = clicked.clone();
    let loaded_cb = loaded.clone();
    let page_cb = page.clone();
    let sorted_cb = sorted.clone();
    handle.set_on_row_click(move |id| clicked_cb.borrow_mut().push_str(id));
    handle.set_on_load_more(move |count| *loaded_cb.borrow_mut() = count);
    handle.set_on_page(move |p| *page_cb.borrow_mut() = p);
    handle.set_on_sort(move |c, d| *sorted_cb.borrow_mut() = Some((c, d)));
    // page_size 1 → 3 страницы, чтобы `set_page(2)` не клампился.
    handle.set_config(TableConfig {
        page_size: 1,
        ..TableConfig::default()
    });
    handle.click_row("r0003");
    handle.load_more();
    handle.set_page(2);
    handle.sort(1);
    assert_eq!(*clicked.borrow(), "r0003");
    assert_eq!(*loaded.borrow(), 3);
    assert_eq!(*page.borrow(), 2);
    assert_eq!(*sorted.borrow(), Some((1, SortDirection::Ascending)));
    // Повторная сортировка той же колонки — переключение направления.
    handle.sort(1);
    assert_eq!(*sorted.borrow(), Some((1, SortDirection::Descending)));
}

/// Колбэки, не заданные, — no-op (не падает).
#[test]
fn unset_callbacks_are_noop() {
    let handle = TableHandle::new("t-noop", three_rows());
    handle.click_row("r0");
    handle.load_more();
    handle.set_page(0);
    handle.sort(0);
    assert_eq!(handle.len(), 3);
}
