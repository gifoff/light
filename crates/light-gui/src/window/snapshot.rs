//! Сборка снимка DevTools на уровне приложения (ТЗ 0.25.0 S2.2).
//!
//! Основной путь: `App` собирает [`SnapshotBuilder`] для активного окна
//! (или корневого fallback), добавляет список **всех** окон приложения,
//! a11y-фокус/журналы и пропатченное дерево. `SNAPSHOT`/`TREE`/`FIND`/
//! `LAYOUT` используют один и тот же builder.

use light_vdom::window_backend::{WindowToken, active_window};
use winit::window::WindowId;

use super::app::App;
use super::state::WindowState;
use crate::devtools::{A11ySnapshot, RectJson, SnapshotBuilder, WindowInfo, WindowTarget};

impl WindowState {
    /// Эффективный ключ фокуса окна: `a11y_focus` (если есть фича) или `focused`.
    pub(super) fn effective_focus(&self) -> Option<String> {
        #[cfg(feature = "a11y-winit")]
        {
            self.a11y_focus.clone().or_else(|| self.focused.clone())
        }
        #[cfg(not(feature = "a11y-winit"))]
        {
            self.focused.clone()
        }
    }

    /// Описание окна для `windows`-списка снимка.
    ///
    /// `rect` — клиентская область в **физических пикселях** (как layout-ректы;
    /// `width`/`height` из `WindowState` — `inner_size()` winit).
    pub(super) fn snapshot_window_info(&self, active: WindowToken) -> WindowInfo {
        WindowInfo {
            id: self.token as u32,
            active: self.token == active,
            rect: RectJson {
                x: 0.0,
                y: 0.0,
                w: self.width as f32,
                h: self.height as f32,
            },
        }
    }

    /// Снимок доступности окна: фокус + кольцевые журналы.
    pub(super) fn a11y_snapshot(&self) -> A11ySnapshot {
        A11ySnapshot::from_journals(self.effective_focus())
    }
}

impl App {
    /// Persistent DevTools active token when it still maps to an existing
    /// window; otherwise falls back to the volatile event token.
    fn resolved_devtools_active(&self) -> WindowToken {
        let explicit = self.devtools_active.filter(|token| {
            self.tokens
                .get(token)
                .is_some_and(|id| self.windows.contains_key(id))
        });
        super::app::resolve_devtools_active(explicit, active_window())
    }

    /// Окно, к которому адресуются команды DevTools: активное, иначе корневое.
    pub(super) fn devtools_window_id(&self) -> Option<WindowId> {
        let active = self.resolved_devtools_active();
        self.tokens
            .get(&active)
            .copied()
            .filter(|id| self.windows.contains_key(id))
            .or_else(|| {
                self.windows
                    .iter()
                    .find(|(_, window)| window.parent.is_none())
                    .map(|(id, _)| *id)
            })
    }

    /// Единый резолв окна-цели DevTools (ТЗ 0.25.0 S2.3).
    ///
    /// `Some(target)` — окно с токеном `target` через `App::tokens` **без
    /// fallback** (неизвестный id → `None`, команда не уходит в другое окно);
    /// `None` — прежняя логика активного/корневого окна
    /// ([`Self::devtools_window_id`]).
    pub(super) fn window_for_target(&self, target: Option<WindowTarget>) -> Option<WindowId> {
        match target {
            Some(target) => {
                let id = self.tokens.get(&target.token()).copied()?;
                self.windows.contains_key(&id).then_some(id)
            }
            None => self.devtools_window_id(),
        }
    }

    /// Список окон приложения для команды `WINDOWS` (тот же формат и
    /// сортировка по `id`, что `windows` в снимке S2.2).
    pub(super) fn windows_info(&self) -> Vec<WindowInfo> {
        let active = self.resolved_devtools_active();
        let mut windows: Vec<WindowInfo> = self
            .windows
            .values()
            .map(|state| state.snapshot_window_info(active))
            .collect();
        windows.sort_by_key(|info| info.id);
        windows
    }

    /// Строит [`SnapshotBuilder`] для окна `id` (общий путь для `SNAPSHOT`/
    /// `TREE`/`FIND`/`LAYOUT`): свежий рендер, overrides+validation, состояние,
    /// раскладка, все окна приложения и a11y-журнал.
    pub(super) fn snapshot_builder_for(&self, id: WindowId) -> Option<SnapshotBuilder<'_>> {
        let window = self.windows.get(&id)?;
        let windows = self.windows_info();
        Some(
            SnapshotBuilder::new(window.token as u32, window.component.render())
                .with_validation(&window.validation)
                .with_overrides(&window.resized)
                .with_state(window.component.inspect_state())
                .with_layout(window.layout.as_ref())
                .with_windows(windows)
                .with_a11y(Some(window.a11y_snapshot())),
        )
    }

    /// [`SnapshotBuilder`] для активного (или корневого fallback) окна.
    pub(super) fn active_snapshot_builder(&self) -> Option<SnapshotBuilder<'_>> {
        let id = self.devtools_window_id()?;
        self.snapshot_builder_for(id)
    }

    /// Пересобирает и сохраняет последний снимок DevTools (`LATEST_SNAPSHOT`).
    pub(super) fn update_devtools_snapshot(&self) {
        let Some(snapshot) = self.active_snapshot_builder().map(SnapshotBuilder::build) else {
            return;
        };
        let Ok(json) = serde_json::to_string(&snapshot) else {
            return;
        };
        crate::devtools::update_latest_snapshot(json);
    }
}
