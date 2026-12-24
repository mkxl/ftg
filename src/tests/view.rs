use crate::{buffer::Buffer, config::Config, region::Region, selection::Selection, view::View, view_state::ViewState};
use mkutils::{PointUsize, ScrollView};
use ratatui::layout::Rect;

#[test]
fn click_replaces_regions_with_one_caret_at_a_grapheme_boundary() {
    let config = Config::try_default().unwrap();
    let mut state = ViewState::default();
    let mut buffer = Buffer::new();
    let area = Rect::new(17, 4, 19, 6);
    let selection = Selection::from_regions([Region::new(0, 1, true), Region::from_offset(3)]).unwrap();

    state.set_active_selection(selection);
    buffer.set_rope("e\u{301}界x\r\n\nend".into());

    let mut view = View::new(&mut state, &mut buffer, &config);

    for (col, row, expected) in [
        (17, 4, 0), // combining sequence
        (18, 4, 1), // first and second cells of 界
        (19, 4, 1),
        (20, 4, 2),
        (32, 4, 3), // before CRLF
        (32, 5, 4), // empty line
        (32, 6, 8), // after the final line
        (17, 9, 8), // below EOF
    ] {
        view.place_cursor((col, row).into(), area);

        let mut regions = view.view_state().selections().active().regions();

        assert_eq!(regions.next().unwrap().range(), expected..expected);
        assert!(regions.next().is_none());
    }
}

#[test]
fn scrolled_click_starts_at_the_first_visible_grapheme() {
    let config = Config::try_default().unwrap();
    let mut state = ViewState::default();
    let mut buffer = Buffer::new();
    let area = Rect::new(7, 3, 5, 2);

    buffer.set_rope("skip\nab界xyabcdef\nq\n".into());
    state.scroll_view_state_mut().set_latest_content_size(buffer.size());
    state
        .scroll_view_state_mut()
        .set_latest_scroll_view_area_size(PointUsize::new(5, 2));

    let mut view = View::new(&mut state, &mut buffer, &config);

    view.scroll_view_state_mut().scroll_right(2_usize);
    view.scroll_view_state_mut().scroll_down(1_usize);

    for (col, row, expected) in [(7, 3, 7), (8, 3, 7), (9, 3, 8), (7, 4, 18)] {
        view.place_cursor((col, row).into(), area);
        assert_eq!(
            view.view_state()
                .selections()
                .active()
                .regions()
                .next()
                .unwrap()
                .range(),
            expected..expected
        );
    }
}
