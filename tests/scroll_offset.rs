// ftg is a binary crate; use its editor modules directly to exercise a draw without starting a server.
#![allow(dead_code, reason = "this test target builds only the editor side of ftg")]

#[path = "../src/buffer.rs"]
mod buffer;
#[path = "../src/buffer_map.rs"]
mod buffer_map;
#[path = "../src/command.rs"]
mod command;
#[path = "../src/config.rs"]
mod config;
#[path = "../src/region.rs"]
mod region;
#[path = "../src/selection.rs"]
mod selection;
#[path = "../src/tabs_view.rs"]
mod tabs_view;
#[path = "../src/tabs_view_state.rs"]
mod tabs_view_state;
#[path = "../src/ui.rs"]
mod ui;
#[path = "../src/view.rs"]
mod view;
#[path = "../src/view_state.rs"]
mod view_state;
#[path = "../src/view_state_set.rs"]
mod view_state_set;
#[path = "../src/window_render_state.rs"]
mod window_render_state;

use buffer_map::BufferMap;
use camino::Utf8Path;
use config::Config;
use mkutils::{PointU16, ScrollView, Terminal};
use tabs_view_state::TabsViewState;
use window_render_state::WindowRenderState;

#[tokio::test]
async fn shrinking_content_and_viewport_preserves_a_valid_offset() {
    let config = Config::try_default().unwrap();
    let mut buffers = BufferMap::new();
    let (buffer_id, _) = buffers
        .get_or_insert_from_filepath(Utf8Path::new("Cargo.toml"))
        .await
        .unwrap();
    let mut tabs = TabsViewState::new();
    let mut render_state = WindowRenderState::default();
    let mut terminal = Terminal::new(PointU16::new(50, 10), false).unwrap();

    // Make the buffer viewport the full terminal width.
    render_state.toggle_tabs();
    render_state.toggle_gutter();
    buffers
        .get_mut(&buffer_id)
        .unwrap()
        .rope_mut()
        .replace(0..0, &"x".repeat(100));
    tabs.push(buffer_id, None);
    render_state
        .draw(&config, &mut buffers, &[], &mut tabs, &mut terminal)
        .unwrap();

    let mut view = tabs.active_view_mut(&mut buffers, &config).unwrap().unwrap();
    view.scroll_view_state_mut().scroll_right(50_usize);
    assert_eq!(view.scroll_view_state().scroll_offset().x, 50);

    // Both sizes change before the next draw. At widths 80/30, offset 50 is still valid.
    buffers.get_mut(&buffer_id).unwrap().rope_mut().delete(80..100);
    terminal.resize(30, 10).unwrap();
    render_state
        .draw(&config, &mut buffers, &[], &mut tabs, &mut terminal)
        .unwrap();

    let state = tabs.as_slice()[0].scroll_view_state();

    assert_eq!(state.max_scroll_offset().x, 50);
    assert_eq!(state.scroll_offset().x, 50);
}
