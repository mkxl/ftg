use crate::{
    buffer_map::BufferMap, command::Command, config::Config, tabs_view_state::TabsViewState, view::View,
    window_render_state::WindowRenderState,
};
use anyhow::Error as AnyhowError;
use camino::Utf8PathBuf;
use crossterm::event::{Event as CrosstermEvent, KeyCode, KeyEvent, MouseEvent};
use derive_more::Constructor;
use futures::SinkExt;
use mkutils::{Direction, KeyMap, KeyMapState, Output, PointU16, ScrollView, Socket, Terminal, Utils};
#[cfg(test)]
use std::time::Instant;
use std::{io::Error as IoError, ops::BitOrAssign};
use ulid::Ulid;

#[derive(Clone, Copy)]
enum ViewAction<'a> {
    Update(fn(&mut View<'a>)),
    Scroll(Direction, usize),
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
    pub all_windows_should_be_redrawn: bool,
}

pub struct Window {
    window_id: Ulid,
    socket: Socket,
    terminal: Terminal,
    terminal_size: PointU16,
    pending_terminal_size: Option<PointU16>,
    key_map_state: KeyMapState<Command>,
    tabs_view_state: TabsViewState,
    window_render_state: WindowRenderState,
    should_be_redrawn: bool,
}

impl Window {
    const FORCE_TERMINAL_FULL_REDRAWS: bool = false;
    const INITIAL_SHOULD_BE_REDRAWN: bool = true;
    const MOUSE_EVENT_SCROLL_COUNT: usize = 1;

    pub fn new(socket: Socket, screen_size: PointU16, key_map: &KeyMap<Command>) -> Result<Self, IoError> {
        let window_id = Ulid::new();
        let terminal = Terminal::new(screen_size, Self::FORCE_TERMINAL_FULL_REDRAWS)?;
        let terminal_size = screen_size;
        let pending_terminal_size = None;
        let key_map_state = KeyMapState::new(key_map);
        let tabs_view_state = TabsViewState::new();
        let window_render_state = WindowRenderState::default();
        let should_be_redrawn = Self::INITIAL_SHOULD_BE_REDRAWN;
        let window = Self {
            window_id,
            socket,
            terminal,
            terminal_size,
            pending_terminal_size,
            key_map_state,
            tabs_view_state,
            window_render_state,
            should_be_redrawn,
        };

        window.ok()
    }

    pub const fn window_id(&self) -> Ulid {
        self.window_id
    }

    pub const fn logs_view_is_visible(&self) -> bool {
        self.window_render_state.logs_view_is_visible()
    }

    pub fn push(&mut self, buffer_id: Ulid, abs_filepath: Option<Utf8PathBuf>) {
        self.tabs_view_state.push(buffer_id, abs_filepath);
        self.mark_should_be_redrawn();
    }

    pub fn mark_should_be_redrawn(&mut self) {
        self.should_be_redrawn.set_true();
    }

    fn unmark_should_be_redrawn(&mut self) {
        self.should_be_redrawn.set_false();
    }

    fn apply_pending_terminal_resize(&mut self) -> Result<(), IoError> {
        // NOTE-803f31: using [self.termianl_size.update(pending_terminal_size)] in the if condition would cache the
        // new size even if [self.terminal.resize()] fails and isn't actually resized
        if let Some(pending_terminal_size) = self.pending_terminal_size.take()
            && self.terminal_size != pending_terminal_size
        {
            self.terminal.resize(pending_terminal_size.x, pending_terminal_size.y)?;
            self.terminal_size.assign(pending_terminal_size);
            self.mark_should_be_redrawn();
        }

        ().ok()
    }

    fn on_view_action<'a>(
        &'a mut self,
        config: &'a Config,
        buffer_map: &'a mut BufferMap,
        view_action: ViewAction<'a>,
    ) -> Result<(), AnyhowError> {
        let Some(mut view) = self.tabs_view_state.active_view_mut(buffer_map, config)? else { return ().ok() };

        match view_action {
            ViewAction::Update(update_view) => update_view(view.ref_mut()),
            ViewAction::Scroll(direction, scroll_count) => {
                let terminal_size = self.pending_terminal_size.unwrap_or(self.terminal_size);
                let buffer_area = self
                    .window_render_state
                    .get_buffer_area(config, &view, terminal_size.ratatui_rect());

                view.update_scroll_view_state(buffer_area);
                view.scroll_view_state_mut().scroll(direction, scroll_count);
            }
        }

        // NOTE: can't use [self.mark_should_be_redrawn()] due to borrow issues
        self.should_be_redrawn.set_true();

        ().ok()
    }

    #[expect(clippy::unused_async)]
    async fn on_command(
        &mut self,
        config: &Config,
        buffer_map: &mut BufferMap,
        command: Command,
        should_redraw_all_windows: &mut bool,
    ) -> Output<(), AnyhowError> {
        should_redraw_all_windows.bitor_assign(command.is_delete());
        self.mark_should_be_redrawn();

        let view_action = match command {
            Command::Quit => return Output::EndOk,
            Command::MoveBackward => ViewAction::Update(View::move_backward),
            Command::MoveForward => ViewAction::Update(View::move_forward),
            Command::MoveUp => ViewAction::Update(View::move_up),
            Command::MoveDown => ViewAction::Update(View::move_down),
            Command::Delete => ViewAction::Update(View::delete),
            Command::ScrollRight(count) => ViewAction::Scroll(Direction::Right, count),
            Command::ScrollLeft(count) => ViewAction::Scroll(Direction::Left, count),
            Command::ScrollUp(count) => ViewAction::Scroll(Direction::Up, count),
            Command::ScrollDown(count) => ViewAction::Scroll(Direction::Down, count),
            Command::ToggleStatusBar => return self.window_render_state.toggle_status_bar().output_ok(),
            Command::ToggleGutter => return self.window_render_state.toggle_gutter().output_ok(),
            Command::ToggleTabs => return self.window_render_state.toggle_tabs().output_ok(),
            Command::ToggleLogs => return self.window_render_state.toggle_logs().output_ok(),
            Command::NextTab => return self.tabs_view_state.cycle_next().output_ok(),
            Command::PrevTab => return self.tabs_view_state.cycle_prev().output_ok(),
        };

        self.on_view_action(config, buffer_map, view_action).into()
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
        self.mark_should_be_redrawn();

        ().output_ok()
    }

    async fn on_key_event(
        &mut self,
        config: &Config,
        buffer_map: &mut BufferMap,
        key_event: KeyEvent,
        should_redraw_all_windows: &mut bool,
    ) -> Output<(), AnyhowError> {
        // TODO: remove at some point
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
    ) -> Result<(), AnyhowError> {
        let Some(direction) = Direction::from_mouse_event_kind(mouse_event.kind) else { return ().ok() };
        let position = (mouse_event.column, mouse_event.row).into();
        let latest_window_area_set = self.window_render_state.latest_window_area_set();

        if latest_window_area_set.tabs.contains(position) {
            self.tabs_view_state.get_tabs_view(config).scroll(direction);
            self.mark_should_be_redrawn();
        } else if latest_window_area_set.view.contains(position) {
            let view_action = ViewAction::Scroll(direction, Self::MOUSE_EVENT_SCROLL_COUNT);

            self.on_view_action(config, buffer_map, view_action)?;
        }

        ().ok()
    }

    fn on_resize(&mut self, num_cols: u16, num_rows: u16) {
        self.pending_terminal_size = PointU16::new(num_cols, num_rows).some();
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
                self.on_key_event(config, buffer_map, key_event, should_redraw_all_windows)
                    .await
            }
            CrosstermEvent::Mouse(mouse_event) => self.on_mouse_event(mouse_event, buffer_map, config)?.output_ok(),
            CrosstermEvent::Resize(num_cols, num_rows) => self.on_resize(num_cols, num_rows).output_ok(),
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
        }

        self.apply_pending_terminal_resize()?;

        if self.should_be_redrawn || self.window_render_state.scroll_bar_hide_time_has_happened() {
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

            self.unmark_should_be_redrawn();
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
    pub const fn tabs_view_state(&self) -> &TabsViewState {
        &self.tabs_view_state
    }

    #[cfg(test)]
    pub const fn terminal_size(&self) -> PointU16 {
        self.terminal_size
    }

    #[cfg(test)]
    pub const fn should_be_redrawn(&self) -> bool {
        self.should_be_redrawn
    }

    #[cfg(test)]
    pub const fn scroll_bar_hide_time(&self) -> Option<Instant> {
        self.window_render_state.scroll_bar_hide_time()
    }
}
