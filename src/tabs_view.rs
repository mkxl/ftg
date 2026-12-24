use crate::{config::Config, tabs_view_state::TabsViewState, ui::Ui, view_state::ViewState};
use crossterm::event::MouseEvent;
use mkutils::{PointUsize, ScrollView, ScrollViewState, Utils};
use num::traits::ConstOne;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Style, Styled},
    widgets::Borders,
};
use std::time::Instant;

pub struct TabsView<'a> {
    config: &'a Config,
    tabs_view_state: &'a mut TabsViewState,
}

impl<'a> TabsView<'a> {
    const TAB_HEIGHT: u16 = 4;
    const SCROLL_COUNT: PointUsize = PointUsize::new(usize::ONE, Self::TAB_HEIGHT as usize);

    pub const fn new(config: &'a Config, tabs_view_state: &'a mut TabsViewState) -> Self {
        Self {
            config,
            tabs_view_state,
        }
    }

    fn view_state_width(view_state: &ViewState) -> usize {
        mkutils::max!(
            view_state.title().len_extended_graphemes(),
            view_state.filepath_title().len_extended_graphemes(),
        )
    }

    fn get_content_size(&self, gutter: u16) -> PointUsize {
        let view_states = self.tabs_view_state.as_slice();
        let width = view_states.iter().map(Self::view_state_width).max().unwrap_or_default();
        let height = view_states
            .len()
            .saturating_mul(Self::TAB_HEIGHT.into())
            .saturating_add(gutter.into());

        PointUsize::new(width, height)
    }

    pub fn on_mouse_event(&mut self, mouse_event: MouseEvent) {
        self.scroll_view_state_mut()
            .on_scroll(mouse_event.kind, Self::SCROLL_COUNT);
    }

    fn render_tab(&self, frame: &mut Frame, area: Rect, index: usize, view_state: &ViewState, first_row: u16) {
        let scroll_x = self.scroll_view_state().scroll_offset().x;
        let colors = self
            .config
            .color_scheme
            .tabs
            .get(self.tabs_view_state.active_index() == Some(index));
        let title = view_state.title().extended_grapheme_substring(scroll_x..).into_line();
        let filepath = view_state.filepath_title();
        let path = filepath
            .extended_grapheme_substring(scroll_x..)
            .into_line()
            .set_style(colors.filepath);
        let mut borders = Borders::LEFT | Borders::RIGHT;

        borders.set(Borders::TOP, first_row == 0);
        borders.set(Borders::BOTTOM, first_row + area.height == Self::TAB_HEIGHT);
        vec![title, path]
            .into_paragraph()
            .scroll((first_row.saturating_sub(1), 0))
            .set_style(colors.tab)
            .block(Ui::rounded_bordered_block().borders(borders))
            .render_to(frame, area);
    }

    fn render_indicators(&self, frame: &mut Frame, pane: Rect) {
        let state = self.scroll_view_state();
        let start = state.scroll_offset().y;
        let above = start > 0;
        let below = start < state.max_scroll_offset().y;
        let x = pane.right() - 1;
        let style = Style::from(self.config.color_scheme.main).bold();
        let mut mark = |y, symbol: &str| frame.buffer_mut().set_string(x, y, symbol, style);

        if above && below && pane.height == 1 {
            mark(pane.y, "↕");
            return;
        }
        if above {
            mark(pane.y, "↑");
        }
        if below {
            mark(pane.bottom() - 1, "↓");
        }
    }
}

impl ScrollView for TabsView<'_> {
    fn scroll_view_state(&self) -> &ScrollViewState {
        self.tabs_view_state.scroll_view_state()
    }

    fn scroll_view_state_mut(&mut self) -> &mut ScrollViewState {
        self.tabs_view_state.scroll_view_state_mut()
    }

    fn render_content(&self, frame: &mut Frame, area: Rect) {
        let start = self.scroll_view_state().scroll_offset().y;
        let height = usize::from(Self::TAB_HEIGHT);
        let mut first_row = (start % height).cast_or_max::<u16>();
        let mut y = area.y;

        for (index, view_state) in self.tabs_view_state.as_slice().iter().enumerate().skip(start / height) {
            if y >= area.bottom() {
                break;
            }

            let rows = (Self::TAB_HEIGHT - first_row).min(area.bottom() - y);
            let tab_area = Rect::new(area.x, y, area.width, rows);

            self.render_tab(frame, tab_area, index, view_state, first_row);
            y += rows;
            first_row = 0;
        }
    }

    fn render(&mut self, frame: &mut Frame, pane: Rect) -> Option<Instant> {
        if pane.is_empty() {
            return None;
        }

        // Include the reserved bottom row in scroll geometry so the final tab can scroll fully into view.
        let show_gutters = pane.width > 1 && pane.height > 1;
        let gutter = u16::from(show_gutters);
        let area = Rect::new(pane.x, pane.y, pane.width - gutter, pane.height - gutter);
        let content_size = self.get_content_size(gutter);
        let state = self.scroll_view_state_mut();

        state.set_latest_content_size(content_size);
        state.set_latest_scroll_view_area_size(pane.as_size().into());
        // Remove this corrective scroll when mkutils clamps offsets on bounds changes.
        // Resizing a pane should not count as wheel input or restart the scrollbar timeout.
        let excess = state.scroll_offset().y.saturating_sub(state.max_scroll_offset().y);

        if excess > 0 {
            state.scroll_up(excess);
        }
        self.render_content(frame, area);

        let hide_time = show_gutters.then(|| self.render_scroll_bars(frame, pane)).flatten();

        self.render_indicators(frame, pane);
        hide_time
    }

    fn scroll_bar_style(&self) -> Style {
        Style::default().fg(self.config.gutter_fg_rgb().into())
    }
}
