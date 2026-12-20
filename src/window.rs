use crate::{
    buffer_map::BufferMap, command::Command, config::Config, tabs_view_state::TabsViewState, view_state::ViewState,
    window_render_state::WindowRenderState,
};
use anyhow::Error as AnyhowError;
use camino::Utf8PathBuf;
use crossterm::event::{Event as CrosstermEvent, KeyCode, KeyEvent, MouseEvent};
use derive_more::Constructor;
use futures::SinkExt;
use mkutils::{KeyMap, KeyMapState, Output, PointU16, ScrollView, Socket, Terminal, Utils};
use std::{
    io::Error as IoError,
    ops::BitOrAssign,
    time::{Duration, Instant},
};
use ulid::Ulid;

macro_rules! execute {
    ($self:expr, $buffer_map:expr, $config:expr, $($expr:tt)*) => {
        $self
            .tabs_view_state
            .active_view_mut($buffer_map, $config)?
            .as_mut()
            .map(|view| view.$($expr)*)
            .unit()
            .output_ok()
    };
}

#[derive(Constructor)]
pub struct WindowCrosstermEvent {
    pub window_id: Ulid,
    pub crossterm_event: Output<CrosstermEvent, AnyhowError>,
}

#[derive(Constructor)]
pub struct WindowOutput {
    pub window_id: Ulid,
    pub unit_output: Output<(), AnyhowError>,
    // NOTE: edits request a redraw for all windows because they may share the buffer;
    // scrolling only redraws the originating window and leaves this flag unset
    pub should_redraw_all_windows: bool,
}

pub struct Window {
    window_id: Ulid,
    socket: Socket,
    terminal: Terminal,
    terminal_size: PointU16,
    key_map_state: KeyMapState<Command>,
    tabs_view_state: TabsViewState,
    window_render_state: WindowRenderState,
    pending_terminal_size: Option<PointU16>,
    redraw_requested: bool,
    scroll_bar_redraw_time: Option<Instant>,
}

impl Window {
    const FORCE_TERMINAL_FULL_REDRAWS: bool = false;
    const INITIAL_REDRAW_REQUESTED: bool = true;

    pub fn new(socket: Socket, screen_size: PointU16, key_map: &KeyMap<Command>) -> Result<Self, IoError> {
        let window_id = Ulid::new();
        let terminal = Terminal::new(screen_size, Self::FORCE_TERMINAL_FULL_REDRAWS)?;
        let terminal_size = screen_size;
        let key_map_state = KeyMapState::new(key_map);
        let tabs_view_state = TabsViewState::new();
        let window_render_state = WindowRenderState::default();
        let pending_terminal_size = None;
        let redraw_requested = Self::INITIAL_REDRAW_REQUESTED;
        let scroll_bar_redraw_time = None;
        let window = Self {
            window_id,
            socket,
            terminal,
            terminal_size,
            key_map_state,
            tabs_view_state,
            window_render_state,
            pending_terminal_size,
            redraw_requested,
            scroll_bar_redraw_time,
        };

        window.ok()
    }

    pub const fn window_id(&self) -> Ulid {
        self.window_id
    }

    pub const fn is_showing_logs(&self) -> bool {
        self.window_render_state.is_showing_logs()
    }

    pub fn push(&mut self, buffer_id: Ulid, abs_filepath: Option<Utf8PathBuf>) {
        self.tabs_view_state.push(buffer_id, abs_filepath);
        self.request_redraw();
    }

    pub fn request_redraw(&mut self) {
        self.redraw_requested.set_true();
    }

    fn defer_scroll_bar_redraw_time(&mut self) {
        self.scroll_bar_redraw_time = ViewState::RENDER_SCROLL_BARS_TIMEOUT.map(Duration::from_now);
    }

    fn apply_pending_terminal_resize(&mut self) -> Result<(), IoError> {
        let Some(pending_terminal_size) = self.pending_terminal_size.take() else { return ().ok() };

        if self.terminal_size.into_pair() != pending_terminal_size.into_pair() {
            self.terminal.resize(pending_terminal_size.x, pending_terminal_size.y)?;
            self.terminal_size.assign(pending_terminal_size);
            self.request_redraw();
        }

        ().ok()
    }

    #[expect(clippy::unused_async, clippy::unused_async_trait_impl)]
    async fn on_command(
        &mut self,
        config: &Config,
        buffer_map: &mut BufferMap,
        command: Command,
        should_redraw_all_windows: &mut bool,
    ) -> Output<(), AnyhowError> {
        let should_defer_scroll_bar_redraw_time = command.is_scroll();

        should_redraw_all_windows.bitor_assign(command.is_delete());

        let unit_output = match command {
            Command::Quit => Output::EndOk,
            Command::MoveBackward => execute!(self, buffer_map, config, move_backward()),
            Command::MoveForward => execute!(self, buffer_map, config, move_forward()),
            Command::MoveUp => execute!(self, buffer_map, config, move_up()),
            Command::MoveDown => execute!(self, buffer_map, config, move_down()),
            Command::ScrollRight(count) => {
                execute!(self, buffer_map, config, scroll_view_state_mut().scroll_right(count))
            }
            Command::ScrollLeft(count) => {
                execute!(self, buffer_map, config, scroll_view_state_mut().scroll_left(count))
            }
            Command::ScrollUp(count) => {
                execute!(self, buffer_map, config, scroll_view_state_mut().scroll_up(count))
            }
            Command::ScrollDown(count) => {
                execute!(self, buffer_map, config, scroll_view_state_mut().scroll_down(count))
            }
            Command::Delete => execute!(self, buffer_map, config, delete()),
            Command::ToggleStatusBar => self.window_render_state.toggle_status_bar().output_ok(),
            Command::ToggleGutter => self.window_render_state.toggle_gutter().output_ok(),
            Command::ToggleTabs => self.window_render_state.toggle_tabs().output_ok(),
            Command::ToggleLogs => self.window_render_state.toggle_logs().output_ok(),
            Command::NextTab => self.tabs_view_state.cycle_next().output_ok(),
            Command::PrevTab => self.tabs_view_state.cycle_prev().output_ok(),
        };

        if should_defer_scroll_bar_redraw_time {
            self.defer_scroll_bar_redraw_time();
        }

        unit_output
    }

    fn on_input(
        &mut self,
        buffer_map: &mut BufferMap,
        config: &Config,
        key_event: KeyEvent,
        should_redraw_all_windows: &mut bool,
    ) -> Output<(), AnyhowError> {
        let Some(mut view) = self.tabs_view_state.active_view_mut(buffer_map, config)? else { return ().output_ok() };
        let KeyCode::Char(character) = key_event.code else { return ().output_ok() };

        view.replace(&character.to_string());
        should_redraw_all_windows.set_true();

        ().output_ok()
    }

    async fn on_key_event(
        &mut self,
        config: &Config,
        buffer_map: &mut BufferMap,
        key_event: KeyEvent,
        should_redraw_all_windows: &mut bool,
    ) -> Output<(), AnyhowError> {
        tracing::info!(?key_event);

        // TODO-9c5d7d: resolve [command.clone()]
        if let Some(command) = self.key_map_state.on_key_event(&config.key_map, key_event) {
            self.on_command(config, buffer_map, command.clone(), should_redraw_all_windows)
                .await
        } else {
            self.on_input(buffer_map, config, key_event, should_redraw_all_windows)
        }
    }

    fn on_mouse_event(
        &mut self,
        mouse_event: MouseEvent,
        buffer_map: &mut BufferMap,
        config: &Config,
    ) -> Result<bool, AnyhowError> {
        if !mouse_event.kind.is_scroll() {
            return false.ok();
        }

        let position = (mouse_event.column, mouse_event.row).into();
        let latest_window_area_set = self.window_render_state.latest_window_area_set();
        let did_handle_scroll = if latest_window_area_set.tabs.contains(position) {
            self.tabs_view_state
                .get_tabs_view(config)
                .on_mouse_event(mouse_event)
                .with(true)
        } else if latest_window_area_set.view.contains(position)
            && let Some(mut active_view) = self.tabs_view_state.active_view_mut(buffer_map, config)?
        {
            active_view.on_mouse_event(mouse_event).with(true)
        } else {
            false
        };

        did_handle_scroll.ok()
    }

    pub async fn on_crossterm_event(
        &mut self,
        config: &Config,
        buffer_map: &mut BufferMap,
        crossterm_event: CrosstermEvent,
        should_redraw_all_windows: &mut bool,
    ) -> Output<(), AnyhowError> {
        match crossterm_event {
            CrosstermEvent::Key(key_event) => {
                let unit_output = self
                    .on_key_event(config, buffer_map, key_event, should_redraw_all_windows)
                    .await;

                self.request_redraw();

                unit_output
            }
            CrosstermEvent::Mouse(mouse_event) => {
                if self.on_mouse_event(mouse_event, buffer_map, config)? {
                    self.request_redraw();
                    self.defer_scroll_bar_redraw_time();
                }

                ().output_ok()
            }
            CrosstermEvent::Resize(num_cols, num_rows) => {
                self.pending_terminal_size = PointU16::new(num_cols, num_rows).some();

                ().output_ok()
            }
            _crossterm_event => ().output_ok(),
        }
    }

    pub async fn next_window_crossterm_event(&mut self) -> WindowCrosstermEvent {
        WindowCrosstermEvent::new(self.window_id, self.socket.recv().await)
    }

    pub async fn on_tick_impl(
        &mut self,
        config: &Config,
        buffer_map: &mut BufferMap,
        latest_logs: &[String],
        should_redraw_all_windows: &mut bool,
    ) -> Output<(), AnyhowError> {
        // TODO-9c5d7d
        if let Some(command) = self.key_map_state.on_tick(&config.key_map) {
            self.on_command(config, buffer_map, command.clone(), should_redraw_all_windows)
                .await?;
            self.request_redraw();
        }

        self.apply_pending_terminal_resize()?;

        let scroll_bar_redraw_time_has_happened = self.scroll_bar_redraw_time.is_some_and(Instant::has_happened);

        if self.redraw_requested || scroll_bar_redraw_time_has_happened {
            let bytes = self.window_render_state.draw(
                config,
                buffer_map,
                latest_logs,
                self.tabs_view_state.ref_mut(),
                self.terminal.ref_mut(),
            )?;

            if !bytes.is_empty() {
                self.socket.send(bytes).await?;
            }

            self.redraw_requested.set_false();

            if scroll_bar_redraw_time_has_happened {
                self.scroll_bar_redraw_time.set_none();
            }
        }

        ().output_ok()
    }

    pub async fn on_tick(
        &mut self,
        config: &Config,
        buffer_map: &mut BufferMap,
        latest_logs: &[String],
    ) -> WindowOutput {
        let mut should_redraw_all_windows = false;
        let unit_output = self
            .on_tick_impl(config, buffer_map, latest_logs, should_redraw_all_windows.ref_mut())
            .await;

        WindowOutput::new(self.window_id, unit_output, should_redraw_all_windows)
    }

    #[cfg(test)]
    pub const fn terminal_size(&self) -> PointU16 {
        self.terminal_size
    }

    #[cfg(test)]
    pub const fn redraw_requested(&self) -> bool {
        self.redraw_requested
    }

    #[cfg(test)]
    pub const fn has_scroll_bar_redraw_time(&self) -> bool {
        self.scroll_bar_redraw_time.is_some()
    }
}
