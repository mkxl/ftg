use crate::config::Config;
use derive_more::Constructor;
use mkutils::{PointUsize, ScrollView, ScrollViewState, Utils};
use ratatui::{Frame, buffer::CellWidth, layout::Rect, style::Style, text::Span};
use std::time::Instant;

#[derive(Constructor)]
pub struct LogsView<'a> {
    state: &'a mut ScrollViewState,
    logs: &'a [String],
    config: &'a Config,
}

impl LogsView<'_> {
    fn rows(&self) -> impl Iterator<Item = &str> {
        self.logs.iter().flat_map(|entry| entry.split('\n'))
    }

    fn grapheme_width(grapheme: &str) -> usize {
        if grapheme.contains(char::is_control) {
            0
        } else {
            grapheme.cell_width().into()
        }
    }

    fn row_width(row: &str) -> usize {
        if row.is_ascii() {
            row.bytes().filter(|byte| !byte.is_ascii_control()).count()
        } else {
            row.extended_graphemes().map(Self::grapheme_width).sum()
        }
    }

    fn update_bounds(&mut self, viewport: Rect) {
        let offset = self.state.scroll_offset();
        let previous_height = self.state.latest_content_size().y;
        let at_end = previous_height > 0 && offset.y == self.state.max_scroll_offset().y;
        let size = self.rows().fold(PointUsize::ZERO, |size, row| {
            PointUsize::new(size.x.max(Self::row_width(row)), size.y + 1)
        });

        self.state.set_latest_content_size(size);
        self.state.set_latest_scroll_view_area_size(viewport.as_size().into());

        let max = self.state.max_scroll_offset();

        // Once mkutils clamps both offsets on a bounds update, drop the two corrective scrolls.
        // Keep the pre-update `at_end` check: following appended rows is a log-view decision.
        if offset.x > max.x {
            self.state.scroll_left(offset.x - max.x);
        }
        if offset.y > max.y {
            self.state.scroll_up(offset.y - max.y);
        } else if at_end && size.y > previous_height && offset.y < max.y {
            self.state.scroll_down(max.y - offset.y);
        }
    }

    fn render_row(row: &str, mut skip: usize, mut area: Rect, frame: &mut Frame) {
        let mut visible = row;

        // Offsets are terminal columns. Leave a blank cell if the left edge splits a wide grapheme.
        for grapheme in row.extended_graphemes() {
            if skip == 0 {
                break;
            }

            let width = Self::grapheme_width(grapheme);

            visible = &visible[grapheme.len()..];
            if width > skip {
                let padding = (width - skip).cast_or_max::<u16>().min(area.width);

                area.x += padding;
                area.width -= padding;
                break;
            }
            skip -= width;
        }

        Span::raw(visible).render_to(frame, area);
    }
}

impl ScrollView for LogsView<'_> {
    fn scroll_view_state(&self) -> &ScrollViewState {
        self.state
    }

    fn scroll_view_state_mut(&mut self) -> &mut ScrollViewState {
        self.state
    }

    fn render(&mut self, frame: &mut Frame, viewport: Rect) -> Option<Instant> {
        self.update_bounds(viewport);
        self.render_content(frame, viewport);

        // Keep the text readable when a bar would occupy the only row or column.
        if viewport.width < 2 || viewport.height < 2 {
            return None;
        }

        self.render_scroll_bars(frame, viewport)
    }

    fn render_content(&self, frame: &mut Frame, content_area: Rect) {
        let offset = self.state.scroll_offset();

        for (row, area) in self.rows().skip(offset.y).zip(content_area.rows()) {
            Self::render_row(row, offset.x, area, frame);
        }
    }

    fn scroll_bar_style(&self) -> Style {
        Style::default().fg(self.config.gutter_fg_rgb().into())
    }
}
