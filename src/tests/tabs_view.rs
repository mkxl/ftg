use crate::{config::Config, tabs_view_state::TabsViewState};
use mkutils::{ScrollView, ScrollViewState, ScrollWhen};
use ratatui::{Terminal, backend::TestBackend, buffer::Buffer, layout::Rect};
use std::time::Duration;
use ulid::Ulid;

fn tabs(count: usize) -> TabsViewState {
    let mut state = TabsViewState::new();

    for index in 0..count {
        state.push(Ulid::new(), Some(format!("/dir/file{index}").into()));
    }

    state
}

fn draw(state: &mut TabsViewState, area: Rect) -> Buffer {
    let config = Config::try_default().unwrap();
    let mut terminal = Terminal::new(TestBackend::new(20, 20)).unwrap();

    terminal
        .draw(|frame| {
            state.get_tabs_view(&config).render(frame, area);
        })
        .unwrap();

    let buffer = terminal.backend().buffer();

    for position in buffer.area.positions().filter(|&p| !area.contains(p)) {
        assert_eq!(buffer[position].symbol(), " ", "drew outside tab pane at {position:?}");
    }

    buffer.clone()
}

#[test]
fn arrows_track_clipped_tab_rows_after_scrollbars_expire() {
    let mut state = tabs(3);
    let area = Rect::new(2, 2, 15, 7); // Six tab rows plus the scrollbar gutter.
    *state.scroll_view_state_mut() = ScrollViewState::new(ScrollWhen::ForLargeContent, Some(Duration::ZERO));
    let top = draw(&mut state, area);

    assert_eq!(top[(16, 2)].symbol(), " ");
    assert_eq!(top[(16, 8)].symbol(), "↓");
    assert_eq!(top[(3, 7)].symbol(), "f"); // Only border and title of file1 fit.
    assert_eq!(top[(3, 8)].symbol(), " ");
    state.scroll_view_state_mut().scroll_down(2_usize);

    let middle = draw(&mut state, area);

    assert!(!state.scroll_view_state().should_render_scroll_bars());
    assert_eq!(middle[(16, 2)].symbol(), "↑");
    assert_eq!(middle[(16, 8)].symbol(), "↓");
    assert_eq!(middle[(3, 2)].symbol(), "/"); // First visible row is file0's path.
    state.scroll_view_state_mut().scroll_down(usize::MAX);

    let bottom = draw(&mut state, area);

    assert_eq!(bottom[(16, 2)].symbol(), "↑");
    assert_eq!(bottom[(16, 8)].symbol(), " ");
    assert_eq!(bottom[(2, 7)].symbol(), "╰");

    let exact_fit = draw(&mut state, Rect::new(2, 2, 15, 13));

    assert_eq!(exact_fit[(16, 2)].symbol(), " ");
    assert_eq!(exact_fit[(16, 14)].symbol(), " ");
    assert_eq!(exact_fit[(3, 3)].symbol(), "f");
}

#[test]
fn one_clipped_row_is_reachable_with_the_scrollbar_visible() {
    let area = Rect::new(4, 3, 10, 8);
    let mut state = tabs(2);

    assert_eq!(draw(&mut state, area)[(13, 10)].symbol(), "↓");
    state.scroll_view_state_mut().scroll_down(4_usize);

    let bottom = draw(&mut state, area);

    assert_eq!(state.scroll_view_state().scroll_offset().y, 1);
    assert_eq!(bottom[(13, 3)].symbol(), "↑");
    assert_eq!(bottom[(4, 9)].symbol(), "╰");
    assert_eq!(bottom[(13, 10)].symbol(), " ");
}

#[test]
fn one_cell_pane_can_show_either_or_both_directions() {
    let area = Rect::new(5, 5, 1, 1);
    let mut state = tabs(2);

    assert_eq!(draw(&mut state, area)[(5, 5)].symbol(), "↓");
    state.scroll_view_state_mut().scroll_down(4_usize);
    assert_eq!(draw(&mut state, area)[(5, 5)].symbol(), "↕");
    state.scroll_view_state_mut().scroll_down(4_usize);
    assert_eq!(draw(&mut state, area)[(5, 5)].symbol(), "↑");
    assert_eq!(draw(&mut tabs(0), area)[(5, 5)].symbol(), " ");
    draw(&mut state, Rect::new(5, 5, 0, 2));
    draw(&mut state, Rect::new(5, 5, 2, 0));
}
