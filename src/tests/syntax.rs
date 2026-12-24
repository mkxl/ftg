use crate::{buffer::Buffer, buffer_map::BufferMap, config::Config, region::Region, view::View, view_state::ViewState};
use camino::Utf8Path;
use mkutils::{ScrollView, Utils};
use ratatui::{
    Terminal,
    backend::TestBackend,
    style::{Color, Modifier, Style},
};

#[tokio::test]
async fn opening_rust_file_highlights_the_loaded_rope() {
    let path = Utf8Path::new("src/main.rs");
    let mut buffers = BufferMap::new();
    let (id, should_load) = buffers.get_or_insert_from_filepath(path).await.unwrap();
    let buffer = buffers.get_mut(&id).unwrap();

    assert!(should_load);
    assert_eq!(buffer.highlights().style_at(0), Style::default());
    buffer.set_rope(Buffer::rope_from_filepath(path).await.unwrap());

    let source = buffer.rope().to_string();
    let keyword = source.find("fn main").unwrap();

    assert_eq!(buffer.highlights().style_at(keyword).fg, Some(Color::Magenta));
    assert_eq!(buffer.highlights().style_at(keyword + 3).fg, Some(Color::Blue));
    assert_eq!(buffers.get_or_insert_from_filepath(path).await.unwrap(), (id, false));
}

#[test]
fn unsupported_and_untitled_buffers_keep_plain_style() {
    for path in [None, Some(Utf8Path::new("main.rs.txt")), Some(Utf8Path::new("README"))] {
        let mut buffer = Buffer::new(path);

        buffer.set_rope("fn main() {}".into());
        assert_eq!(buffer.highlights().style_at(0), Style::default());
    }
}

#[test]
fn editor_insert_and_backspace_refresh_highlights() {
    let config = Config::try_default().unwrap();
    let mut buffer = Buffer::new(Some(Utf8Path::new("main.rs")));
    let mut state = ViewState::new(buffer.buffer_id(), None);

    buffer.set_rope("fn main() {}".into());

    let mut view = View::new(&mut state, &mut buffer, &config);

    assert_eq!(view.buffer().highlights().style_at(3).fg, Some(Color::Blue));
    view.replace("//");
    assert_eq!(view.buffer().highlights().style_at(3).fg, Some(Color::DarkGray));
    view.delete();
    view.delete();
    assert_eq!(view.buffer().highlights().style_at(3).fg, Some(Color::Blue));
}

#[test]
fn scrolled_view_composes_byte_highlights_and_grapheme_selection() {
    let config = Config::try_default().unwrap();
    let mut buffer = Buffer::new(Some(Utf8Path::new("main.rs")));
    let mut state = ViewState::new(buffer.buffer_id(), None);
    let prefix = format!("/*{}\n    ", "é".repeat(512));
    let source = format!("{prefix}🙂e\u{301} */ fn café() {{}}");
    let mut terminal = Terminal::new(TestBackend::new(20, 1)).unwrap();

    buffer.set_rope(source.as_str().into());
    state.set_active_selection(Region::new(prefix.extended_graphemes().count() + 1, 2, true).into());
    state.scroll_view_state_mut().set_latest_content_size(buffer.size());
    state.scroll_view_state_mut().scroll_down(1_usize);
    state.scroll_view_state_mut().scroll_right(4_usize);

    let view = View::new(&mut state, &mut buffer, &config);
    let frame = terminal.draw(|frame| view.render_content(frame, frame.area())).unwrap();
    let emoji = &frame.buffer[(0, 0)];
    let selected = &frame.buffer[(2, 0)];
    let keyword = &frame.buffer[(7, 0)];

    assert_eq!(emoji.symbol(), "🙂");
    assert_eq!(emoji.fg, Color::DarkGray);
    assert!(!emoji.modifier.contains(Modifier::REVERSED));
    assert_eq!(selected.symbol(), "e\u{301}");
    assert_eq!(selected.fg, Color::DarkGray);
    assert!(selected.modifier.contains(Modifier::REVERSED));
    assert!(frame.buffer[(3, 0)].modifier.contains(Modifier::REVERSED));
    assert_eq!(keyword.symbol(), "f");
    assert_eq!(keyword.fg, Color::Magenta);
    assert!(!keyword.modifier.contains(Modifier::REVERSED));
}
