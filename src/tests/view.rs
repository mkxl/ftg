use crate::{buffer::Buffer, config::Config, region::Region, selection::Selection, view::View, view_state::ViewState};
use std::ops::Range;

fn with_view<const N: usize>(text: &str, regions: [Region; N], check: impl FnOnce(&mut View)) {
    let mut buffer = Buffer::new();
    let mut state = ViewState::new(buffer.buffer_id(), None);
    let config = Config::try_default().unwrap();
    let mut regions = regions.into_iter();
    let mut selection = Selection::from(regions.next().unwrap());

    for region in regions {
        selection.insert(region);
    }
    *state.selections_mut().active_mut() = selection;
    buffer.set_rope(text.into());
    check(&mut View::new(&mut state, &mut buffer, &config));
}

fn ranges(view: &View) -> Vec<Range<usize>> {
    view.view_state()
        .selections()
        .active()
        .regions()
        .map(Region::range)
        .collect()
}

#[test]
fn replace_tracks_each_cursor_across_insertions_and_replacements() {
    with_view("0123456789", [1.into(), Region::new(3, 3, false), 8.into()], |view| {
        view.replace("λ👩‍💻");
        assert_eq!(view.buffer().rope().to_string(), "0λ👩‍💻12λ👩‍💻67λ👩‍💻89");
        assert_eq!(ranges(view), [3..3, 7..7, 11..11]);
        view.replace("!");
        assert_eq!(view.buffer().rope().to_string(), "0λ👩‍💻!12λ👩‍💻!67λ👩‍💻!89");
    });
}

#[test]
fn backspace_deletes_exact_ranges_and_merges_adjacent_cursors() {
    with_view(
        "αβγδεζηθ",
        [0.into(), 1.into(), Region::new(3, 2, false), 7.into(), 8.into()],
        |view| {
            view.delete();
            assert_eq!(view.buffer().rope().to_string(), "βγζ");
            assert_eq!(ranges(view), [0..0, 2..2, 3..3]);
        },
    );
}

#[test]
fn movement_clamps_grapheme_cursors_and_whole_regions() {
    with_view("a👩‍💻\nb", [0.into(), Region::new(2, 2, false)], |view| {
        view.move_backward();
        assert_eq!(ranges(view), [0..0, 1..3]);
        view.move_forward();
        assert_eq!(ranges(view), [1..1, 2..4]);
        view.move_down();
        assert!(ranges(view).iter().all(|range| range.end <= 4));
    });
    with_view("👩‍💻", [0.into(), 1.into()], |view| {
        view.move_forward();
        assert_eq!(ranges(view), vec![1..1]);
        view.move_forward();
        assert_eq!(ranges(view), vec![1..1]);
    });
}

#[test]
fn cursors_beyond_a_shortened_shared_buffer_edit_eof_once() {
    with_view("ab", [2.into(), 4.into(), 7.into()], |view| {
        view.replace("!");
        assert_eq!(view.buffer().rope().to_string(), "ab!");
        assert_eq!(ranges(view), vec![3..3]);
    });
}
