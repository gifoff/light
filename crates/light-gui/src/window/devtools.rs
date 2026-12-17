use super::app::App;
#[cfg(all(feature = "devtools", feature = "async-runtime"))]
use super::wheel::{WheelTargetError, resolve_wheel_target};
#[cfg(all(feature = "devtools", feature = "async-runtime"))]
use light_vdom::layout::{Layout, PlacedNode};
#[allow(unused_imports)]
use light_vdom::{Event as DomEvent, KeyInfo};
#[cfg(all(feature = "devtools", feature = "async-runtime"))]
use std::time::Instant;

impl App {
    #[cfg(feature = "a11y-winit")]
    pub(super) fn on_access_event(&mut self, event: accesskit_winit::Event) {
        let Some(state) = self.windows.get_mut(&event.window_id) else {
            return;
        };
        match event.window_event {
            accesskit_winit::WindowEvent::InitialTreeRequested => {
                state.push_accessibility();
            }
            accesskit_winit::WindowEvent::ActionRequested(request) => {
                state.handle_action_request(&request);
            }
            accesskit_winit::WindowEvent::AccessibilityDeactivated => {}
        }
    }

    /// Активное окно для команд DevTools (по токену активного окна).
    #[cfg(all(feature = "devtools", feature = "async-runtime"))]
    fn devtools_window_mut(&mut self) -> Option<&mut super::state::WindowState> {
        let id = self
            .tokens
            .get(&light_vdom::window_backend::active_window())
            .copied()?;
        self.windows.get_mut(&id)
    }

    /// Применяет команду инспектора DevTools ([`UserEvent::DevTools`]) к
    /// активному окну.
    ///
    /// Клик по элементу (`Click`) вызывается через проверку формы/disabled
    /// (`WindowState::dispatch_checked`); изменение состояния (`SetState`) — через
    /// [`Component::inject_state`](light_vdom::component::Component::inject_state),
    /// восстановление значений из `.light/state.json` (команда `SAVE_STATE`)
    /// пишет файл состояния в UI-потоке. Результат обработки (`Click`/
    /// `SetState`) возвращается TCP-серверу по каналу `response_tx`; при
    /// обработке компонент помечается на перерисовку, а новый снимок
    /// обновляет `LATEST_SNAPSHOT`, чтобы инспектор сразу увидел изменение.
    #[cfg(all(feature = "devtools", feature = "async-runtime"))]
    pub(super) fn handle_devtools_command(&mut self, cmd: crate::devtools::DevToolsCommand) {
        match cmd {
            crate::devtools::DevToolsCommand::Click { key, response_tx } => {
                // Активное окно — то, к которому адресуются команды; если его
                // нет, клик некуда применить и отвечаем «не обработан».
                let Some(id) = self
                    .tokens
                    .get(&light_vdom::window_backend::active_window())
                    .copied()
                else {
                    let _ = response_tx.send(false);
                    return;
                };
                let Some(window) = self.windows.get_mut(&id) else {
                    let _ = response_tx.send(false);
                    return;
                };
                // 1. Статическая/макросная диспетчеризация: ветки `dispatch`
                //    (явные `key="..."` и позиционные ключи из compile-time).
                // 2. Fallback: прямое дерево по `vnode.key == key` — работает
                //    для авто-позиционных ключей (`.0.1`) при runtime-шаблоне,
                //    где позиции могли сдвинуться после hot-reload.
                let event = DomEvent::Click;
                // PHASE5-03: клик через DevTools обязан вести себя как настоящий клик —
                // проверка disabled + отправки формы (handle_submit) до диспетчеризации.
                // `dispatch_checked` (WindowState) делает обе проверки и затем вызывает
                // `component.dispatch`; прямой `component.dispatch` их обходил.
                let click_start = Instant::now();
                let handled = window.dispatch_checked(&key, event.clone())
                    || window.component.dispatch_vmodel(&key, &event)
                    || window.dispatch_custom_nearest(&key, &event);
                crate::devtools::metrics::record_click(crate::devtools::metrics::duration_ms(
                    click_start.elapsed(),
                ));
                if handled {
                    window.invalidate();
                }
                let _ = response_tx.send(handled);
            }
            // SetState: применяем новое значение поля к компоненту активного
            // окна. Состояние передано парой `field`/`value` (см. сервер),
            // но `inject_state` принимает объект `{field: value}` — собираем
            // его здесь. Если поля нет или десериализация не удалась (тип не
            // совпадает), `inject_state` ничего не меняет — считаем команду
            // применённой (активное окно найдено, перерисовка запрошена).
            crate::devtools::DevToolsCommand::SetState {
                field,
                value,
                response_tx,
            } => {
                let Some(id) = self
                    .tokens
                    .get(&light_vdom::window_backend::active_window())
                    .copied()
                else {
                    let _ = response_tx.send(false);
                    return;
                };
                let Some(window) = self.windows.get_mut(&id) else {
                    let _ = response_tx.send(false);
                    return;
                };
                let mut state = serde_json::Map::new();
                state.insert(field, value);
                window
                    .component
                    .inject_state(&serde_json::Value::Object(state));
                window.invalidate();
                let _ = response_tx.send(true);
            }
            // SaveState: пишем текущее состояние компонента активного окна в
            // файл `.light/state.json`. Ошибки записи логируем в stderr — UI
            // продолжает работать; инспектор уже получил ответ `ok`.
            crate::devtools::DevToolsCommand::SaveState => {
                // Ищем окно по активному токену; если не найдено (stale token
                // в dev-mode), фолбэкаем на первое корневое окно (parent = None).
                let active_wid = self
                    .tokens
                    .get(&light_vdom::window_backend::active_window())
                    .copied()
                    .filter(|wid| self.windows.contains_key(wid));
                let root_wid = active_wid.or_else(|| {
                    self.windows
                        .iter()
                        .find(|(_, w)| w.parent.is_none())
                        .map(|(wid, _)| *wid)
                });
                let Some((root_wid, window)) =
                    root_wid.and_then(|wid| self.windows.get(&wid).map(|w| (wid, w)))
                else {
                    return;
                };
                eprintln!("light: SaveState → window_id={root_wid:?}");
                if let Err(error) =
                    crate::devtools::save_state_file(&window.component.inspect_state())
                {
                    eprintln!("DevTools: не удалось сохранить состояние: {error}");
                }
            }
            // ТЗ 0.15.1-fix3: graceful save перед swap-kill. Supervisor
            // шлёт SAVE_ALL по TCP; мы синхронно пишем state.json +
            // принудительно window.json (без дебаунса), затем отвечаем ok.
            crate::devtools::DevToolsCommand::SaveAll { response_tx } => {
                let active_wid = self
                    .tokens
                    .get(&light_vdom::window_backend::active_window())
                    .copied()
                    .filter(|wid| self.windows.contains_key(wid));
                let root_wid = active_wid.or_else(|| {
                    self.windows
                        .iter()
                        .find(|(_, w)| w.parent.is_none())
                        .map(|(wid, _)| *wid)
                });
                let Some((root_wid, window)) =
                    root_wid.and_then(|wid| self.windows.get(&wid).map(|w| (wid, w)))
                else {
                    let _ = response_tx.send(false);
                    return;
                };
                // 1) state.json
                let mut ok = true;
                if let Err(error) =
                    crate::devtools::save_state_file(&window.component.inspect_state())
                {
                    eprintln!("light: SAVE_ALL: не удалось сохранить state.json: {error}");
                    ok = false;
                }
                // 2) window.json — принудительная запись без дебаунса
                self.flush_geometry_force(root_wid);
                eprintln!("[SAVE_ALL] sent by supervisor, replied ok");
                let _ = response_tx.send(ok);
            }
            // ReloadTemplate: перечитываем HTML-шаблон с диска (runtime-templates)
            // и перерисовываем все окна. Кэш шаблонов ключируется по mtime,
            // поэтому при изменённом файле `render_dynamic` вернёт новый
            // VElement; при неизменённом — кэшированный (дешёвый).
            #[cfg(feature = "runtime-templates")]
            crate::devtools::DevToolsCommand::ReloadTemplate => {
                for window in self.windows.values_mut() {
                    window.invalidate();
                }
            }
            #[cfg(not(feature = "runtime-templates"))]
            crate::devtools::DevToolsCommand::ReloadTemplate => {
                // Фича runtime-templates не включена — команда без эффекта.
            }
            // ─── ТЗ 0.16.0: агентовые команды (TREE / LAYOUT / FIND / TYPE /
            // KEY / SHOT) ──────────────────────────────────────────────────
            // Все работают с активным окном (как Click/SetState): резолвим его
            // по токену, при отсутствии отвечаем ошибкой.
            #[allow(clippy::too_many_lines)]
            crate::devtools::DevToolsCommand::Type {
                key,
                text,
                response_tx,
            } => {
                let Some(id) = self
                    .tokens
                    .get(&light_vdom::window_backend::active_window())
                    .copied()
                else {
                    let _ = response_tx.send(Some("error: no active window".to_owned()));
                    return;
                };
                let Some(window) = self.windows.get_mut(&id) else {
                    let _ = response_tx.send(Some("error: no active window".to_owned()));
                    return;
                };
                // Узел должен быть текстовым полем (не отключённым).
                let is_textfield = window
                    .layout
                    .as_ref()
                    .and_then(|l| l.node(&key))
                    .is_some_and(|n| {
                        matches!(
                            &n.kind,
                            light_vdom::NodeKind::TextField {
                                disabled: false,
                                ..
                            }
                        )
                    });
                if !is_textfield {
                    let _ = response_tx
                        .send(Some("error: key not found or not a text field".to_owned()));
                    return;
                }
                // Фокусируем поле, заменяем содержимое, применяем через
                // commit_text (диспатчит TextChange и invalidates).
                let key_owned = key.clone();
                let before = window.editing.clone();
                window.snapshot_before_edit(&before);
                window.focused = Some(key_owned);
                window.editing = text.clone();
                window.caret = text.chars().count();
                window.anchor = None;
                window.commit_text();
                let _ = response_tx.send(Some("ok".to_owned()));
            }
            crate::devtools::DevToolsCommand::Key {
                key,
                keyname,
                response_tx,
            } => {
                let Some(id) = self
                    .tokens
                    .get(&light_vdom::window_backend::active_window())
                    .copied()
                else {
                    let _ = response_tx.send(Some("error: no active window".to_owned()));
                    return;
                };
                let Some(window) = self.windows.get_mut(&id) else {
                    let _ = response_tx.send(Some("error: no active window".to_owned()));
                    return;
                };
                // Разбираем имя ключа. winit::KeyEvent в 0.30 имеет приватные
                // поля и не конструируется извне, поэтому семантику нажатия
                // воспроизводим напрямую (без построения KeyEvent).
                use winit::keyboard::NamedKey;
                let named = match keyname.as_str() {
                    "Enter" => NamedKey::Enter,
                    "Tab" => NamedKey::Tab,
                    "Escape" => NamedKey::Escape,
                    _ => {
                        let _ = response_tx.send(Some(format!("error: invalid key {keyname}")));
                        return;
                    }
                };
                // Фокус переключаем на указанный узел, если он существует.
                if window.layout.as_ref().and_then(|l| l.node(&key)).is_some() {
                    window.focused = Some(key.clone());
                }
                let focused_key = window.focused.clone().unwrap_or_default();
                // Enter: submit (если одиночная строка + кнопка submit), иначе
                // диспатчим Keydown/KeyUp.
                if named == NamedKey::Enter
                    && !window.modifiers.shift_key()
                    && !window.modifiers.control_key()
                    && !window.modifiers.alt_key()
                    && let Some(tree) = window.tree.clone()
                {
                    let single_line =
                        tree.get(&focused_key)
                            .map(|node| &node.kind)
                            .is_some_and(|k| {
                                matches!(
                                    k,
                                    light_vdom::NodeKind::TextField {
                                        multiline: false,
                                        disabled: false,
                                        ..
                                    }
                                )
                            });
                    if single_line
                        && let Some(button) =
                            light_vdom::validation::find_submit_button(&tree, &focused_key)
                    {
                        let button_key = button.key.to_owned();
                        window.dispatch_checked(&button_key, DomEvent::Click);
                        window.invalidate();
                        let _ = response_tx.send(Some("ok".to_owned()));
                        return;
                    }
                }
                // Escape: закрыть открытое select (если фича есть).
                if named == NamedKey::Escape {
                    #[cfg(feature = "elements-select")]
                    if window.open_select.is_some() {
                        window.open_select = None;
                        window.select_hover = None;
                        window.invalidate();
                        let _ = response_tx.send(Some("ok".to_owned()));
                        return;
                    }
                }
                // Общий путь: диспатчим Keydown + KeyUp в компонент.
                // `KeyInfo.key` — строковое представление именованного ключа
                // (`format!("{named:?}"`), как в `key_info`). Модификаторы
                // берём из `window.modifiers`.
                let mods = window.modifiers;
                let key_str = format!("{named:?}");
                let down = DomEvent::Keydown(KeyInfo::new(
                    key_str.clone(),
                    mods.shift_key(),
                    mods.control_key(),
                    mods.alt_key(),
                ));
                window.dispatch(&focused_key, down);
                let up = DomEvent::Keyup(KeyInfo::new(
                    key_str,
                    mods.shift_key(),
                    mods.control_key(),
                    mods.alt_key(),
                ));
                window.dispatch(&focused_key, up);
                window.invalidate();
                let _ = response_tx.send(Some("ok".to_owned()));
            }
            crate::devtools::DevToolsCommand::Tree { response_tx } => {
                let id = self
                    .tokens
                    .get(&light_vdom::window_backend::active_window())
                    .copied()
                    .filter(|wid| self.windows.contains_key(wid))
                    .or_else(|| {
                        self.windows
                            .iter()
                            .find(|(_, w)| w.parent.is_none())
                            .map(|(wid, _)| *wid)
                    });
                let Some(window) = id.and_then(|id| self.windows.get(&id)) else {
                    let _ = response_tx.send(Some("null".to_owned()));
                    return;
                };
                let json = window
                    .tree
                    .as_deref()
                    .map(crate::devtools::serialize_tree)
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "null".to_owned());
                let _ = response_tx.send(Some(json));
            }
            crate::devtools::DevToolsCommand::LayoutCmd { response_tx } => {
                let id = self
                    .tokens
                    .get(&light_vdom::window_backend::active_window())
                    .copied()
                    .filter(|wid| self.windows.contains_key(wid))
                    .or_else(|| {
                        self.windows
                            .iter()
                            .find(|(_, w)| w.parent.is_none())
                            .map(|(wid, _)| *wid)
                    });
                let Some(window) = id.and_then(|id| self.windows.get(&id)) else {
                    let _ = response_tx.send(Some("null".to_owned()));
                    return;
                };
                let json = match (&window.layout, window.tree.as_deref()) {
                    (Some(layout), tree) => {
                        crate::devtools::serialize_layout(layout, tree).to_string()
                    }
                    _ => "null".to_owned(),
                };
                let _ = response_tx.send(Some(json));
            }
            crate::devtools::DevToolsCommand::Find { query, response_tx } => {
                let id = self
                    .tokens
                    .get(&light_vdom::window_backend::active_window())
                    .copied()
                    .filter(|wid| self.windows.contains_key(wid))
                    .or_else(|| {
                        self.windows
                            .iter()
                            .find(|(_, w)| w.parent.is_none())
                            .map(|(wid, _)| *wid)
                    });
                let Some(window) = id.and_then(|id| self.windows.get(&id)) else {
                    let _ = response_tx.send(Some("null".to_owned()));
                    return;
                };
                // TЗ 0.21.0: ищем по *runtime*-дереву (свежий результат
                // `Component::render()`), а не по статическому VDOM из
                // `window.tree` (compile-time). Это позволяет найти элементы
                // в шаблонах, отрендеренных через `#[template]` + фича
                // `runtime-templates` — там `window.tree` остаётся старым,
                // а `render()` возвращает актуальное дерево с позициями.
                let vroot = window.component.render();
                let result = crate::devtools::find_element(&vroot, window.layout.as_ref(), &query);
                let json = result
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "null".to_owned());
                let _ = response_tx.send(Some(json));
            }
            crate::devtools::DevToolsCommand::Shot { response_tx } => {
                let id = self
                    .tokens
                    .get(&light_vdom::window_backend::active_window())
                    .copied()
                    .filter(|wid| self.windows.contains_key(wid))
                    .or_else(|| {
                        self.windows
                            .iter()
                            .find(|(_, w)| w.parent.is_none())
                            .map(|(wid, _)| *wid)
                    });
                let Some(window) = id.and_then(|id| self.windows.get_mut(&id)) else {
                    let _ = response_tx.send(Some("error: no window".to_owned()));
                    return;
                };
                // Принудительный перерендер: в headless-режиме нет RedrawRequested
                // от winit, поэтому framebuffer может устареть. invalidate() ставит
                // full_redraw, redraw() пересобирает VDOM и красит свежий кадр в
                // surface — затем мы кодируем именно этот актуальный буфер.
                window.invalidate();
                if let Err(e) = window.redraw() {
                    let _ = response_tx.send(Some(format!("error: redraw failed: {e}")));
                    return;
                }
                let (w, h) = window.surface.size();
                let buf: Vec<u8> = window.surface.frame_mut().to_vec();
                let b64 = crate::devtools::encode_screenshot(&buf, w, h);
                let _ = response_tx.send(Some(b64));
            }
            crate::devtools::DevToolsCommand::MoveEnter { key, response_tx } => {
                let Some(id) = self
                    .tokens
                    .get(&light_vdom::window_backend::active_window())
                    .copied()
                else {
                    let _ = response_tx.send(false);
                    return;
                };
                let Some(window) = self.windows.get_mut(&id) else {
                    let _ = response_tx.send(false);
                    return;
                };
                let event = DomEvent::Mouseenter;
                // 1. Статическая/макросная диспетчеризация.
                // 2. Кастомный элемент плагина (Этап 5 — on_event).
                // 3. TЗ 0.21.0: `invoke_handler` как fallback — работает в
                //    режиме runtime-templates, где `@mouseenter` хранится в
                //    табл. `handlers` сгенерированного макроса, а не в
                //    статических ветках `dispatch`.
                let handled = window.component.dispatch(&key, event.clone())
                    || window.component.dispatch_vmodel(&key, &event)
                    || window.dispatch_custom_nearest(&key, &event)
                    || window.component.invoke_handler(&key, event.clone());
                if handled {
                    window.invalidate();
                }
                let _ = response_tx.send(handled);
            }
            crate::devtools::DevToolsCommand::MoveLeave { key, response_tx } => {
                let Some(id) = self
                    .tokens
                    .get(&light_vdom::window_backend::active_window())
                    .copied()
                else {
                    let _ = response_tx.send(false);
                    return;
                };
                let Some(window) = self.windows.get_mut(&id) else {
                    let _ = response_tx.send(false);
                    return;
                };
                let event = DomEvent::Mouseleave;
                // TЗ 0.21.0: `invoke_handler` как fallback — см. комментарий
                // в ветке `MoveEnter` выше (runtime-templates хранят
                // `@mouseleave` в табл. handlers сгенерированного макроса).
                let handled = window.component.dispatch(&key, event.clone())
                    || window.component.dispatch_vmodel(&key, &event)
                    || window.dispatch_custom_nearest(&key, &event)
                    || window.component.invoke_handler(&key, event.clone());
                if handled {
                    window.invalidate();
                }
                let _ = response_tx.send(handled);
            }
            crate::devtools::DevToolsCommand::Dblclick { key, response_tx } => {
                // ТЗ PHASE5-01: двойной клик — та же цепочка доставки, что у
                // `MoveEnter`/`MoveLeave`: `dispatch` → `dispatch_vmodel` →
                // `dispatch_custom_nearest` → `invoke_handler`.
                let Some(window) = self.devtools_window_mut() else {
                    let _ = response_tx.send(false);
                    return;
                };
                let event = DomEvent::Dblclick;
                let handled = window.component.dispatch(&key, event.clone())
                    || window.component.dispatch_vmodel(&key, &event)
                    || window.dispatch_custom_nearest(&key, &event)
                    || window.component.invoke_handler(&key, event.clone());
                if handled {
                    window.invalidate();
                }
                let _ = response_tx.send(handled);
            }
            crate::devtools::DevToolsCommand::Mousedown {
                key,
                button,
                response_tx,
            } => {
                // ТЗ PHASE5-01: нажатие кнопки мыши (те же шаги, что у
                // `MoveEnter`/`MoveLeave`).
                let Some(window) = self.devtools_window_mut() else {
                    let _ = response_tx.send(false);
                    return;
                };
                let event = DomEvent::Mousedown(button);
                let handled = window.component.dispatch(&key, event.clone())
                    || window.component.dispatch_vmodel(&key, &event)
                    || window.dispatch_custom_nearest(&key, &event)
                    || window.component.invoke_handler(&key, event.clone());
                if handled {
                    window.invalidate();
                }
                let _ = response_tx.send(handled);
            }
            crate::devtools::DevToolsCommand::Mouseup {
                key,
                button,
                response_tx,
            } => {
                // ТЗ PHASE5-01: отпускание кнопки мыши (симметрично
                // `Mousedown`).
                let Some(window) = self.devtools_window_mut() else {
                    let _ = response_tx.send(false);
                    return;
                };
                let event = DomEvent::Mouseup(button);
                let handled = window.component.dispatch(&key, event.clone())
                    || window.component.dispatch_vmodel(&key, &event)
                    || window.dispatch_custom_nearest(&key, &event)
                    || window.component.invoke_handler(&key, event.clone());
                if handled {
                    window.invalidate();
                }
                let _ = response_tx.send(handled);
            }
            crate::devtools::DevToolsCommand::Mousemove { key, response_tx } => {
                // ТЗ PHASE5-01: движение курсора. Координаты — центр узла из
                // раскладки (`Event::Mousemove` относителен узла); узел не в
                // раскладке → `(0.0, 0.0)`, событие всё равно доставляется.
                let Some(window) = self.devtools_window_mut() else {
                    let _ = response_tx.send(false);
                    return;
                };
                let (x, y) = window
                    .layout
                    .as_ref()
                    .and_then(|l| l.node(&key))
                    .map(|n| (n.rect.w / 2.0, n.rect.h / 2.0))
                    .unwrap_or((0.0, 0.0));
                let event = DomEvent::Mousemove { x, y };
                let handled = window.component.dispatch(&key, event.clone())
                    || window.component.dispatch_vmodel(&key, &event)
                    || window.dispatch_custom_nearest(&key, &event)
                    || window.component.invoke_handler(&key, event.clone());
                if handled {
                    window.invalidate();
                }
                let _ = response_tx.send(handled);
            }
            // ТЗ 0.23.0: Wheel — прокрутка узла (или ближайшего
            // прокручиваемого предка) с доставкой `Event::Scroll` узлу и
            // предкам. Узел ищется в раскладке по ключу; прокручиваемость —
            // через `first_scrollable` (корень не считается). Положительная
            // дельта — вниз/вправо; при клампе ответ всё равно `ok`.
            crate::devtools::DevToolsCommand::Wheel {
                key,
                dx,
                dy,
                response_tx,
            } => {
                let Some(window) = self.devtools_window_mut() else {
                    let _ = response_tx.send(Some("unknown key".to_owned()));
                    return;
                };
                // Разрешение цели до mut-операций: заимствование
                // `window.layout` должно завершиться до `apply_wheel`.
                let response = match wheel_target(window.layout.as_ref(), &key) {
                    Err(WheelTargetError::UnknownKey) => "unknown key".to_owned(),
                    Err(WheelTargetError::NotScrollable) => "not scrollable".to_owned(),
                    Ok(_) => {
                        if let Some(info) = window.apply_wheel(&key, dx, dy) {
                            window.deliver_scroll(&key, info);
                            window.invalidate();
                        }
                        "ok".to_owned()
                    }
                };
                let _ = response_tx.send(Some(response));
            }
            // ТЗ PHASE3-04: Shutdown — реальное завершение приложения происходит
            // в `window/events.rs` (`event_loop.exit()`), до попадания сюда.
            // Эта ветка защитная (no-op): если команда каким-то образом
            // дошла до обработчика команд — ничего не делаем.
            crate::devtools::DevToolsCommand::Shutdown => {}
        }
    }
}

/// Разрешает цель команды DevTools `WHEEL` по раскладке: сам узел или
/// ближайший прокручиваемый предок (корень не учитывается).
///
/// Если раскладки ещё нет (окно не расложено) — цель считается неизвестной,
/// чтобы ответ был единообразным с `unknown key`.
#[cfg(all(feature = "devtools", feature = "async-runtime"))]
pub(super) fn wheel_target<'a>(
    layout: Option<&'a Layout>,
    key: &str,
) -> Result<&'a PlacedNode, WheelTargetError> {
    match layout {
        Some(layout) => resolve_wheel_target(layout, key),
        None => Err(WheelTargetError::UnknownKey),
    }
}

#[cfg(all(feature = "devtools", feature = "async-runtime", test))]
mod tests {
    use super::WheelTargetError;
    use super::wheel_target;
    use light_vdom::layout::{Layout, TextMetrics};
    use light_vdom::{NodeKind, Overflow, Size, Style, VElement};

    /// Метрики заглушка: знак шириной 8px, высота строки 16px.
    struct StubMetrics;

    impl TextMetrics for StubMetrics {
        fn measure(&self, text: &str, _size: f32) -> (f32, f32) {
            (text.chars().count() as f32 * 8.0, 16.0)
        }
    }

    /// Раскладка: колонка «row-1.0» без скролла и прокручиваемая «scroll-pane»
    /// (контент 8 строк выше высоты контейнера — вертикальное переполнение:
    /// 8*16 + 7*6 = 170px > 100px).
    fn scroll_fixture() -> VElement {
        let row = VElement::container(
            "row-1.0",
            NodeKind::Column,
            vec![VElement::leaf(
                "row-1.0.0",
                NodeKind::Text {
                    content: "Ряд".to_owned(),
                },
            )],
        );
        let lines = vec![
            VElement::leaf(
                "inner.0",
                NodeKind::Text {
                    content: "Линия".to_owned(),
                },
            ),
            VElement::leaf(
                "inner.1",
                NodeKind::Text {
                    content: "Линия".to_owned(),
                },
            ),
            VElement::leaf(
                "inner.2",
                NodeKind::Text {
                    content: "Линия".to_owned(),
                },
            ),
            VElement::leaf(
                "inner.3",
                NodeKind::Text {
                    content: "Линия".to_owned(),
                },
            ),
            VElement::leaf(
                "inner.4",
                NodeKind::Text {
                    content: "Линия".to_owned(),
                },
            ),
            VElement::leaf(
                "inner.5",
                NodeKind::Text {
                    content: "Линия".to_owned(),
                },
            ),
            VElement::leaf(
                "inner.6",
                NodeKind::Text {
                    content: "Линия".to_owned(),
                },
            ),
            VElement::leaf(
                "inner.7",
                NodeKind::Text {
                    content: "Линия".to_owned(),
                },
            ),
        ];
        let inner = VElement::container("inner", NodeKind::Column, lines);
        let mut pane = VElement::container("scroll-pane", NodeKind::Column, vec![inner]);
        pane.style = Style {
            width: Size::Px(200.0),
            height: Size::Px(100.0),
            overflow_y: Overflow::Auto,
            ..Style::default()
        };
        VElement::container("", NodeKind::Window, vec![row, pane])
    }

    /// ТЗ 0.23.0: ответ DevTools-команды `WHEEL` по раскладке: без раскладки
    /// и для неизвестного ключа — `UnknownKey`, для узла без прокручиваемых
    /// предков — `NotScrollable`, иначе — целевой узел.
    #[test]
    fn wheel_target_resolution() {
        // Без раскладки — неизвестный ключ.
        assert!(matches!(
            wheel_target(None, "scroll-pane"),
            Err(WheelTargetError::UnknownKey)
        ));

        let layout = Layout::build(&scroll_fixture(), (480.0, 320.0), &StubMetrics);
        // Неизвестный ключ.
        assert!(matches!(
            wheel_target(Some(&layout), "missing"),
            Err(WheelTargetError::UnknownKey)
        ));
        // Узел без прокручиваемых предков (корень не учитывается).
        assert!(matches!(
            wheel_target(Some(&layout), "row-1.0"),
            Err(WheelTargetError::NotScrollable)
        ));
        // Колонка без переполнения, но с прокручиваемым предком — в предок.
        assert_eq!(
            wheel_target(Some(&layout), "inner").ok().map(|n| n.key),
            Some("scroll-pane")
        );
        // Прокручиваемый контейнер — найден.
        assert_eq!(
            wheel_target(Some(&layout), "scroll-pane")
                .ok()
                .map(|n| n.key),
            Some("scroll-pane")
        );
        // Непрокручиваемый узел внутри контейнера — разрешается в контейнер.
        assert_eq!(
            wheel_target(Some(&layout), "inner.0").ok().map(|n| n.key),
            Some("scroll-pane")
        );
    }
}
