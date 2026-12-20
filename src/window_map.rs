use crate::{
    buffer_map::BufferMap,
    config::Config,
    window::{Window, WindowCrosstermEvent, WindowOutput},
};
use mkutils::Utils;
use std::collections::HashMap;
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

    pub fn remove(&mut self, window_id: &Ulid) {
        self.window_map.remove(window_id);
    }

    pub fn is_showing_logs(&self) -> bool {
        self.window_map.values().any(Window::is_showing_logs)
    }

    pub fn request_redraw(&mut self) {
        self.window_map.values_mut().for_each(Window::request_redraw);
    }

    pub fn request_redraw_for_logs(&mut self) {
        // NOTE: [Iterator::filter] borrows each item from [values_mut()], so the closure
        // receives [&&mut Window] while [Window::is_showing_logs] takes [&Window]
        self.window_map
            .values_mut()
            .filter(|window| window.is_showing_logs())
            .for_each(Window::request_redraw);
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
