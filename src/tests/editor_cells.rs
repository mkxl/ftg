use crate::{buffer::Buffer, config::Config, region::Region, selection::Selection, view::View, view_state::ViewState};
use mkutils::{PointUsize, Rope, ScrollView};
use ratatui::{Terminal, backend::TestBackend, buffer::Buffer as FrameBuffer, layout::Rect, style::Modifier};

fn draw_row(view: &mut View, offset: PointUsize, width: u16) -> FrameBuffer {
    let mut terminal = Terminal::new(TestBackend::new(width + 2, 1)).unwrap();
    let size = view.buffer().content_size();
    let scroll = view.scroll_view_state_mut();

    scroll.set_latest_sizes(size, PointUsize::new(width.into(), 1));
    scroll.scroll_left(usize::MAX);
    scroll.scroll_up(usize::MAX);
    scroll.scroll_right(offset.x);
    scroll.scroll_down(offset.y);

    terminal
        .draw(|frame| view.render_content(frame, Rect::new(1, 0, width, 1)))
        .unwrap()
        .buffer
        .clone()
}

fn assert_cell(row: &FrameBuffer, x: u16, symbol: &str, selected: bool) {
    let cell = &row[(x, 0)];

    assert_eq!(cell.symbol(), symbol, "symbol at x={x}");
    assert_eq!(
        cell.modifier.contains(Modifier::REVERSED),
        selected,
        "selection at x={x}"
    );
}

#[test]
fn clipped_wide_graphemes_reserve_cells_at_both_edges() {
    let config = Config::try_default().unwrap();
    let mut buffer = Buffer::new();
    let mut state = ViewState::default();

    buffer.set_rope(Rope::from("head\n界e\u{301}A界!xyz"));
    // Highlight the first wide glyph and the combining cluster, and the second wide glyph.
    state.set_active_selection(Selection::from_regions([Region::new(5, 1, true), Region::from_offset(8)]).unwrap());

    let mut view = View::new(&mut state, &mut buffer, &config);
    let clipped = draw_row(&mut view, PointUsize::new(1, 1), 4);

    assert_cell(&clipped, 0, " ", false);
    assert_cell(&clipped, 1, " ", true);
    assert_cell(&clipped, 2, "e\u{301}", true);
    assert_cell(&clipped, 3, "A", false);
    assert_cell(&clipped, 4, " ", true);
    assert_cell(&clipped, 5, " ", false);

    let aligned = draw_row(&mut view, PointUsize::new(2, 1), 5);

    assert_cell(&aligned, 1, "e\u{301}", true);
    assert_cell(&aligned, 2, "A", false);
    assert_cell(&aligned, 3, "界", true);
    assert_cell(&aligned, 5, "!", false);
}

#[test]
fn controls_remain_unprinted_and_selected_newlines_render_as_spaces() {
    let config = Config::try_default().unwrap();
    let mut buffer = Buffer::new();
    let mut state = ViewState::default();

    buffer.set_rope(Rope::from("a\tb\r\n"));
    state.set_active_selection(Selection::from_regions([Region::from_offset(1), Region::from_offset(3)]).unwrap());

    let row = draw_row(&mut View::new(&mut state, &mut buffer, &config), PointUsize::ZERO, 5);

    assert_cell(&row, 1, "a", false);
    assert_cell(&row, 2, " ", false);
    assert_cell(&row, 3, "b", false);
    assert_cell(&row, 4, " ", true);
}

#[test]
fn seeks_deep_into_a_mixed_width_line_across_rope_chunks() {
    let config = Config::try_default().unwrap();
    let mut state = ViewState::default();
    let mut buffer = Buffer::new();
    let text = format!("{}\n\t\n{}界\u{200b}e\u{301}!", "a".repeat(601), "界".repeat(300));

    buffer.set_rope(Rope::from(text.as_str()));

    let combining_cluster = buffer.rope().len_extended_graphemes() - 2;

    state.set_active_selection(Region::from_offset(combining_cluster).into());

    let row = draw_row(
        &mut View::new(&mut state, &mut buffer, &config),
        PointUsize::new(601, 2),
        3,
    );

    assert_cell(&row, 1, " ", false);
    assert_cell(&row, 2, "e\u{301}", true);
    assert_cell(&row, 3, "!", false);
}

#[test]
fn single_byte_line_width_includes_newlines_across_chunk_boundaries() {
    let mut buffer = Buffer::new();
    let text = format!("x\n{}\ny", "a".repeat(700));

    buffer.set_rope(Rope::from(text.as_str()));
    assert_eq!(buffer.content_size(), PointUsize::new(701, 3));
    buffer.rope_mut().replace(0..0, &"x".repeat(800));
    assert_eq!(buffer.content_size(), PointUsize::new(802, 3));
}

#[test]
fn scroll_bounds_track_grapheme_edits_and_loaded_rope_replacement() {
    let config = Config::try_default().unwrap();
    let mut state = ViewState::default();
    let mut buffer = Buffer::new();

    buffer.set_rope(Rope::from("界e\u{301}界"));
    state.set_active_selection(Region::from_offset(2).into());

    let mut view = View::new(&mut state, &mut buffer, &config);
    let end = draw_row(&mut view, PointUsize::new(usize::MAX, 0), 3);

    assert_eq!(view.scroll_view_state().max_scroll_offset().x, 2);
    assert_cell(&end, 1, "e\u{301}", false);
    assert_cell(&end, 2, "界", true);

    view.delete();
    assert_eq!(view.buffer().rope().to_string(), "界界");
    assert_eq!(view.buffer().content_size(), PointUsize::new(4, 1));

    view.replace("A");
    assert_eq!(view.buffer().rope().to_string(), "界A界");
    assert_eq!(view.buffer().content_size(), PointUsize::new(5, 1));

    buffer.set_rope(Rope::from("x\n界界界\nz"));
    assert_eq!(buffer.content_size(), PointUsize::new(7, 3));
    buffer.set_rope(Rope::new());
    assert_eq!(buffer.content_size(), PointUsize::new(0, 1));
}
