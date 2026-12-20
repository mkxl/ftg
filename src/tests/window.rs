use crate::{
    buffer_map::BufferMap, config::Config, tabs_view_state::TabsViewState, window::Window,
    window_render_state::WindowRenderState,
};
use crossterm::event::{Event as CrosstermEvent, MouseEvent, MouseEventKind};
use mkutils::{Output, PointU16, Socket, Terminal, Utils};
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

    assert!(window.redraw_requested());

    window.on_tick(&config, &mut buffer_map, &[]).await;
    assert!(!window.redraw_requested());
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
    assert!(!window.redraw_requested());
    let size = window.terminal_size();
    assert_eq!((size.x, size.y), (initial_size.x, initial_size.y));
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
    let size = window.terminal_size();
    assert_eq!((size.x, size.y), (90, 28));
    assert!(!window.redraw_requested());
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
    assert!(!window.redraw_requested());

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
    assert!(!window.redraw_requested());
    assert!(!window.has_scroll_bar_redraw_time());

    // Scroll inside the tabs area should request a redraw and schedule scrollbar expiry.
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
    assert!(window.redraw_requested());
    assert!(window.has_scroll_bar_redraw_time());
    assert!(!should_redraw_all_windows);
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
