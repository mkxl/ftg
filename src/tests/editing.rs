use crate::{buffer::Buffer, config::Config, region::Region, selection::Selection, view::View, view_state::ViewState};
use mkutils::{PointUsize, ScrollView};
use ratatui::{Terminal, backend::TestBackend, layout::Rect, style::Modifier};
use std::ops::Range;

fn ranges(view: &View) -> Vec<Range<usize>> {
    view.view_state()
        .selections()
        .active()
        .regions()
        .map(Region::range)
        .collect()
}

#[test]
fn multi_region_edit_and_history_are_shared_across_views() {
    let config = Config::try_default().unwrap();
    let mut buffer = Buffer::new();
    let mut first = ViewState::new(buffer.buffer_id(), None);
    let mut second = ViewState::new(buffer.buffer_id(), None);
    let regions = [Region::from(0), Region::new(1, 2, false), Region::from(5)];

    buffer.set_rope("A猫e\u{301}BC".into());
    first.set_active_selection(Selection::from_regions(regions).unwrap());

    let mut view = View::new(&mut first, &mut buffer, &config);

    view.replace("\n");
    assert_eq!(view.buffer().rope().to_string(), "\nA\nBC\n");
    assert_eq!(ranges(&view), [1..1, 3..3, 6..6]);
    view.move_backward();

    let mut peer = View::new(&mut second, &mut buffer, &config);

    peer.undo();
    assert_eq!(peer.buffer().rope().to_string(), "A猫e\u{301}BC");
    assert_eq!(ranges(&peer), [0..0, 1..3, 5..5]);
    peer.redo();
    assert_eq!(ranges(&peer), [1..1, 3..3, 6..6]);
    peer.delete();
    assert_eq!(peer.buffer().rope().to_string(), "ABC");
    assert_eq!(ranges(&peer), [0..0, 1..1, 3..3]);
    peer.undo();
    peer.undo();
    peer.delete();
    assert_eq!(peer.buffer().rope().to_string(), "AB");
    assert_eq!(ranges(&peer), [0..0, 1..1, 2..2]);
    peer.redo();
    assert_eq!(peer.buffer().rope().to_string(), "AB");

    let view = View::new(&mut first, &mut buffer, &config);

    assert_eq!(ranges(&view), [0..0, 2..2]);
}

#[test]
fn no_op_backspace_preserves_redo_and_loading_resets_history() {
    let config = Config::try_default().unwrap();
    let mut buffer = Buffer::new();
    let mut state = ViewState::new(buffer.buffer_id(), None);
    let mut view = View::new(&mut state, &mut buffer, &config);

    view.replace("a");
    view.undo();
    view.delete();
    view.redo();
    assert_eq!(view.buffer().rope().to_string(), "a");
    buffer.set_rope("loaded".into());

    let mut view = View::new(&mut state, &mut buffer, &config);

    view.undo();
    assert_eq!(view.buffer().rope().to_string(), "loaded");
    view.redo();
    assert_eq!(view.buffer().rope().to_string(), "loaded");
}

#[test]
fn cursor_follows_edits_movement_and_resize_but_manual_scroll_stays_put() {
    let config = Config::try_default().unwrap();
    let mut buffer = Buffer::new();
    let mut state = ViewState::new(buffer.buffer_id(), None);
    let mut view = View::new(&mut state, &mut buffer, &config);
    let area = Rect::new(0, 0, 4, 2);

    view.replace("a\nb\nc\n123456");
    view.prepare_viewport(area);
    assert_eq!(view.scroll_view_state().scroll_offset(), PointUsize::new(3, 2));
    view.manual_scroll().scroll_up(2_usize);
    view.prepare_viewport(area);
    assert_eq!(view.scroll_view_state().scroll_offset().y, 0);
    view.move_backward();
    view.prepare_viewport(area);
    assert_eq!(view.scroll_view_state().scroll_offset().y, 2);
    view.prepare_viewport(Rect::new(0, 0, 2, 1));
    assert_eq!(view.scroll_view_state().scroll_offset(), PointUsize::new(4, 3));
    view.undo();
    view.prepare_viewport(area);
    assert_eq!(view.scroll_view_state().scroll_offset(), PointUsize::ZERO);
}

#[test]
fn newline_after_a_clipped_line_displays_the_empty_final_line_caret() {
    let config = Config::try_default().unwrap();
    let mut buffer = Buffer::new();
    let mut state = ViewState::new(buffer.buffer_id(), None);
    let mut view = View::new(&mut state, &mut buffer, &config);
    let mut terminal = Terminal::new(TestBackend::new(4, 3)).unwrap();

    view.replace("long first line");
    view.replace("\n");
    terminal
        .draw(|frame| {
            let area = frame.area();

            view.prepare_viewport(area);
            view.render(frame, area);
        })
        .unwrap();
    assert!(
        terminal.backend().buffer()[(0, 1)]
            .modifier
            .contains(Modifier::REVERSED)
    );
}

#[test]
fn wide_text_and_literal_tabs_leave_a_visible_caret_at_eof() {
    let config = Config::try_default().unwrap();
    let mut buffer = Buffer::new();
    let mut state = ViewState::new(buffer.buffer_id(), None);
    let mut view = View::new(&mut state, &mut buffer, &config);
    let mut terminal = Terminal::new(TestBackend::new(4, 2)).unwrap();

    view.replace("猫猫\t");
    terminal
        .draw(|frame| {
            let area = frame.area();

            view.prepare_viewport(area);
            view.render(frame, area);
        })
        .unwrap();
    assert_eq!(view.scroll_view_state().scroll_offset().x, 1);

    let row = terminal.backend().buffer();

    assert_eq!(row[(0, 0)].symbol(), "猫");
    assert_eq!(row[(2, 0)].symbol(), " ");
    assert!(row[(3, 0)].modifier.contains(Modifier::REVERSED));
}
