use crate::{buffer::Buffer, config::Config, region::Region, selection::Selection, view::View, view_state::ViewState};
use mkutils::ScrollView;
use ratatui::{Terminal, backend::TestBackend, style::Modifier};

#[test]
fn horizontal_extension_shrinks_and_reverses_at_the_original_anchor() {
    let mut region = Region::from_offset(2);

    for (step, range) in [
        (-1, 1..2),
        (-1, 0..2),
        (-1, 0..2),
        (1, 1..2),
        (1, 2..2),
        (1, 2..3),
        (1, 2..4),
        (1, 2..4),
        (-1, 2..3),
        (-1, 2..2),
        (-1, 1..2),
    ] {
        region = region.extended(step, 4);

        assert_eq!(region.range(), range);
    }
}

#[test]
fn horizontal_extension_clamps_stale_endpoints_before_moving() {
    let region = Region::from_offset(10);

    assert_eq!(region.extended(-1, 4).range(), 3..4);
    assert_eq!(region.extended(1, 4).range(), 4..4);
    assert_eq!(region.extended(1, 0).range(), 0..0);
    assert_eq!(region.extended(-1, 0).range(), 0..0);
    assert_eq!(Region::new(2, 7, false).extended(1, 4).range(), 3..4);
}

#[test]
fn horizontal_extension_moves_each_head_and_normalizes_touching_regions() {
    let mut selection = Selection::from_regions([Region::new(0, 2, false), Region::from_offset(4)]).unwrap();

    selection.extend(1, 5);
    assert_eq!(selection.regions().map(Region::range).collect::<Vec<_>>(), [1..2, 4..5]);
    selection.extend(-1, 5);
    assert_eq!(selection.regions().map(Region::range).collect::<Vec<_>>(), [0..2, 4..4]);
    selection.extend(-1, 5);
    selection.extend(-1, 5);

    assert_eq!(selection.regions().count(), 1);
    assert_eq!(selection.regions().next().unwrap().range(), 0..4);
    selection.extend(1, 5);
    assert_eq!(selection.regions().next().unwrap().range(), 1..4);
}

#[test]
fn highlights_only_selected_graphemes_and_keeps_collapsed_carets_visible() {
    let config = Config::try_default().unwrap();
    let mut buffer = Buffer::new();
    let mut state = ViewState::new(buffer.buffer_id(), None);
    let mut terminal = Terminal::new(TestBackend::new(4, 1)).unwrap();

    buffer.set_rope("abcd".into());
    state.set_active_selection(Region::from_offset(1).into());

    let mut view = View::new(&mut state, &mut buffer, &config);

    for (step, highlighted) in [(1, 1..2), (1, 1..3), (-1, 1..2), (-1, 1..2), (-1, 0..1)] {
        view.extend_selection(step);
        terminal.draw(|frame| view.render_content(frame, frame.area())).unwrap();

        for x in 0..4 {
            let cell = &terminal.backend().buffer()[(x, 0)];

            assert_eq!(cell.modifier.contains(Modifier::REVERSED), highlighted.contains(&x));
        }
    }
}
