use crate::{buffer::Buffer, config::Config, region::Region, selection::Selection, view_state::ViewState};
use derive_more::Constructor;
use mkutils::{Interval, PointIsize, PointUsize, Rope, ScrollView, ScrollViewState, Utils};
use num::traits::{ConstOne, ConstZero};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
};
use std::ops::Neg;

#[derive(Constructor)]
pub struct View<'a> {
    view_state: &'a mut ViewState,
    buffer: &'a mut Buffer,
    config: &'a Config,
}

impl<'a> View<'a> {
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
    }

    pub fn move_backward(&mut self) {
        self.view_state.selections_mut().active_mut().translate(-isize::ONE);
    }

    fn move_with(&mut self, point_offset: PointIsize) {
        let translated = |region: &Region| {
            let offset = self.buffer.rope().translated(region.begin(), &point_offset);
            let count = offset.text_summary.length.extended_graphemes.cast_or_max::<isize>();
            let count = offset.is_forward.if_else(count, count.neg());

            region.translated(count)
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

    pub fn buffer_rope_and_active_selection(&mut self) -> (&mut Rope, &mut Selection) {
        (self.buffer.rope_mut(), self.view_state.selections_mut().active_mut())
    }

    pub fn replace(&mut self, text: &str) {
        let (buffer_rope, active_selection) = self.buffer_rope_and_active_selection();

        for region in active_selection.regions().rev() {
            buffer_rope.replace(region.range(), text);
        }

        active_selection.translate(text.extended_graphemes().count().cast_or_max());
    }

    pub fn delete(&mut self) {
        let (buffer_rope, active_selection) = self.buffer_rope_and_active_selection();
        let mut new_regions = Vec::new();

        for region in active_selection.regions().rev() {
            let delete_range = if region.is_empty() && !region.begins_at(&usize::ZERO) {
                region.translated(-isize::ONE).expanded(isize::ONE).range()
            } else {
                region.range()
            };

            buffer_rope.delete(delete_range);
            new_regions.push(region.begin().decremented().into());
        }

        if let Some(new_active_selection) = Selection::from_regions(new_regions) {
            self.view_state.set_active_selection(new_active_selection);
        }
    }

    pub fn line_num_width(&self) -> usize {
        self.buffer.content_size().y.ilog10().incremented().cast_or_max()
    }

    pub fn update_scroll_view_state(&mut self, buffer_area: Rect) {
        let buffer_content_size = self.buffer.content_size();
        let curr_buffer_area_size = buffer_area.as_size().convert::<PointUsize>();
        let scroll_view_state = self.scroll_view_state_mut();
        let prev_buffer_area_width = scroll_view_state.latest_scroll_view_area_size().x;

        scroll_view_state.set_latest_sizes(buffer_content_size, curr_buffer_area_size);

        // NOTE: reset the scroll time (so the scroll bar can appear) if the buffer content previously fit horizontally
        // in the buffer area but no longer does
        if buffer_content_size.x <= prev_buffer_area_width
            && !buffer_area.is_empty()
            && curr_buffer_area_size.x < buffer_content_size.x
        {
            scroll_view_state.reset_latest_scroll_time();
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
        let offset = self.scroll_view_state().scroll_offset();
        let right = offset.x.saturating_add(content_area.width.into());
        let selection = self.view_state.selections().active();
        let rope = self.buffer.rope();

        for (row, area) in (offset.y..=rope.len_newlines()).zip(content_area.rows()) {
            let (grapheme, mut column) = self.buffer.render_start(row, offset.x);
            let mut atoms = rope.atoms_at_line(row);
            let mut line = atoms.line();

            line.advance(grapheme);

            for atom in line {
                if column >= right {
                    break;
                }
                let (symbol, width) = Buffer::display_atom(atom.extended_grapheme);
                let start = column.max(offset.x);

                column += width;

                let visible = column.min(right).saturating_sub(start);
                let Some(symbol) = symbol.filter(|_| visible > 0) else { continue };
                let x = area.x + (start - offset.x).cast_or_max::<u16>();
                let modifier = selection
                    .contains_point(atom.offset.length.extended_graphemes)
                    .if_else(Modifier::REVERSED, Modifier::empty());
                let style = Style::default().add_modifier(modifier);

                if visible == width {
                    frame.buffer_mut().set_string(x, area.y, symbol, style);
                } else {
                    for clipped_x in x..x + visible.cast_or_max::<u16>() {
                        frame.buffer_mut()[(clipped_x, area.y)].set_symbol(" ").set_style(style);
                    }
                }
            }
        }
    }

    fn scroll_bar_style(&self) -> Style {
        Style::default().fg(self.config.gutter_fg_rgb().into())
    }
}
