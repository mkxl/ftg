use crate::{
    buffer_map::BufferMap,
    command::Command,
    command_palette::{CommandPalette, PaletteAction},
    config::Config,
    tabs_view_state::TabsViewState,
    window_render_state::WindowRenderState,
};
use anyhow::Error as AnyhowError;
use camino::Utf8PathBuf;
use crossterm::event::{Event as CrosstermEvent, KeyCode, KeyEvent, KeyEventKind, MouseEvent};
use derive_more::Constructor;
use futures::SinkExt;
use mkutils::{KeyMap, KeyMapState, Output, PointU16, ScrollView, Socket, Terminal, Utils};
#[cfg(test)]
use std::time::Instant;
use std::{io::Error as IoError, ops::BitOrAssign};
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

        match command {
            Command::OpenCommandPalette => {
                self.window_render_state.command_palette = CommandPalette::new(config).some();

                ().output_ok()
            }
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
        }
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

        if key_event.kind == KeyEventKind::Release {
            return ().output_ok();
        }

        if let Some(palette) = &mut self.window_render_state.command_palette {
            match palette.on_key_event(key_event) {
                PaletteAction::Ignore => (),
                PaletteAction::Redraw => self.mark_should_be_redrawn(),
                PaletteAction::Cancel => {
                    self.window_render_state.command_palette = None;
                    self.mark_should_be_redrawn();
                }
                PaletteAction::Execute(command) => {
                    self.window_render_state.command_palette = None;

                    return self
                        .on_command(config, buffer_map, command, should_redraw_all_windows)
                        .await;
                }
            }
            return ().output_ok();
        }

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
        if self.window_render_state.command_palette.is_some() || !mouse_event.kind.is_scroll() {
            return ().ok();
        }

        let position = (mouse_event.column, mouse_event.row).into();
        let latest_window_area_set = self.window_render_state.latest_window_area_set();

        if latest_window_area_set.tabs.contains(position) {
            self.tabs_view_state
                .get_tabs_view(config)
                .on_mouse_event(mouse_event)
                .with(true);
            self.mark_should_be_redrawn();
        } else if latest_window_area_set.view.contains(position)
            && let Some(mut active_view) = self.tabs_view_state.active_view_mut(buffer_map, config)?
        {
            active_view.on_mouse_event(mouse_event);
            self.mark_should_be_redrawn();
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
        if self.window_render_state.command_palette.is_none()
            && let Some(command) = self.key_map_state.on_tick(&config.key_map)
        {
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
