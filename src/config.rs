use crate::command::Command;
use anyhow::Error as AnyhowError;
use mkutils::{KeyMap, Rgb, Utils};
use ratatui::style::Style;
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct ColorSpec {
    pub fg: Rgb,
    pub bg: Rgb,
}

impl From<ColorSpec> for Style {
    fn from(color_spec: ColorSpec) -> Self {
        Self::default().fg(color_spec.fg.into()).bg(color_spec.bg.into())
    }
}

#[derive(Deserialize)]
pub struct TabColorScheme {
    pub tab: ColorSpec,
    pub filepath: ColorSpec,
}

#[derive(Deserialize)]
pub struct TabsColorScheme {
    pub active: TabColorScheme,
    pub inactive: TabColorScheme,
}

impl TabsColorScheme {
    pub fn get(&self, active: bool) -> &TabColorScheme {
        active.if_else(self.active.ref_immut(), self.inactive.ref_immut())
    }
}

#[derive(Deserialize)]
pub struct ColorScheme {
    pub main: ColorSpec,
    pub status_bar: ColorSpec,
    pub tabs: TabsColorScheme,
}

#[derive(Deserialize)]
pub struct Theme {
    pub gutter_lighten: f32,
    pub gutter_padding: usize,
    pub tabs_width_percentage: u8,
    pub logs_view_percentage: u8,
}

#[derive(Deserialize)]
pub struct Config {
    pub color_scheme: ColorScheme,
    pub theme: Theme,
    pub key_map: KeyMap<Command>,
    pub log_store_limit: usize,
    pub max_concurrency: usize,
}

impl Config {
    const DEFAULT_CONFIG_MKL_STR: &str = indoc::indoc! {r##"
        color_scheme:
          main:
            fg: "#B7B9BC"
            bg: "#1A1D23"
          status_bar:
            fg: "#2A2A2A"
            bg: "#505050"
          tabs:
            active:
              tab:
                fg: "#D7DAE0"
                bg: "#2B303A"
              filepath:
                fg: "#858B96"
                bg: "#2B303A"
            inactive:
              tab:
                fg: "#B7B9BC"
                bg: "#22262E"
              filepath:
                fg: "#666A73"
                bg: "#22262E"

        theme:
          gutter_lighten: 0.25
          gutter_padding: 3
          tabs_width_percentage: 25
          logs_view_percentage: 75

        key_map:
          - keys: ["ctrl+q"]
            binding.command: "quit"
          - keys: ["left"]
            binding.command: "move_backward"
          - keys: ["right"]
            binding.command: "move_forward"
          - keys: ["up"]
            binding.command: "move_up"
          - keys: ["down"]
            binding.command: "move_down"
          - keys: ["shift+alt+left"]
            binding:
              command: "scroll_left"
              args: 5
          - keys: ["shift+alt+right"]
            binding:
              command: "scroll_right"
              args: 5
          - keys: ["shift+alt+up"]
            binding:
              command: "scroll_up"
              args: 5
          - keys: ["shift+alt+down"]
            binding:
              command: "scroll_down"
              args: 5
          - keys: ["backspace"]
            binding.command: "delete"
          - keys: ["enter"]
            binding.command: "insert_newline"
          - keys: ["tab"]
            binding.command: "insert_tab"
          - keys: ["ctrl+z"]
            binding.command: "undo"
          - keys: ["ctrl+y"]
            binding.command: "redo"
          - keys: ["alt+s"]
            binding.command: "toggle_status_bar"
          - keys: ["alt+g"]
            binding.command: "toggle_gutter"
          - keys: ["alt+t"]
            binding.command: "toggle_tabs"
          - keys: ["alt+l"]
            binding.command: "toggle_logs"
          - keys: ["alt+i"]
            binding.command: "prev_tab"
          - keys: ["alt+k"]
            binding.command: "next_tab"

        log_store_limit: 1024

        max_concurrency: 64
    "##};

    pub fn try_default() -> Result<Self, AnyhowError> {
        Self::DEFAULT_CONFIG_MKL_STR.to_value_from_mkl_slice::<Self>()?.ok()
    }

    pub fn gutter_fg_rgb(&self) -> Rgb {
        self.color_scheme.main.bg.lighten_fixed(self.theme.gutter_lighten)
    }
}
