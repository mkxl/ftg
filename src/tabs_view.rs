use crate::{config::Config, tabs_view_state::TabsViewState, ui::Ui, view_state::ViewState};
use crossterm::event::MouseEvent;
use mkutils::{PointI16, PointUsize, ScrollView, ScrollViewState, Utils};
use num::traits::ConstOne;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Style, Styled},
};
use std::time::Instant;

pub struct TabsView<'a> {
    config: &'a Config,
    tabs_view_state: &'a mut TabsViewState,
}

impl<'a> TabsView<'a> {
    const TABS_RESIZE_DELTA: PointI16 = PointI16::new(-i16::ONE, -i16::ONE);
    const TAB_HEIGHT: u16 = 4;
    const SCROLL_COUNT: PointUsize = PointUsize::new(usize::ONE, Self::TAB_HEIGHT as usize);

    pub fn new(config: &'a Config, tabs_view_state: &'a mut TabsViewState) -> Self {
        let mut tabs_view = Self {
            config,
            tabs_view_state,
        };

        // NOTE-7d8ab9
        tabs_view.set_latest_content_size();

        tabs_view
    }

    fn view_state_width(view_state: &ViewState) -> usize {
        mkutils::max!(
            view_state.title().len_extended_graphemes(),
            view_state.filepath_title().len_extended_graphemes(),
        )
    }

    fn get_content_size(&self) -> PointUsize {
        let view_states = self.tabs_view_state.as_slice();
        let width = view_states.iter().map(Self::view_state_width).max().unwrap_or_default();
        let height = view_states.len().saturating_mul(Self::TAB_HEIGHT.into());

        PointUsize::new(width, height)
    }

    fn set_latest_content_size(&mut self) {
        let content_size = self.get_content_size();

        self.scroll_view_state_mut().set_latest_content_size(content_size);
    }

    fn layout_page(&mut self, area: Rect) -> Option<Rect> {
        let tabs_area = area.resize_by(&Self::TABS_RESIZE_DELTA);

        if tabs_area.is_empty() {
            return None;
        }

        // A partially visible tab does not count toward a page unless no full tab fits.
        let page_height = (tabs_area.height / Self::TAB_HEIGHT).max(1) * Self::TAB_HEIGHT;
        let viewport = PointUsize::new(area.width.into(), page_height.into());
        let reveal_active = self.tabs_view_state.update_page_height(page_height);

        self.scroll_view_state_mut().set_latest_scroll_view_area_size(viewport);

        let offset = self.scroll_view_state().scroll_offset().y;
        // A bounds update in mkutils should leave the offset valid without refreshing the scrollbar timer.
        // Then only activation or a page-height change needs to move the viewport to reveal a tab.
        let mut target = offset.min(self.scroll_view_state().max_scroll_offset().y);

        if reveal_active && let Some(index) = self.tabs_view_state.active_index() {
            let top = index.saturating_mul(Self::TAB_HEIGHT.into());
            let bottom = top.saturating_add(Self::TAB_HEIGHT.into());

            target = target.clamp(bottom.saturating_sub(viewport.y), top);
        }

        if target > offset {
            self.scroll_view_state_mut().scroll_down(target - offset);
        } else if target < offset {
            self.scroll_view_state_mut().scroll_up(offset - target);
        }

        tabs_area.some()
    }

    pub fn on_mouse_event(&mut self, mouse_event: MouseEvent, area: Rect) {
        if self.layout_page(area).is_some() {
            self.scroll_view_state_mut()
                .on_scroll(mouse_event.kind, Self::SCROLL_COUNT);
        }
    }
}

impl ScrollView for TabsView<'_> {
    fn render(&mut self, frame: &mut Frame, area: Rect) -> Option<Instant> {
        let tabs_area = self.layout_page(area)?;

        self.render_content(frame, tabs_area);
        self.render_scroll_bars(frame, area)
    }

    fn scroll_view_state(&self) -> &ScrollViewState {
        self.tabs_view_state.scroll_view_state()
    }

    fn scroll_view_state_mut(&mut self) -> &mut ScrollViewState {
        self.tabs_view_state.scroll_view_state_mut()
    }

    #[expect(clippy::similar_names)]
    fn render_content(&self, frame: &mut Frame, tabs_area: Rect) {
        let tab_x = tabs_area.x;
        let tab_width = tabs_area.width;
        let scroll_offset = self.scroll_view_state().scroll_offset();
        let tab_offset = scroll_offset.y.saturating_div(Self::TAB_HEIGHT.into());
        let enumerated_view_states = self.tabs_view_state.as_slice().iter().enumerate().skip(tab_offset);
        let num_visible_tabs = tabs_area.height.div_ceil(Self::TAB_HEIGHT).into();
        let enumerated_enumerated_view_states = enumerated_view_states.enumerated::<u16>().take(num_visible_tabs);

        for (view_state_render_index, (view_state_actual_index, view_state)) in enumerated_enumerated_view_states {
            let tab_y_offset = Self::TAB_HEIGHT.saturating_mul(view_state_render_index);
            let tab_y = tabs_area.y.saturating_add(tab_y_offset);
            let tab_area = Rect::new(tab_x, tab_y, tab_width, Self::TAB_HEIGHT).intersection(tabs_area);
            let tab_is_active =
                self.tabs_view_state.active_index() == view_state_actual_index.convert::<usize>().some();
            let tab_color_scheme = self.config.color_scheme.tabs.get(tab_is_active);
            let title_line = view_state
                .title()
                .extended_grapheme_substring(scroll_offset.x..)
                .into_line();
            let filepath_title = view_state.filepath_title();
            let filepath_title_line = filepath_title
                .extended_grapheme_substring(scroll_offset.x..)
                .into_line()
                .set_style(tab_color_scheme.filepath);
            let tab = std::vec![title_line, filepath_title_line]
                .into_paragraph()
                .set_style(tab_color_scheme.tab)
                .block(Ui::rounded_bordered_block());

            tab.render_to(frame, tab_area);
        }
    }

    fn scroll_bar_style(&self) -> Style {
        Style::default().fg(self.config.gutter_fg_rgb().into())
    }
}
