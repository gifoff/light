use super::app::App;
#[cfg(all(feature = "devtools", feature = "async-runtime"))]
use super::wheel::{WheelTargetError, resolve_wheel_target};
#[allow(unused_imports)]
use light_vdom::Event as DomEvent;
#[cfg(all(feature = "devtools", feature = "async-runtime"))]
use light_vdom::layout::{Layout, PlacedNode};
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

    /// Применяет команду инспектора DevTools ([`UserEvent::DevTools`]) к
    /// целевому окну (ТЗ 0.25.0 S2.3).
    ///
    /// Обёртка `Targeted` (`@<id> ...`) разворачивается здесь: все ветки
    /// ниже резолвят окно единым [`App::window_for_target`] (явный id — без
    /// fallback, без id — активное/корневое как раньше).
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
        let (target, cmd) = match cmd {
            crate::devtools::DevToolsCommand::Targeted { target, inner } => (Some(target), *inner),
            other => (None, other),
        };
        self.handle_targeted_devtools_command(target, cmd);
    }

    /// Обработчик команды с явной целью окна (см. [`Self::handle_devtools_command`]).
    #[allow(clippy::too_many_lines)]
    #[cfg(all(feature = "devtools", feature = "async-runtime"))]
    fn handle_targeted_devtools_command(
        &mut self,
        target: Option<crate::devtools::WindowTarget>,
        cmd: crate::devtools::DevToolsCommand,
    ) {
        match cmd {
            // Обёртка уже развёрнута в `handle_devtools_command` (защита от
            // вложенного `Targeted`).
            crate::devtools::DevToolsCommand::Targeted { inner, .. } => {
                self.handle_devtools_command(*inner);
            }
            // ТЗ 0.25.0 S2.3: список окон приложения (формат снимка S2.2).
            crate::devtools::DevToolsCommand::Windows { response_tx } => {
                let windows = self.windows_info();
                let json = serde_json::json!({ "windows": windows }).to_string();
                let _ = response_tx.send(Some(json));
            }
            // ТЗ 0.25.0 S2.3: сделать окно `<id>` активным.
            crate::devtools::DevToolsCommand::Focus {
                target: focus_target,
                response_tx,
            } => {
                let token = focus_target.token();
                let found = self
                    .tokens
                    .get(&token)
                    .copied()
                    .is_some_and(|id| self.windows.contains_key(&id));
                if found {
                    self.devtools_active = Some(token);
                    light_vdom::window_backend::set_active_window(token);
                }
                let _ = response_tx.send(found);
            }
            // ТЗ 0.25.0 S2.3: выбрать значение `<select>` тем же путём, что
            // реальный клик (`dispatch_checked` + `TextChange`, v-model).
            crate::devtools::DevToolsCommand::Select {
                key,
                value,
                response_tx,
            } => {
                let Some(id) = self.window_for_target(target) else {
                    let msg = if target.is_some() {
                        "error: unknown window"
                    } else {
                        "error: no active window"
                    };
                    let _ = response_tx.send(Some(msg.to_owned()));
                    return;
                };
                #[cfg(feature = "elements-select")]
                {
                    let validation = self
                        .snapshot_builder_for(id)
                        .map(|builder| {
                            crate::devtools::validate_select(builder.tree(), &key, &value)
                        })
                        .unwrap_or(Err(crate::devtools::SelectError::NotASelect));
                    if let Err(err) = validation {
                        let _ = response_tx.send(Some(err.wire_message().to_owned()));
                        return;
                    }
                    let Some(window) = self.windows.get_mut(&id) else {
                        let _ = response_tx.send(Some("error: unknown window".to_owned()));
                        return;
                    };
                    window.dispatch_checked(&key, DomEvent::TextChange(value));
                    window.invalidate();
                    let _ = response_tx.send(Some("ok:true".to_owned()));
                }
                #[cfg(not(feature = "elements-select"))]
                {
                    let _ = (id, &key, &value);
                    let _ = response_tx.send(Some("error: select not supported".to_owned()));
                }
            }
            crate::devtools::DevToolsCommand::Click { key, response_tx } => {
                // Целевое окно; если его нет, клик некуда применить и
                // отвечаем «не обработан».
                let Some(id) = self.window_for_target(target) else {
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
                let Some(id) = self.window_for_target(target) else {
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
                // Целевое окно; без цели — активное/корневое (как раньше),
                // с явным `@id` — без fallback.
                let Some(root_wid) = self.window_for_target(target) else {
                    return;
                };
                let Some(window) = self.windows.get(&root_wid) else {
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
                let Some(root_wid) = self.window_for_target(target) else {
                    let _ = response_tx.send(false);
                    return;
                };
                let Some(window) = self.windows.get(&root_wid) else {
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
                // Без цели перерисовываем все окна (прежнее поведение); с
                // явным `@id` — только целевое (неизвестное — no-op).
                match target {
                    Some(_) => {
                        if let Some(id) = self.window_for_target(target)
                            && let Some(window) = self.windows.get_mut(&id)
                        {
                            window.invalidate();
                        }
                    }
                    None => {
                        for window in self.windows.values_mut() {
                            window.invalidate();
                        }
                    }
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
                let Some(id) = self.window_for_target(target) else {
                    let msg = if target.is_some() {
                        "error: unknown window"
                    } else {
                        "error: no active window"
                    };
                    let _ = response_tx.send(Some(msg.to_owned()));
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
                    let _ = response_tx.send(Some(
                        "error: key not found or not a text field; use a handler or \
                         literal key=\"...\" from `light devtools find`/`tree` \
                         (positional .0.1 keys are not supported)"
                            .to_owned(),
                    ));
                    return;
                }
                // Фокусируем поле, заменяем содержимое, применяем через
                // commit_text (диспатчит TextChange и invalidates).
                let key_owned = key.clone();
                let before = window.editing.clone();
                window.snapshot_before_edit(&before);
                window.set_focused(Some(key_owned));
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
                let Some(id) = self.window_for_target(target) else {
                    let msg = if target.is_some() {
                        "error: unknown window"
                    } else {
                        "error: no active window"
                    };
                    let _ = response_tx.send(Some(msg.to_owned()));
                    return;
                };
                let Some(window) = self.windows.get_mut(&id) else {
                    let _ = response_tx.send(Some("error: no active window".to_owned()));
                    return;
                };
                // Разбираем имя ключа по единой таблице (`keys.rs`).
                // winit::KeyEvent в 0.30 имеет приватные поля и не
                // конструируется извне, поэтому семантику нажатия
                // воспроизводим напрямую (без построения KeyEvent).
                use winit::keyboard::NamedKey;
                let Some(named) = super::keys::named_key_from_str(&keyname) else {
                    let _ = response_tx.send(Some(format!("error: invalid key {keyname}")));
                    return;
                };
                // Фокус переключаем на указанный узел, если он существует.
                let was_focused = window.focused.as_deref() == Some(key.as_str());
                if window.layout.as_ref().and_then(|l| l.node(&key)).is_some() {
                    window.set_focused(Some(key.clone()));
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
                // `KeyInfo.key` — тот же формат, что даёт `key_info` реальному
                // `KeyEvent` (`format!("{named:?}")`: `Space`, `ArrowUp`, …).
                let mods = window.modifiers;
                let down = DomEvent::Keydown(super::keys::named_key_info(named, mods));
                window.dispatch(&focused_key, down);
                let up = DomEvent::Keyup(super::keys::named_key_info(named, mods));
                window.dispatch(&focused_key, up);
                // Space на текстовом поле: как реальная клавиатура, вставляем
                // пробел в буфер и коммитим через TextChange. На кнопках/
                // чекбоксах остаётся только Keydown/Keyup (встроенная
                // a11y-активация синтетическим KEY не воспроизводится).
                if named == NamedKey::Space {
                    let text_field = window
                        .tree
                        .as_ref()
                        .and_then(|tree| tree.get(&focused_key))
                        .and_then(|el| match &el.kind {
                            light_vdom::NodeKind::TextField {
                                value,
                                disabled: false,
                                ..
                            } => Some(value.clone()),
                            _ => None,
                        });
                    if let Some(value) = text_field {
                        if !was_focused {
                            window.editing = value;
                            window.caret = window.editing.chars().count();
                            window.anchor = None;
                        }
                        let before = window.editing.clone();
                        let caret = window.caret.min(window.editing.chars().count());
                        let mut chars: Vec<char> = window.editing.chars().collect();
                        chars.insert(caret, ' ');
                        window.editing = chars.into_iter().collect();
                        window.caret = caret + 1;
                        window.anchor = None;
                        if window.editing != before {
                            window.snapshot_before_edit(&before);
                        }
                        window.commit_text();
                        let _ = response_tx.send(Some("ok".to_owned()));
                        return;
                    }
                }
                window.invalidate();
                let _ = response_tx.send(Some("ok".to_owned()));
            }
            crate::devtools::DevToolsCommand::Tree { response_tx } => {
                // Единый путь SnapshotBuilder: свежий рендер + overrides +
                // validation (BUG-04) + attrs/options (S2.2).
                let Some(id) = self.window_for_target(target) else {
                    let msg = if target.is_some() {
                        "error: unknown window"
                    } else {
                        "null"
                    };
                    let _ = response_tx.send(Some(msg.to_owned()));
                    return;
                };
                let Some(builder) = self.snapshot_builder_for(id) else {
                    let _ = response_tx.send(Some("null".to_owned()));
                    return;
                };
                let json = crate::devtools::serialize_tree(builder.tree()).to_string();
                let _ = response_tx.send(Some(json));
            }
            crate::devtools::DevToolsCommand::LayoutCmd { response_tx } => {
                let Some(id) = self.window_for_target(target) else {
                    let msg = if target.is_some() {
                        "error: unknown window"
                    } else {
                        "null"
                    };
                    let _ = response_tx.send(Some(msg.to_owned()));
                    return;
                };
                let Some(builder) = self.snapshot_builder_for(id) else {
                    let _ = response_tx.send(Some("null".to_owned()));
                    return;
                };
                let json = match builder.layout() {
                    Some(layout) => {
                        crate::devtools::serialize_layout(layout, Some(builder.tree())).to_string()
                    }
                    None => "null".to_owned(),
                };
                let _ = response_tx.send(Some(json));
            }
            crate::devtools::DevToolsCommand::Find { query, response_tx } => {
                // TЗ 0.21.0: ищем по runtime-дереву (`Component::render()`),
                // теперь через общий SnapshotBuilder (overrides + validation).
                let Some(id) = self.window_for_target(target) else {
                    let msg = if target.is_some() {
                        "error: unknown window"
                    } else {
                        "null"
                    };
                    let _ = response_tx.send(Some(msg.to_owned()));
                    return;
                };
                let Some(builder) = self.snapshot_builder_for(id) else {
                    let _ = response_tx.send(Some("null".to_owned()));
                    return;
                };
                let result =
                    crate::devtools::find_element(builder.tree(), builder.layout(), &query);
                let json = result
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "null".to_owned());
                let _ = response_tx.send(Some(json));
            }
            crate::devtools::DevToolsCommand::Shot { response_tx } => {
                let Some(id) = self.window_for_target(target) else {
                    let msg = if target.is_some() {
                        "error: unknown window"
                    } else {
                        "error: no window"
                    };
                    let _ = response_tx.send(Some(msg.to_owned()));
                    return;
                };
                let Some(window) = self.windows.get_mut(&id) else {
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
                let Some(id) = self.window_for_target(target) else {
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
                let Some(id) = self.window_for_target(target) else {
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
                let Some(id) = self.window_for_target(target) else {
                    let _ = response_tx.send(false);
                    return;
                };
                let Some(window) = self.windows.get_mut(&id) else {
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
                let Some(id) = self.window_for_target(target) else {
                    let _ = response_tx.send(false);
                    return;
                };
                let Some(window) = self.windows.get_mut(&id) else {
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
                let Some(id) = self.window_for_target(target) else {
                    let _ = response_tx.send(false);
                    return;
                };
                let Some(window) = self.windows.get_mut(&id) else {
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
                let Some(id) = self.window_for_target(target) else {
                    let _ = response_tx.send(false);
                    return;
                };
                let Some(window) = self.windows.get_mut(&id) else {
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
                let Some(id) = self.window_for_target(target) else {
                    let msg = if target.is_some() {
                        "error: unknown window"
                    } else {
                        "unknown key"
                    };
                    let _ = response_tx.send(Some(msg.to_owned()));
                    return;
                };
                let Some(window) = self.windows.get_mut(&id) else {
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
