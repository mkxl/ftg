use crate::{
    buffer_map::BufferMap,
    config::Config,
    window::{Window, WindowCrosstermEvent, WindowOutput},
};
use mkutils::Utils;
use std::collections::{HashMap, HashSet};
use ulid::Ulid;

#[derive(Default)]
pub struct WindowMap {
    window_map: HashMap<Ulid, Window>,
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

    pub fn remove(&mut self, window_id: &Ulid, buffers: &mut BufferMap) {
        self.window_map.remove(window_id);

        let used = self
            .window_map
            .values()
            .flat_map(Window::buffer_ids)
            .collect::<HashSet<_>>();

        buffers.retain_used(&used);
    }

    pub fn any_logs_view_is_visible(&self) -> bool {
        self.window_map.values().any(Window::logs_view_is_visible)
    }

    pub fn mark_all_windows_should_be_redrawn(&mut self) {
        self.window_map.values_mut().for_each(Window::mark_should_be_redrawn);
    }

    pub fn mark_all_windows_with_logs_should_be_redrawn(&mut self) {
        // NOTE: [Window::logs_view_is_visible] can't be used in [filter()] as [filter()] passes [&&mut Window]
        self.window_map
            .values_mut()
            .filter(|window| window.logs_view_is_visible())
            .for_each(Window::mark_should_be_redrawn);
    }

    pub async fn next_window_crossterm_event(&mut self) -> WindowCrosstermEvent {
        self.window_map
            .values_mut()
            .map(Window::next_window_crossterm_event)
            .select_all()
            .await
    }

    pub async fn on_tick(
        &mut self,
        config: &Config,
        buffer_map: &mut BufferMap,
        latest_logs: &[String],
    ) -> Vec<WindowOutput> {
        self.window_map
            .values_mut()
            .stream()
            .then_collect(async |window| window.on_tick(config, buffer_map, latest_logs).await)
            .await
    }
}
