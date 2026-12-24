use crate::{buffer::Buffer, config::Config, region::Region, selection::Selection, view_state::ViewState};
use crossterm::event::MouseEvent;
use mkutils::{Interval, PointIsize, PointUsize, ScrollView, ScrollViewState, Utils};
use num::traits::ConstOne;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line as RatatuiLine, Span},
};
use std::ops::Neg;

pub struct View<'a> {
    view_state: &'a mut ViewState,
    buffer: &'a mut Buffer,
    config: &'a Config,
}

impl<'a> View<'a> {
    const SCROLL_COUNT: PointUsize = PointUsize::new(usize::ONE, usize::ONE);

    pub fn new(view_state: &'a mut ViewState, buffer: &'a mut Buffer, config: &'a Config) -> Self {
        // Another view can shorten or undo this shared buffer between two events.
        view_state
            .selections_mut()
            .active_mut()
            .clamp(buffer.rope().len_extended_graphemes());

        Self {
            view_state,
            buffer,
            config,
        }
    }

    pub const fn buffer(&self) -> &Buffer {
        self.buffer
    }

    pub const fn view_state(&self) -> &ViewState {
        self.view_state
    }

    pub const fn into_view_state(self) -> &'a mut ViewState {
        self.view_state
    }

    pub fn move_forward(&mut self) {
        self.view_state.selections_mut().active_mut().translate(isize::ONE);
        self.view_state
            .selections_mut()
            .active_mut()
            .clamp(self.buffer.rope().len_extended_graphemes());
        self.view_state.follow_cursor = true;
    }

    pub fn move_backward(&mut self) {
        self.view_state.selections_mut().active_mut().translate(-isize::ONE);
        self.view_state.follow_cursor = true;
    }

    fn move_with(&mut self, point_offset: PointIsize) {
        let translated = |region: &Region| {
            let offset = self.buffer.rope().translated(region.begin(), &point_offset);
            let count = offset.text_summary.length.extended_graphemes.cast_or_max::<isize>();
            let count = offset.is_forward.if_else(count, count.neg());

            region
                .translated(count)
                .clamped_to_buffer(self.buffer.rope().len_extended_graphemes())
        };
        let new_regions = self.view_state.selections().active().regions().map(translated);

        if let Some(new_active_selection) = Selection::from_regions(new_regions) {
            self.view_state.set_active_selection(new_active_selection);
        }
    }

    pub fn move_up(&mut self) {
        self.move_with(isize::ONE.neg().into_point_y());
    }

    pub fn move_down(&mut self) {
        self.move_with(isize::ONE.into_point_y());
    }

    pub fn replace(&mut self, text: &str) {
        self.buffer
            .edit(self.view_state.selections_mut().active_mut(), Some(text));
        self.view_state.follow_cursor = true;
    }

    pub fn delete(&mut self) {
        self.buffer.edit(self.view_state.selections_mut().active_mut(), None);
        self.view_state.follow_cursor = true;
    }

    pub fn undo(&mut self) {
        if let Some(selection) = self.buffer.undo() {
            self.view_state.set_active_selection(selection);
        }
    }

    pub fn redo(&mut self) {
        if let Some(selection) = self.buffer.redo() {
            self.view_state.set_active_selection(selection);
        }
    }

    pub fn line_num_width(&self) -> usize {
        self.buffer.size().y.ilog10().incremented().cast_or_max()
    }

    pub fn on_mouse_event(&mut self, mouse_event: MouseEvent) {
        self.manual_scroll().on_scroll(mouse_event.kind, Self::SCROLL_COUNT);
    }

    pub fn manual_scroll(&mut self) -> &mut ScrollViewState {
        self.view_state.follow_cursor = false;
        self.scroll_view_state_mut()
    }

    fn display_grapheme(grapheme: &str) -> &str {
        (grapheme.is_newline() || grapheme == "\t").if_else(" ", grapheme)
    }

    // The rope scrolls by grapheme, whereas the editor width is in terminal cells.
    // A shared mkutils cell-to-grapheme mapping could serve both cursor-follow and mouse hit testing;
    // it must use the same tab and newline widths as rendering.
    fn cursor_left_edge(&self, cursor: PointUsize, width: usize, left: usize) -> usize {
        let start = left.clamp((cursor.x + 1).saturating_sub(width), cursor.x);
        let mut lines = self.buffer.rope().lines(cursor.y..cursor.y + 1, start..cursor.x + 1);
        let widths = lines
            .next_line()
            .into_iter()
            .flatten()
            .map(|atom| Span::raw(Self::display_grapheme(atom.extended_grapheme)).width())
            .collect::<Vec<_>>();
        // EOF has no atom but the insertion caret still takes one cell.
        let mut cells = usize::from(widths.len() <= cursor.x - start);

        for (index, span_width) in widths.into_iter().enumerate().rev() {
            cells += span_width;
            if cells > width {
                return (start + index + 1).min(cursor.x);
            }
        }

        start
    }

    pub fn prepare_viewport(&mut self, area: Rect) {
        let size = self.buffer.size();
        let offset = self.scroll_view_state().scroll_offset();
        let scroll = self.scroll_view_state_mut();

        scroll.set_latest_content_size(size);
        scroll.set_latest_scroll_view_area_size(area.as_size().into());

        if area.is_empty() {
            return;
        }

        let max = scroll.max_scroll_offset();
        // With a mkutils bounds update that clamps both axes, start from the resulting offset and
        // compute follow deltas from it. The offset saved before the update may no longer be current.
        let mut left = offset.x.min(max.x);
        let mut top = offset.y.min(max.y);

        let cursor_index = self
            .view_state
            .selections()
            .active()
            .regions()
            .next()
            .map(Region::cursor);

        if self.view_state.follow_cursor
            && let Some(index) = cursor_index
        {
            let cursor = self.buffer.rope().point_from_index(index);

            left = self.cursor_left_edge(cursor, area.width.into(), left);
            top = top.clamp((cursor.y + 1).saturating_sub(area.height.into()), cursor.y);

            // Wide graphemes can require scrolling farther than the grapheme-count size implies.
            let size = PointUsize::new(size.x.max(left + usize::from(area.width)), size.y);

            self.scroll_view_state_mut().set_latest_content_size(size);
        }

        let scroll = self.scroll_view_state_mut();

        if left > offset.x {
            scroll.scroll_right(left - offset.x);
        } else if left < offset.x {
            scroll.scroll_left(offset.x - left);
        }
        if top > offset.y {
            scroll.scroll_down(top - offset.y);
        } else if top < offset.y {
            scroll.scroll_up(offset.y - top);
        }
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
        let rope = self.buffer.rope();
        let active_selection = self.view_state.selections().active();

        for (row, row_area) in rows
            .take_while(|row| *row <= rope.len_newlines())
            .zip(content_area.rows())
        {
            let mut atoms = rope.atoms_at_line(row);
            let mut rope_line = atoms.line();

            rope_line.advance(cols.start);
            let mut line = rope_line
                .take(cols.len())
                .map(|atom| {
                    let extended_grapheme = Self::display_grapheme(atom.extended_grapheme);

                    active_selection
                        .contains_point(atom.offset.length.extended_graphemes)
                        .if_else(Modifier::REVERSED, Modifier::empty())
                        .stylize(extended_grapheme)
                })
                .collect::<RatatuiLine>();

            if row == rope.len_newlines()
                && cols.contains(&rope.line_lengths().last)
                && active_selection.contains_point(rope.len_extended_graphemes())
            {
                line.push_span(Modifier::REVERSED.stylize(" "));
            }

            line.render_to(frame, row_area);
        }
    }

    fn scroll_bar_style(&self) -> Style {
        Style::default().fg(self.config.gutter_fg_rgb().into())
    }
}
