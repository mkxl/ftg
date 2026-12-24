use super::make_window;
use crate::{buffer_map::BufferMap, config::Config, window::Window};
use camino::Utf8Path;
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};
use mkutils::{Output, PointU16, PointUsize, ScrollViewState, Socket};

struct Editor {
    window: Window,
    buffers: BufferMap,
    config: Config,
    _client: Socket,
}

impl Editor {
    async fn new(size: PointU16, text: &str) -> Self {
        let (mut window, client, config) = make_window(size);
        let mut buffers = BufferMap::new();
        let (id, _) = buffers
            .get_or_insert_from_filepath(Utf8Path::new("Cargo.toml"))
            .await
            .unwrap();

        buffers.get_mut(&id).unwrap().rope_mut().replace(0..0, text);
        window.push(id, None);

        Self {
            window,
            buffers,
            config,
            _client: client,
        }
    }

    async fn tick(&mut self) {
        let tick = self.window.on_tick(&self.config, &mut self.buffers, &[]).await;

        assert!(matches!(tick.unit_output, Output::Ok(())));
    }

    async fn send(&mut self, event: Event) {
        let output = self
            .window
            .on_crossterm_event(&self.config, &mut self.buffers, event, &mut false)
            .await;

        assert!(matches!(output, Output::Ok(())));
    }

    fn scroll(&self) -> &ScrollViewState {
        self.window.tabs_view_state().as_slice()[0].scroll_view_state()
    }
}

fn key(code: KeyCode, modifiers: KeyModifiers) -> Event {
    Event::Key(KeyEvent::new(code, modifiers))
}

fn wheel_right(column: u16) -> Event {
    Event::Mouse(MouseEvent {
        kind: MouseEventKind::ScrollRight,
        column,
        row: 1,
        modifiers: KeyModifiers::NONE,
    })
}

#[tokio::test]
async fn fixed_viewport_uses_edited_width_for_keys_and_wheel() {
    for scroll in [
        key(KeyCode::Right, KeyModifiers::SHIFT | KeyModifiers::ALT),
        wheel_right(20),
    ] {
        // 40 columns minus 10 for tabs and 7 for the gutter: the edit creates one column of overflow.
        let mut editor = Editor::new(PointU16::new(40, 12), &"x".repeat(23)).await;

        editor.tick().await;
        editor.send(key(KeyCode::Char('y'), KeyModifiers::NONE)).await;
        editor.send(scroll).await;
        assert_eq!(editor.scroll().scroll_offset(), PointUsize::new(1, 0));

        let deadline = editor.scroll().scroll_bar_hide_time().unwrap();

        editor.tick().await;
        assert_eq!(editor.window.scroll_bar_hide_time(), Some(deadline));
    }
}

#[tokio::test]
async fn key_scroll_uses_latest_pending_resize_after_edit() {
    let initial_size = PointU16::new(80, 12);
    let mut editor = Editor::new(initial_size, &"x".repeat(24)).await;

    editor.tick().await;
    editor.send(Event::Resize(36, 10)).await;
    editor.send(key(KeyCode::Char('y'), KeyModifiers::NONE)).await;
    editor.send(Event::Resize(40, 12)).await;
    editor
        .send(key(KeyCode::Right, KeyModifiers::SHIFT | KeyModifiers::ALT))
        .await;
    assert_eq!(editor.scroll().scroll_offset().x, 2); // 25 columns of content, 23 visible
    assert_eq!(editor.window.terminal_size(), initial_size);

    editor.tick().await;
    assert_eq!(editor.window.terminal_size(), PointU16::new(40, 12));
    assert_eq!(editor.scroll().scroll_offset().x, 2);
}

#[tokio::test]
async fn wheel_targets_drawn_editor_but_scrolls_with_pending_tabs_after_edit() {
    let mut editor = Editor::new(PointU16::new(40, 12), &"x".repeat(23)).await;
    let toggle_tabs = key(KeyCode::Char('t'), KeyModifiers::ALT);

    editor.send(toggle_tabs.clone()).await;
    editor.tick().await;
    editor.send(key(KeyCode::Char('y'), KeyModifiers::NONE)).await;
    editor.send(toggle_tabs).await;
    editor.send(wheel_right(8)).await; // drawn editor, future tabs
    assert_eq!(editor.scroll().scroll_offset().x, 1);
    editor.tick().await;
    assert_eq!(editor.scroll().scroll_offset().x, 1);
}

#[tokio::test]
async fn wheel_uses_gutter_width_for_edited_line_count() {
    // Nine lines with a longest line that fits exactly. Splitting off an empty line widens the gutter.
    let text = format!("{}{}", "\n".repeat(8), "x".repeat(23));
    let mut editor = Editor::new(PointU16::new(40, 12), &text).await;

    editor.tick().await;
    assert_eq!(editor.scroll().max_scroll_offset().x, 0);
    editor.send(key(KeyCode::Char('\n'), KeyModifiers::NONE)).await;
    editor.send(wheel_right(20)).await;
    assert_eq!(editor.scroll().scroll_offset().x, 1);
}

#[tokio::test]
async fn scroll_up_starts_from_current_bottom_after_delete_and_status_bar_toggle() {
    let mut editor = Editor::new(PointU16::new(40, 7), &"x\n".repeat(17)).await;
    let scroll_modifiers = KeyModifiers::SHIFT | KeyModifiers::ALT;

    editor.tick().await;
    for _ in 0..3 {
        editor.send(key(KeyCode::Down, scroll_modifiers)).await;
    }
    assert_eq!(editor.scroll().scroll_offset().y, 12); // 18 lines, 6 visible

    editor.send(key(KeyCode::Right, KeyModifiers::NONE)).await;
    editor.send(key(KeyCode::Right, KeyModifiers::NONE)).await;
    editor.send(key(KeyCode::Backspace, KeyModifiers::NONE)).await;
    editor.send(key(KeyCode::Char('s'), KeyModifiers::ALT)).await;
    editor.send(key(KeyCode::Up, scroll_modifiers)).await;
    assert_eq!(editor.scroll().max_scroll_offset().y, 10); // 17 lines, 7 visible
    assert_eq!(editor.scroll().scroll_offset().y, 5);
}
