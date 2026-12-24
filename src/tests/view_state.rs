use crate::{region::Region, selection::Selection, view_state::ViewState};

fn regions(selection: &Selection) -> Vec<Region> {
    selection.regions().cloned().collect()
}

#[test]
fn split_in_place_keeps_neighbors_and_first_region_active() {
    let mut state = ViewState::default();
    let selections = state.selections_mut();
    let active = Selection::from_regions([Region::new(8, 2, true), Region::new(2, 3, false)]).unwrap();
    let tail = Selection::from_regions([Region::from_offset(5), Region::from_offset(12)]).unwrap();

    selections.push(active);
    selections.push(tail);
    selections.set_active_index(1);
    state.split_selection();
    state.split_selection(); // Already a singleton.

    assert_eq!(state.selections().active_index(), 1);
    assert_eq!(
        state.selections().as_slice().iter().map(regions).collect::<Vec<_>>(),
        [
            vec![Region::ZERO],
            vec![Region::new(2, 3, false)],
            vec![Region::new(8, 2, true)],
            vec![Region::from_offset(5), Region::from_offset(12)],
        ]
    );
}

#[test]
fn merge_coalesces_ranges_and_cursors_prioritizing_active_range_direction() {
    let mut state = ViewState::default();
    let first = Selection::from_regions([Region::new(1, 3, true), Region::from_offset(16)]).unwrap();
    let active = Selection::from_regions([Region::new(4, 4, false), Region::from_offset(16)]).unwrap();
    let last = Selection::from_regions([Region::from_offset(5), Region::new(7, 4, true)]).unwrap();

    state.set_active_selection(first);
    state.selections_mut().push(active);
    state.selections_mut().push(last);
    state.selections_mut().set_active_index(1);
    state.merge_selections();
    state.merge_selections(); // Already a single selection.

    assert_eq!(state.selections().as_slice().len(), 1);
    assert_eq!(state.selections().active_index(), 0);
    assert_eq!(
        regions(state.selections().active()),
        [Region::new(1, 10, false), Region::from_offset(16)]
    );
}
