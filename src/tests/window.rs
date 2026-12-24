use crate::{
    buffer_map::BufferMap, command::Command, config::Config, region::Region, tabs_view_state::TabsViewState,
    window::Window, window_render_state::WindowRenderState,
};
use camino::Utf8Path;
use crossterm::event::{Event as CrosstermEvent, KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};
use mkutils::{
    KeyBinding, KeyMapState, Output, PointU16, ScrollView, ScrollViewState, ScrollWhen, Socket, Terminal, Utils,
};
use std::time::Duration;
use tokio::{net::UnixStream, time::timeout};

const RECV_TIMEOUT: Duration = Duration::from_millis(50);

fn make_window(screen_size: PointU16) -> (Window, Socket, Config) {
    let (server_stream, client_stream) = UnixStream::pair().unwrap();
    let config = Config::try_default().unwrap();
    let window = Window::new(server_stream.convert::<Socket>(), screen_size, &config.key_map).unwrap();

    (window, client_stream.convert::<Socket>(), config)
}

#[tokio::test]
async fn coalesces_resize_burst_and_ignores_duplicate_resize() {
    let initial_size = PointU16::new(80, 24);
    let (mut window, mut client_socket, config) = make_window(initial_size);
    let mut buffer_map = BufferMap::new();
    let mut should_redraw_all_windows = false;

    assert!(window.should_be_redrawn());

    window.on_tick(&config, &mut buffer_map, &[]).await;
    assert!(!window.should_be_redrawn());
    assert!(matches!(
        timeout(RECV_TIMEOUT, client_socket.recv::<Vec<u8>>()).await.unwrap(),
        Output::Ok(bytes) if !bytes.is_empty()
    ));

    // Duplicate resize with unchanged dimensions should not redraw or send bytes.
    window
        .on_crossterm_event(
            &config,
            &mut buffer_map,
            CrosstermEvent::Resize(initial_size.x, initial_size.y),
            should_redraw_all_windows.ref_mut(),
        )
        .await;
    window.on_tick(&config, &mut buffer_map, &[]).await;
    assert!(!window.should_be_redrawn());
    assert_eq!(window.terminal_size(), initial_size);
    assert!(timeout(RECV_TIMEOUT, client_socket.recv::<Vec<u8>>()).await.is_err());

    // Burst of resizes before tick should coalesce to the final size and emit one frame.
    for (cols, rows) in [(100, 30), (120, 40), (90, 28)] {
        window
            .on_crossterm_event(
                &config,
                &mut buffer_map,
                CrosstermEvent::Resize(cols, rows),
                should_redraw_all_windows.ref_mut(),
            )
            .await;
    }

    window.on_tick(&config, &mut buffer_map, &[]).await;
    assert_eq!(window.terminal_size(), PointU16::new(90, 28));
    assert!(!window.should_be_redrawn());
    assert!(matches!(
        timeout(RECV_TIMEOUT, client_socket.recv::<Vec<u8>>()).await.unwrap(),
        Output::Ok(bytes) if !bytes.is_empty()
    ));
    assert!(timeout(RECV_TIMEOUT, client_socket.recv::<Vec<u8>>()).await.is_err());
}

#[tokio::test]
async fn mouse_move_does_not_invalidate_while_scroll_does() {
    let (mut window, mut client_socket, config) = make_window(PointU16::new(80, 24));
    let mut buffer_map = BufferMap::new();
    let mut should_redraw_all_windows = false;

    window.on_tick(&config, &mut buffer_map, &[]).await;
    let _initial_frame = timeout(RECV_TIMEOUT, client_socket.recv::<Vec<u8>>()).await.unwrap();
    assert!(!window.should_be_redrawn());

    let mouse_move = MouseEvent {
        kind: MouseEventKind::Moved,
        column: 2,
        row: 2,
        modifiers: crossterm::event::KeyModifiers::NONE,
    };
    window
        .on_crossterm_event(
            &config,
            &mut buffer_map,
            CrosstermEvent::Mouse(mouse_move),
            should_redraw_all_windows.ref_mut(),
        )
        .await;
    assert!(!window.should_be_redrawn());
    assert!(window.scroll_bar_hide_time().is_none());

    // Scrolling requests a redraw, but an empty tab list has no scrollbar to hide.
    let mouse_scroll = MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: 2,
        row: 2,
        modifiers: crossterm::event::KeyModifiers::NONE,
    };
    window
        .on_crossterm_event(
            &config,
            &mut buffer_map,
            CrosstermEvent::Mouse(mouse_scroll),
            should_redraw_all_windows.ref_mut(),
        )
        .await;
    assert!(window.should_be_redrawn());
    assert!(!should_redraw_all_windows);
    window.on_tick(&config, &mut buffer_map, &[]).await;
    assert!(window.scroll_bar_hide_time().is_none());
}

#[tokio::test]
async fn key_handlers_mark_local_and_shared_redraws() {
    let (mut window, _client_socket, config) = make_window(PointU16::new(80, 24));
    let mut buffer_map = BufferMap::new();
    let (buffer_id, _) = buffer_map
        .get_or_insert_from_filepath(Utf8Path::new("Cargo.toml"))
        .await
        .unwrap();

    window.push(buffer_id, None);

    for (code, expect_local, expect_shared) in [
        (KeyCode::F(12), false, false),
        (KeyCode::Left, true, false),
        (KeyCode::Char('x'), true, true),
        (KeyCode::Backspace, true, true),
    ] {
        let tick = window.on_tick(&config, &mut buffer_map, &[]).await;
        assert!(matches!(tick.unit_output, Output::Ok(())));
        assert!(!window.should_be_redrawn());

        let key_event = KeyEvent::new(code, KeyModifiers::NONE);
        let mut shared = false;
        let output = window
            .on_crossterm_event(&config, &mut buffer_map, CrosstermEvent::Key(key_event), &mut shared)
            .await;

        assert!(matches!(output, Output::Ok(())), "{code:?}");
        assert_eq!(window.should_be_redrawn(), expect_local, "{code:?}");
        assert_eq!(shared, expect_shared, "{code:?}");
    }
}

#[tokio::test]
async fn split_move_and_merge_via_default_bindings() {
    let (mut window, _client_socket, config) = make_window(PointU16::new(80, 24));
    let mut buffer_map = BufferMap::new();
    let (buffer_id, _) = buffer_map
        .get_or_insert_from_filepath(Utf8Path::new("Cargo.toml"))
        .await
        .unwrap();

    buffer_map
        .get_mut(&buffer_id)
        .unwrap()
        .rope_mut()
        .replace(0..0, "alpha beta gamma");
    window.push(buffer_id, None);

    let state = window
        .tabs_view_state_mut()
        .active_view_mut(&mut buffer_map, &config)
        .unwrap()
        .unwrap()
        .into_view_state();

    state.set_active_selection(Region::new(12, 2, true).into());
    state.selections_mut().active_mut().insert(Region::new(1, 2, false));
    state.selections_mut().active_mut().insert(Region::from_offset(8));

    for (code, modifiers) in [
        (KeyCode::Char('x'), KeyModifiers::ALT),
        (KeyCode::Right, KeyModifiers::NONE),
        (KeyCode::Char('m'), KeyModifiers::ALT),
    ] {
        let event = CrosstermEvent::Key(KeyEvent::new(code, modifiers));
        let mut shared = false;
        let output = window
            .on_crossterm_event(&config, &mut buffer_map, event, &mut shared)
            .await;

        assert!(matches!(output, Output::Ok(())));
        assert!(!shared);
    }

    let view = window
        .tabs_view_state_mut()
        .active_view_mut(&mut buffer_map, &config)
        .unwrap()
        .unwrap();
    let selections = view.view_state().selections();

    assert_eq!(selections.as_slice().len(), 1);
    assert_eq!(
        selections.active().regions().cloned().collect::<Vec<_>>(),
        [
            Region::new(2, 2, false),
            Region::from_offset(8),
            Region::new(12, 2, true)
        ]
    );
}

#[tokio::test]
async fn timed_key_command_redraws_without_another_input_event() {
    let mut config = Config::try_default().unwrap();
    let prefix = KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE);
    let (server_stream, client_stream) = UnixStream::pair().unwrap();
    let mut client_socket = client_stream.convert::<Socket>();
    let mut buffer_map = BufferMap::new();
    let mut shared = false;

    config.key_map.set_bindings(vec![
        KeyBinding {
            keys: vec![prefix],
            binding: Command::ToggleLogs,
        },
        KeyBinding {
            keys: vec![prefix, prefix],
            binding: Command::ToggleTabs,
        },
    ]);

    let mut window = Window::new(server_stream.into(), PointU16::new(80, 24), &config.key_map).unwrap();

    window.on_tick(&config, &mut buffer_map, &[]).await;
    let _initial_frame = timeout(RECV_TIMEOUT, client_socket.recv::<Vec<u8>>()).await.unwrap();
    window
        .on_crossterm_event(&config, &mut buffer_map, CrosstermEvent::Key(prefix), &mut shared)
        .await;
    assert!(!window.should_be_redrawn());
    assert!(!window.logs_view_is_visible());

    tokio::time::sleep(KeyMapState::<Command>::DEFAULT_RESET_PERIOD).await;

    let tick = window.on_tick(&config, &mut buffer_map, &[]).await;
    assert!(matches!(tick.unit_output, Output::Ok(())));
    assert!(!tick.all_windows_should_be_redrawn);
    assert!(window.logs_view_is_visible());
    assert!(matches!(
        timeout(RECV_TIMEOUT, client_socket.recv::<Vec<u8>>()).await.unwrap(),
        Output::Ok(bytes) if !bytes.is_empty()
    ));
}

#[tokio::test]
async fn showing_tabs_temporarily_reveals_new_horizontal_overflow() {
    let mut config = Config::try_default().unwrap();
    let mut buffer_map = BufferMap::new();
    let (buffer_id, _) = buffer_map
        .get_or_insert_from_filepath(Utf8Path::new("Cargo.toml"))
        .await
        .unwrap();
    let mut tabs = TabsViewState::new();
    let mut render_state = WindowRenderState::default();

    // With tabs visible, 20 columns go to tabs and 7 to the gutter. A 54-column line overflows by one.
    config.theme.tabs_width_percentage = 25;
    config.theme.gutter_padding = 3;
    buffer_map
        .get_mut(&buffer_id)
        .unwrap()
        .rope_mut()
        .replace(0..0, &"x".repeat(54));
    tabs.push(buffer_id, None);
    render_state.toggle_tabs();

    let draw = |state: &mut WindowRenderState, buffers: &mut BufferMap, tabs: &mut TabsViewState| {
        // Use a fresh terminal so the output contains the full frame rather than a diff.
        let mut terminal = Terminal::new(PointU16::new(80, 12), false).unwrap();
        let bytes = state.draw(&config, buffers, &[], tabs, &mut terminal).unwrap();

        String::from_utf8(bytes)
            .unwrap()
            .contains(ratatui::symbols::line::THICK_HORIZONTAL)
    };

    assert!(!draw(&mut render_state, &mut buffer_map, &mut tabs));
    assert_eq!(render_state.scroll_bar_hide_time(), None);

    render_state.toggle_tabs();
    assert!(draw(&mut render_state, &mut buffer_map, &mut tabs));
    let deadline = render_state.scroll_bar_hide_time().unwrap();

    assert!(draw(&mut render_state, &mut buffer_map, &mut tabs));
    assert_eq!(render_state.scroll_bar_hide_time(), Some(deadline));
    tokio::time::sleep_until(deadline.into()).await;
    assert!(!draw(&mut render_state, &mut buffer_map, &mut tabs));
    assert_eq!(render_state.scroll_bar_hide_time(), None);

    render_state.toggle_tabs();
    assert!(!draw(&mut render_state, &mut buffer_map, &mut tabs));
    render_state.toggle_tabs();
    assert!(draw(&mut render_state, &mut buffer_map, &mut tabs));

    let mut view = tabs.active_view_mut(&mut buffer_map, &config).unwrap().unwrap();
    let scroll_state = view.scroll_view_state_mut();

    assert_eq!(scroll_state.scroll_offset().x, 0);
    assert_eq!(scroll_state.max_scroll_offset().x, 1);
    scroll_state.scroll_right(1_usize);
    assert_eq!(scroll_state.scroll_offset().x, 1);

    render_state.toggle_tabs();
    assert!(!draw(&mut render_state, &mut buffer_map, &mut tabs));
    assert_eq!(render_state.scroll_bar_hide_time(), None);
    assert_eq!(tabs.as_slice()[0].scroll_view_state().scroll_offset().x, 0);
}

#[tokio::test]
async fn redraw_tracks_editor_and_tabs_scrollbar_expiry_independently() {
    let config = Config::try_default().unwrap();
    let mut buffer_map = BufferMap::new();
    let (buffer_id, _) = buffer_map
        .get_or_insert_from_filepath(Utf8Path::new("Cargo.toml"))
        .await
        .unwrap();

    buffer_map
        .get_mut(&buffer_id)
        .unwrap()
        .rope_mut()
        .replace(0..0, "line\n".repeat(20).as_str());

    let mut tabs = TabsViewState::new();

    for _ in 0..4 {
        tabs.push(buffer_id, None);
    }
    // Give the two regions distinct deadlines without relying on the delay between scroll events.
    *tabs.scroll_view_state_mut() = ScrollViewState::new(ScrollWhen::ForLargeContent, Some(Duration::from_secs(60)));
    let mut editor = tabs.active_view_mut(&mut buffer_map, &config).unwrap().unwrap();

    editor.scroll_view_state_mut().scroll_down(1_usize);

    let editor_scroll_bar_hide_time = editor.scroll_view_state().scroll_bar_hide_time().unwrap();

    tabs.scroll_view_state_mut().scroll_down(1_usize);

    let tabs_scroll_bar_hide_time = tabs.scroll_view_state().scroll_bar_hide_time().unwrap();

    let mut terminal = Terminal::new(PointU16::new(80, 12), false).unwrap();
    let mut render_state = WindowRenderState::default();

    render_state
        .draw(&config, &mut buffer_map, &[], &mut tabs, &mut terminal)
        .unwrap();
    assert_eq!(render_state.scroll_bar_hide_time(), Some(editor_scroll_bar_hide_time));

    tokio::time::sleep_until(editor_scroll_bar_hide_time.into()).await;
    render_state
        .draw(&config, &mut buffer_map, &[], &mut tabs, &mut terminal)
        .unwrap();
    assert_eq!(render_state.scroll_bar_hide_time(), Some(tabs_scroll_bar_hide_time));

    render_state.toggle_tabs();
    render_state
        .draw(&config, &mut buffer_map, &[], &mut tabs, &mut terminal)
        .unwrap();
    assert_eq!(render_state.scroll_bar_hide_time(), None);
}

#[test]
fn unchanged_draw_skips_redundant_title() {
    let config = Config::try_default().unwrap();
    let mut buffer_map = BufferMap::new();
    let mut tabs_view_state = TabsViewState::new();
    let mut render_state = WindowRenderState::default();
    let mut terminal = Terminal::new(PointU16::new(80, 24), false).unwrap();

    let first_bytes = render_state
        .draw(&config, &mut buffer_map, &[], &mut tabs_view_state, &mut terminal)
        .unwrap();
    let second_bytes = render_state
        .draw(&config, &mut buffer_map, &[], &mut tabs_view_state, &mut terminal)
        .unwrap();

    let first_text = String::from_utf8_lossy(&first_bytes);
    let second_text = String::from_utf8_lossy(&second_bytes);

    assert!(first_text.contains("untitled"));
    assert!(!second_text.contains("untitled"));
    assert!(second_bytes.len() < first_bytes.len());
}
