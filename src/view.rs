use crate::{buffer::Buffer, config::Config, region::Region, selection::Selection, view_state::ViewState};
use crossterm::event::MouseEvent;
use derive_more::Constructor;
use mkutils::{Interval, PointIsize, PointUsize, Rope, SaturatingAddSigned, ScrollView, ScrollViewState, Utils};
use num::traits::ConstOne;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::Line as RatatuiLine,
};
use std::ops::Neg;

#[derive(Constructor)]
pub struct View<'a> {
    view_state: &'a mut ViewState,
    buffer: &'a mut Buffer,
    config: &'a Config,
}

impl<'a> View<'a> {
    const SCROLL_COUNT: PointUsize = PointUsize::new(usize::ONE, usize::ONE);

    pub const fn buffer(&self) -> &Buffer {
        self.buffer
    }

    pub const fn view_state(&self) -> &ViewState {
        self.view_state
    }

    pub const fn into_view_state(self) -> &'a mut ViewState {
        self.view_state
    }

    fn move_regions(&mut self, destination: impl Fn(&Rope, usize) -> usize) {
        let rope = self.buffer.rope();
        let limit = Rope::len_extended_graphemes(rope);

        let regions = self
            .view_state
            .selections()
            .active()
            .regions()
            .map(|region| region.moved_to(destination(rope, region.begin().min(limit)), limit));

        if let Some(selection) = Selection::from_regions(regions) {
            self.view_state.set_active_selection(selection);
        }
    }

    pub fn move_forward(&mut self) {
        self.move_regions(|_, begin| begin.saturating_add(1));
    }

    pub fn move_backward(&mut self) {
        self.move_regions(|_, begin| begin.saturating_sub(1));
    }

    fn move_with(&mut self, point_offset: PointIsize) {
        self.move_regions(|rope, begin| {
            let point = rope.point_from_index(begin).saturating_add_signed(&point_offset);

            rope.index_from_point(point)
        });
    }

    pub fn move_up(&mut self) {
        self.move_with(isize::ONE.neg().into_point_y());
    }

    pub fn move_down(&mut self) {
        self.move_with(isize::ONE.into_point_y());
    }

    pub fn buffer_rope_and_active_selection(&mut self) -> (&mut Rope, &mut Selection) {
        (self.buffer.rope_mut(), self.view_state.selections_mut().active_mut())
    }

    pub fn replace(&mut self, text: &str) {
        self.edit(text, false);
    }

    pub fn delete(&mut self) {
        self.edit("", true);
    }

    fn edit(&mut self, text: &str, backspace: bool) {
        let (rope, selection) = self.buffer_rope_and_active_selection();
        let limit = Rope::len_extended_graphemes(rope);
        let inserted = text.extended_graphemes().count();
        let mut previous_end = 0;
        let mut previous_cursor = 0;

        // Another view may have shortened this buffer. Normalize clipped regions before
        // editing so multiple stale cursors at EOF perform only one edit.
        if selection.regions().next_back().is_some_and(|last| last.end() > limit) {
            selection.map_regions(|region| region.clipped(limit));
        }
        selection.map_regions(|region| {
            let mut range = region.range();

            if backspace && range.is_empty() {
                range.start = range.start.saturating_sub(1);
            }

            // Only the gap since the preceding edit remains in original coordinates.
            let start = previous_cursor + (range.start - previous_end);
            let end = start + range.len();

            rope.replace(start..end, text);
            previous_end = range.end;
            previous_cursor = start + inserted;
            Region::from_offset(previous_cursor)
        });
    }

    pub fn line_num_width(&self) -> usize {
        self.buffer.size().y.ilog10().incremented().cast_or_max()
    }

    pub fn on_mouse_event(&mut self, mouse_event: MouseEvent) {
        self.scroll_view_state_mut()
            .on_scroll(mouse_event.kind, Self::SCROLL_COUNT);
    }
}

impl ScrollView for View<'_> {
    fn scroll_view_state(&self) -> &ScrollViewState {
        self.view_state.scroll_view_state()
    }

    fn scroll_view_state_mut(&mut self) -> &mut ScrollViewState {
        self.view_state.scroll_view_state_mut()
    }

    fn render_content(&self, frame: &mut Frame, content_area: Rect) {
        let scroll_offset = self.scroll_view_state().scroll_offset();
        let rows = scroll_offset.y.range_from_len(content_area.height.into());
        let cols = scroll_offset.x.range_from_len(content_area.width.into());
        let mut rope_lines = self.buffer.rope().lines(rows, cols);
        let mut row_areas = content_area.rows();
        let active_selection = self.view_state.selections().active();

        while let Some(rope_line) = rope_lines.next_line() {
            let Some(row_area) = row_areas.next() else { break };

            rope_line
                .map(|atom| {
                    let extended_grapheme = atom.extended_grapheme.is_newline().if_else(" ", atom.extended_grapheme);

                    active_selection
                        .contains_point(atom.offset.length.extended_graphemes)
                        .if_else(Modifier::REVERSED, Modifier::empty())
                        .stylize(extended_grapheme)
                })
                .collect::<RatatuiLine>()
                .render_to(frame, row_area);
        }
    }

    fn scroll_bar_style(&self) -> Style {
        Style::default().fg(self.config.gutter_fg_rgb().into())
    }
}
