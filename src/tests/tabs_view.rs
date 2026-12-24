use crate::{config::Config, tabs_view_state::TabsViewState};
use crossterm::event::{KeyModifiers, MouseEvent, MouseEventKind};
use mkutils::ScrollView;
use ratatui::{Terminal, backend::TestBackend, layout::Rect};
use ulid::Ulid;

fn open_tabs(tabs: &mut TabsViewState, titles: &str) {
    for title in titles.chars() {
        tabs.push(Ulid::new(), Some(title.to_string().into()));
    }
}

fn draw_titles(tabs: &mut TabsViewState, config: &Config, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(20, 32)).unwrap();
    let area = Rect::new(0, 0, width, height);
    let frame = terminal
        .draw(|frame| {
            tabs.get_tabs_view(config).render(frame, area);
        })
        .unwrap();

    // Read the title cell from each complete tab.
    (0..height.saturating_sub(1) / 4)
        .map(|index| frame.buffer[(1, 4 * index + 1)].symbol())
        .collect()
}

#[test]
fn first_layout_opens_the_last_page_and_activation_scrolls_minimally() {
    let config = Config::try_default().unwrap();
    let mut tabs = TabsViewState::new();

    open_tabs(&mut tabs, "ABCDEFG");
    assert_eq!(draw_titles(&mut tabs, &config, 0, 15), "   ");
    assert_eq!(draw_titles(&mut tabs, &config, 20, 15), "EFG");

    tabs.cycle_prev();
    assert_eq!(draw_titles(&mut tabs, &config, 20, 15), "EFG");
    tabs.cycle_next();
    tabs.cycle_next();
    assert_eq!(draw_titles(&mut tabs, &config, 20, 15), "ABC");
    tabs.cycle_prev();
    assert_eq!(draw_titles(&mut tabs, &config, 20, 15), "EFG");

    open_tabs(&mut tabs, "H");
    assert_eq!(draw_titles(&mut tabs, &config, 20, 15), "FGH");
}

#[test]
fn resize_reveals_the_active_tab_but_ordinary_draws_preserve_wheel_scrolling() {
    let config = Config::try_default().unwrap();
    let mut tabs = TabsViewState::new();
    let scroll_up = MouseEvent {
        kind: MouseEventKind::ScrollUp,
        column: 2,
        row: 2,
        modifiers: KeyModifiers::NONE,
    };

    open_tabs(&mut tabs, "ABCDEF");
    assert_eq!(draw_titles(&mut tabs, &config, 20, 25), "ABCDEF");
    assert_eq!(draw_titles(&mut tabs, &config, 20, 10), "EF");
    tabs.get_tabs_view(&config)
        .on_mouse_event(scroll_up, Rect::new(0, 0, 20, 10));
    assert_eq!(draw_titles(&mut tabs, &config, 20, 10), "DE");
    assert_eq!(tabs.active_index(), Some(5));
    tabs.cycle_prev();
    tabs.cycle_next();
    assert_eq!(draw_titles(&mut tabs, &config, 20, 10), "EF");
    assert_eq!(draw_titles(&mut tabs, &config, 20, 2), "");
    assert_eq!(tabs.scroll_view_state().scroll_offset().y, 20);
    assert_eq!(draw_titles(&mut tabs, &config, 20, 17), "CDEF");

    // A wheel event arriving after activation but before the next frame takes precedence.
    open_tabs(&mut tabs, "G");
    tabs.get_tabs_view(&config)
        .on_mouse_event(scroll_up, Rect::new(0, 0, 20, 17));
    assert_eq!(draw_titles(&mut tabs, &config, 20, 17), "CDEF");
}
