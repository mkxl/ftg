mod scroll_after_edit;

use crate::{
    buffer::Buffer, buffer_map::BufferMap, command::Command, config::Config, tabs_view_state::TabsViewState,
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
async fn gutter_scroll_reaches_end_of_multichunk_manifest_line() {
    const WIDTH: u16 = 102;
    const HEIGHT: u16 = 24;
    // Preserve the original byte positions: line 17 spans two rope chunks after several short/empty lines.
    let path = Utf8Path::new("tests/fixtures/gutter.toml");
    let target_line = include_str!("../../tests/fixtures/gutter.toml")
        .lines()
        .nth(16)
        .unwrap();
    let (mut window, mut socket, config) = make_window(PointU16::new(WIDTH, HEIGHT));
    let mut screen = vt100::Parser::new(HEIGHT.try_into().unwrap(), WIDTH.try_into().unwrap(), 0);
    let mut buffers = BufferMap::new();
    let (id, _) = buffers.get_or_insert_from_filepath(path).await.unwrap();
    let rope = Buffer::rope_from_filepath(path).await.unwrap();
    let key = |code, modifiers| CrosstermEvent::Key(KeyEvent::new(code, modifiers));
    let wheel = |kind| {
        CrosstermEvent::Mouse(MouseEvent {
            kind,
            column: 40,
            row: 16,
            modifiers: KeyModifiers::NONE,
        })
    };
    let toggle = key(KeyCode::Char('g'), KeyModifiers::ALT);
    let right = key(KeyCode::Right, KeyModifiers::SHIFT | KeyModifiers::ALT);
    let gutter = "   17   ";

    buffers.get_mut(&id).unwrap().set_rope(rope);
    window.push(id, Some(path.to_owned()));
    for (event, prefix, offset) in [
        (key(KeyCode::Char('t'), KeyModifiers::ALT), gutter, 0),
        (right.clone(), gutter, 5),
        (wheel(MouseEventKind::ScrollLeft), gutter, 4),
        (wheel(MouseEventKind::ScrollRight), gutter, 5),
        (toggle.clone(), "", 0),
        (toggle.clone(), gutter, 0),
        (right, gutter, 5),
        (toggle, "", 0),
    ] {
        let output = window
            .on_crossterm_event(&config, &mut buffers, event.clone(), &mut false)
            .await;
        assert!(matches!(output, Output::Ok(())));
        let tick = window.on_tick(&config, &mut buffers, &[]).await;
        assert!(matches!(tick.unit_output, Output::Ok(())));
        let Output::Ok(bytes) = timeout(RECV_TIMEOUT, socket.recv::<Vec<u8>>()).await.unwrap() else {
            panic!("missing frame after {event:?}");
        };
        screen.process(&bytes);

        let end = target_line.len().min(offset + usize::from(WIDTH) - prefix.len());
        let expected = format!("{prefix}{}", &target_line[offset..end]);
        let row = screen.screen().rows(0, WIDTH).nth(16).unwrap();

        assert_eq!(row.trim_end(), expected.trim_end(), "{event:?}");
    }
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
async fn tab_wheel_and_resize_preserve_the_first_visible_tab_as_tabs_are_added() {
    let (mut window, mut client_socket, config) = make_window(PointU16::new(80, 5));
    let mut buffers = BufferMap::new();
    let (buffer_id, _) = buffers
        .get_or_insert_from_filepath(Utf8Path::new("Cargo.toml"))
        .await
        .unwrap();
    let mut shared = false;
    let wheel = CrosstermEvent::Mouse(MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: 1,
        row: 1,
        modifiers: KeyModifiers::NONE,
    });

    window.push(buffer_id, Some("aaaa".into()));
    window.push(buffer_id, Some("bbbb".into()));
    window.on_tick(&config, &mut buffers, &[]).await;

    let _initial_frame = timeout(RECV_TIMEOUT, client_socket.recv::<Vec<u8>>()).await.unwrap();

    window
        .on_crossterm_event(&config, &mut buffers, wheel.clone(), &mut shared)
        .await;
    window.push(buffer_id, Some("cccc".into()));
    window.push(buffer_id, Some("dddd".into()));
    window
        .on_crossterm_event(&config, &mut buffers, CrosstermEvent::Resize(80, 9), &mut shared)
        .await;
    // Until layout, the second tab is still the last scroll stop.
    window
        .on_crossterm_event(&config, &mut buffers, wheel, &mut shared)
        .await;
    window.on_tick(&config, &mut buffers, &[]).await;

    // Applying the taller viewport against the old two-tab list would instead jump back to the first tab.
    let Output::Ok(bytes) = timeout(RECV_TIMEOUT, client_socket.recv::<Vec<u8>>()).await.unwrap() else {
        panic!("expected a resized frame");
    };
    let frame = String::from_utf8(bytes).unwrap();

    assert!(frame.contains("bbbb"));
    assert!(frame.contains("cccc"));
}

#[tokio::test]
async fn narrowing_tabs_reveals_the_horizontal_scrollbar_until_its_original_deadline() {
    let config = Config::try_default().unwrap();
    let mut buffers = BufferMap::new();
    let (buffer_id, _) = buffers
        .get_or_insert_from_filepath(Utf8Path::new("Cargo.toml"))
        .await
        .unwrap();
    let mut tabs = TabsViewState::new();
    let mut render_state = WindowRenderState::default();

    tabs.push(buffer_id, Some("directory/file".into()));

    let mut draw = |cols| {
        // Start with a blank screen so even an unchanged scrollbar is present in the frame bytes.
        let mut terminal = Terminal::new(PointU16::new(cols, 12), false).unwrap();
        let bytes = render_state
            .draw(&config, &mut buffers, &[], &mut tabs, &mut terminal)
            .unwrap();
        let has_horizontal_bar = String::from_utf8(bytes)
            .unwrap()
            .contains(ratatui::symbols::line::THICK_HORIZONTAL);

        (has_horizontal_bar, render_state.scroll_bar_hide_time())
    };

    assert_eq!(draw(80), (false, None));

    let (true, Some(deadline)) = draw(40) else {
        panic!("expected a transient horizontal scrollbar after narrowing the pane");
    };

    assert_eq!(draw(40), (true, Some(deadline)));
    tokio::time::sleep_until(deadline.into()).await;
    assert_eq!(draw(40), (false, None));
    assert_eq!(tabs.scroll_view_state().scroll_offset().x, 0);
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
