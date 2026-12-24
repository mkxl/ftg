use crate::{
    buffer_map::BufferMap,
    config::Config,
    latest_logs::LatestLogs,
    window::{Window, WindowCrosstermEvent, WindowOutput},
};
use anyhow::Error as AnyhowError;
use mkutils::{LogStore, Utils};
use std::collections::HashMap;
use ulid::Ulid;

#[derive(Default)]
pub struct WindowMap {
    window_map: HashMap<Ulid, Window>,
    latest_logs: LatestLogs,
}

impl WindowMap {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get_mut(&mut self, window_id: &Ulid) -> Option<&mut Window> {
        self.window_map.get_mut(window_id)
    }

    pub fn insert(&mut self, window: Window) {
        self.window_map.insert(window.window_id(), window);
    }

    pub fn remove(&mut self, window_id: &Ulid) {
        self.window_map.remove(window_id);
    }

    pub fn mark_all_windows_should_be_redrawn(&mut self) {
        self.window_map.values_mut().for_each(Window::mark_should_be_redrawn);
    }

    pub async fn refresh_logs(&mut self, store: &LogStore) -> Result<(), AnyhowError> {
        if !self
            .window_map
            .values()
            .any(|window| window.logs_view_is_visible() || window.status_bar_is_visible())
        {
            return ().ok();
        }

        let entries = store.read().await?;

        if entries == self.latest_logs.entries {
            return ().ok();
        }

        let latest_logs = LatestLogs::new(entries);
        let status_changed = latest_logs.status != self.latest_logs.status;
        self.latest_logs = latest_logs;

        self.window_map
            .values_mut()
            .filter(|window| window.logs_view_is_visible() || (status_changed && window.status_bar_is_visible()))
            .for_each(Window::mark_should_be_redrawn);

        ().ok()
    }

    pub async fn next_window_crossterm_event(&mut self) -> WindowCrosstermEvent {
        self.window_map
            .values_mut()
            .map(Window::next_window_crossterm_event)
            .select_all()
            .await
    }

    pub async fn on_tick(&mut self, config: &Config, buffer_map: &mut BufferMap) -> Vec<WindowOutput> {
        self.window_map
            .values_mut()
            .stream()
            .then_collect(async |window| window.on_tick(config, buffer_map, &self.latest_logs).await)
            .await
    }
}
