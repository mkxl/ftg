use crate::{command::Command, config::Config, ui::Ui};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use mkutils::{KeyBinding, Utils};
use ratatui::{
    Frame,
    layout::Constraint,
    style::{Styled, Stylize},
    text::Line,
    widgets::{Clear, Paragraph},
};

pub enum PaletteAction {
    Ignore,
    Redraw,
    Cancel,
    Execute(Command),
}

struct Entry {
    label: String,
    shortcut: String,
    command: Command,
}

pub struct CommandPalette {
    entries: Vec<Entry>,
    query: String,
    selected: usize,
}

impl CommandPalette {
    const WIDTH: u16 = 54;
    const HEIGHT: u16 = 12;

    pub fn shortcut(binding: &KeyBinding<Command>) -> String {
        binding
            .keys
            .iter()
            .map(|key| {
                if key.modifiers.is_empty() {
                    key.code.to_string()
                } else {
                    format!("{}+{}", key.modifiers, key.code)
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub fn new(config: &Config) -> Self {
        let entries = config
            .key_map
            .bindings()
            .iter()
            .filter(|binding| !binding.binding.is_open_command_palette())
            .map(|binding| Entry {
                label: binding.binding.label(),
                shortcut: Self::shortcut(binding),
                command: binding.binding.clone(),
            })
            .collect();

        Self {
            entries,
            query: String::new(),
            selected: 0,
        }
    }

    fn matches(&self) -> impl Iterator<Item = &Entry> {
        let query = self.query.to_ascii_lowercase();

        self.entries
            .iter()
            .filter(move |entry| entry.label.to_ascii_lowercase().contains(&query))
    }

    pub fn on_key_event(&mut self, key: KeyEvent) -> PaletteAction {
        match (key.code, key.modifiers) {
            (KeyCode::Esc, KeyModifiers::NONE) => PaletteAction::Cancel,
            (KeyCode::Enter, KeyModifiers::NONE) => self
                .matches()
                .nth(self.selected)
                .map_or(PaletteAction::Ignore, |entry| {
                    PaletteAction::Execute(entry.command.clone())
                }),
            (KeyCode::Up, KeyModifiers::NONE) if self.selected > 0 => {
                self.selected -= 1;
                PaletteAction::Redraw
            }
            (KeyCode::Down, KeyModifiers::NONE) if self.selected + 1 < self.matches().count() => {
                self.selected += 1;
                PaletteAction::Redraw
            }
            (KeyCode::Backspace, KeyModifiers::NONE) if self.query.pop().is_some() => {
                self.selected = 0;
                PaletteAction::Redraw
            }
            (KeyCode::Char(ch), KeyModifiers::NONE | KeyModifiers::SHIFT) if !ch.is_control() => {
                self.query.push(ch);
                self.selected = 0;
                PaletteAction::Redraw
            }
            _ => PaletteAction::Ignore,
        }
    }

    pub fn render(&self, config: &Config, frame: &mut Frame) {
        let area = frame
            .area()
            .centered(Constraint::Length(Self::WIDTH), Constraint::Length(Self::HEIGHT));
        let block = Ui::rounded_bordered_block()
            .title(" Command palette ")
            .title_bottom(" ↑/↓ select · Enter run · Esc cancel ")
            .set_style(config.color_scheme.main);
        let inner = block.inner(area);
        let mut rows = inner.rows();

        Clear.render_to(frame, area);
        block.render_to(frame, area);

        let Some(prompt) = rows.next() else { return };

        Paragraph::new(format!("Filter: {}", self.query)).render_to(frame, prompt);

        let visible = usize::from(inner.height.saturating_sub(1));
        let start = (self.selected + 1).saturating_sub(visible);
        let mut entries = self.matches().enumerate().skip(start).peekable();

        if entries.peek().is_none() {
            if let Some(row) = rows.next() {
                Line::from("No matching commands").render_to(frame, row);
            }
            return;
        }

        for ((index, entry), row) in entries.zip(rows) {
            let line = Line::from(format!("{}  [{}]", entry.label, entry.shortcut));
            let line = if index == self.selected {
                Stylize::reversed(line)
            } else {
                line
            };

            line.render_to(frame, row);
        }
    }
}
