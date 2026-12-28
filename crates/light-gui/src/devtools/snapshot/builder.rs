//! Builder снимка DevTools (ТЗ 0.25.0 S2.2): единая пошаговая сборка
//! [`DevToolsSnapshot`] из окна/компонента.
//!
//! Дерево снимка проходит те же модификаторы, что и кадр UI
//! (`apply_overrides` + `apply_validation` через [`crate::window::tree_patch`]),
//! поэтому `SNAPSHOT`/`TREE`/`FIND` видят одинаковое пропатченное дерево.

use light_vdom::VElement;
use light_vdom::component::Component;
use light_vdom::layout::Layout;

use super::{
    A11ySnapshot, DevToolsMetrics, DevToolsSnapshot, SNAPSHOT_SCHEMA_VERSION, WidgetsSnapshot,
    WindowInfo,
};

/// Пошаговый сборщик [`DevToolsSnapshot`].
pub struct SnapshotBuilder<'a> {
    window_token: u32,
    tree: VElement,
    state: serde_json::Value,
    layout: Option<&'a Layout>,
    windows: Vec<WindowInfo>,
    a11y: Option<A11ySnapshot>,
    metrics: Option<DevToolsMetrics>,
}

impl<'a> SnapshotBuilder<'a> {
    /// Начинает сборку из уже отрендеренного (и при необходимости
    /// пропатченного) дерева.
    pub fn new(window_token: u32, tree: VElement) -> Self {
        Self {
            window_token,
            tree,
            state: serde_json::Value::Null,
            layout: None,
            windows: Vec::new(),
            a11y: None,
            metrics: None,
        }
    }

    /// Сборка из компонента без окна (для [`super::capture_snapshot`]).
    pub fn from_component(window_token: u32, component: &dyn Component) -> Self {
        Self::new(window_token, component.render())
            .with_state(component.inspect_state())
            .with_a11y(Some(A11ySnapshot::from_journals(None)))
    }

    /// Задаёт состояние реактивных свойств компонента.
    pub fn with_state(mut self, state: serde_json::Value) -> Self {
        self.state = state;
        self
    }

    /// Задаёт раскладку окна (сериализуется при `build`).
    pub fn with_layout(mut self, layout: Option<&'a Layout>) -> Self {
        self.layout = layout;
        self
    }

    /// Задаёт список окон приложения.
    pub fn with_windows(mut self, windows: Vec<WindowInfo>) -> Self {
        self.windows = windows;
        self
    }

    /// Задаёт состояние доступности.
    pub fn with_a11y(mut self, a11y: Option<A11ySnapshot>) -> Self {
        self.a11y = a11y;
        self
    }

    /// Задаёт метрики производительности.
    pub fn with_metrics(mut self, metrics: Option<DevToolsMetrics>) -> Self {
        self.metrics = metrics;
        self
    }

    /// Применяет валидацию полей к дереву (общий путь с `redraw()`).
    #[cfg(feature = "window")]
    pub fn with_validation(
        mut self,
        validation: &std::collections::HashMap<String, String>,
    ) -> Self {
        crate::window::tree_patch::apply_validation(&mut self.tree, validation);
        self
    }

    /// Применяет сохранённые размеры полей к дереву (общий путь с `redraw()`).
    #[cfg(feature = "window")]
    pub fn with_overrides(
        mut self,
        resized: &std::collections::HashMap<&'static str, (f32, f32)>,
    ) -> Self {
        crate::window::tree_patch::apply_overrides(&mut self.tree, resized);
        self
    }

    /// Пропатченное дерево (для `TREE`/`FIND`/`LAYOUT`).
    pub fn tree(&self) -> &VElement {
        &self.tree
    }

    /// Раскладка, если была задана.
    pub fn layout(&self) -> Option<&'a Layout> {
        self.layout
    }

    /// Собирает итоговый [`DevToolsSnapshot`].
    pub fn build(self) -> DevToolsSnapshot {
        let widgets = Some(WidgetsSnapshot::from_tree(&self.tree));
        let layout = self
            .layout
            .map(|layout| crate::devtools::serialize_layout(layout, Some(&self.tree)));
        let vdom = self.tree.to_json();
        DevToolsSnapshot {
            window_token: self.window_token,
            vdom,
            state: self.state,
            layout,
            metrics: self.metrics,
            schema_version: SNAPSHOT_SCHEMA_VERSION,
            windows: self.windows,
            a11y: self.a11y,
            widgets,
        }
    }
}
