use crate::{config::Config, logs_view::LogsView};
use mkutils::{PointUsize, ScrollView, ScrollViewState, ScrollWhen};
use ratatui::{Terminal, backend::TestBackend, buffer::Buffer, layout::Rect};
use std::time::Duration;

fn draw(config: &Config, state: &mut ScrollViewState, logs: &[String], viewport: Rect) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(24, 12)).unwrap();

    terminal
        .draw(|frame| {
            LogsView::new(state, logs, config).render(frame, viewport);
        })
        .unwrap();

    terminal.backend().buffer().clone()
}

#[test]
fn renders_visible_rows_and_columns_without_splitting_graphemes() {
    let config = Config::try_default().unwrap();
    let mut state = ScrollViewState::new(ScrollWhen::ForLargeContent, Some(Duration::ZERO));
    let logs = ["first\n界e\u{301}abc".into(), "last".into()];
    let viewport = Rect::new(7, 3, 3, 2);

    draw(&config, &mut state, &logs, viewport);
    assert_eq!(state.max_scroll_offset(), PointUsize::new(3, 1));
    state.scroll_down(usize::MAX);
    state.scroll_right(1_usize);

    let frame = draw(&config, &mut state, &logs, viewport);

    assert_eq!(frame[(7, 3)].symbol(), " ");
    assert_eq!(frame[(8, 3)].symbol(), "e\u{301}");
    assert_eq!(frame[(9, 3)].symbol(), "a");
    assert_eq!(frame[(7, 4)].symbol(), "a");
    state.scroll_right(usize::MAX);

    let frame = draw(&config, &mut state, &logs, viewport);

    assert_eq!(frame[(7, 3)].symbol(), "a");
    assert_eq!(frame[(9, 3)].symbol(), "c");
    assert_eq!(frame[(10, 3)].symbol(), " ");
}

#[test]
fn live_logs_follow_only_at_end_and_clamp_after_resize_or_replacement() {
    let config = Config::try_default().unwrap();
    let mut state = ScrollViewState::new(ScrollWhen::ForLargeContent, Some(Duration::ZERO));
    let mut logs: Vec<_> = (0..5).map(|i| format!("row {i}")).collect();
    let viewport = Rect::new(0, 0, 3, 2);

    draw(&config, &mut state, &logs, viewport);
    state.scroll_down(1_usize);
    logs.push("row 5".into());
    draw(&config, &mut state, &logs, viewport);
    assert_eq!(state.scroll_offset().y, 1);

    state.scroll_down(usize::MAX);
    state.scroll_right(usize::MAX);
    logs.push("row 6".into());

    let frame = draw(&config, &mut state, &logs, viewport);

    assert_eq!(state.scroll_offset(), PointUsize::new(2, 5));
    assert_eq!(frame[(2, 1)].symbol(), "6");
    draw(&config, &mut state, &logs, Rect::new(0, 0, 20, 4));
    assert_eq!(state.scroll_offset(), PointUsize::new(0, 3));
    logs.truncate(1);
    draw(&config, &mut state, &logs, viewport);
    assert_eq!(state.scroll_offset(), PointUsize::ZERO);
    draw(&config, &mut state, &[], Rect::default());
    assert_eq!(state.latest_content_size(), PointUsize::ZERO);
}

#[test]
fn one_cell_viewport_can_scroll_to_last_character_without_covering_it() {
    let config = Config::try_default().unwrap();
    let mut state = ScrollViewState::new(ScrollWhen::ForLargeContent, None);
    let logs = ["ab\ncd".into()];
    let viewport = Rect::new(4, 2, 1, 1);

    draw(&config, &mut state, &logs, viewport);
    state.scroll_right(usize::MAX);
    state.scroll_down(usize::MAX);

    let frame = draw(&config, &mut state, &logs, viewport);

    assert_eq!(frame[(4, 2)].symbol(), "d");
}
