use derive_more::IsVariant;
use serde::Deserialize;

#[derive(Clone, Deserialize, IsVariant)]
#[serde(tag = "command", content = "args", rename_all = "snake_case")]
pub enum Command {
    OpenCommandPalette,
    Quit,
    MoveForward,
    MoveBackward,
    MoveUp,
    MoveDown,
    ScrollRight(usize),
    ScrollLeft(usize),
    ScrollUp(usize),
    ScrollDown(usize),
    Delete,
    ToggleStatusBar,
    ToggleGutter,
    ToggleTabs,
    ToggleLogs,
    NextTab,
    PrevTab,
}

impl Command {
    pub fn label(&self) -> String {
        match self {
            Self::OpenCommandPalette => "Command palette",
            Self::Quit => "Quit",
            Self::MoveForward => "Move forward",
            Self::MoveBackward => "Move backward",
            Self::MoveUp => "Move up",
            Self::MoveDown => "Move down",
            Self::ScrollRight(count) => return format!("Scroll right {count}"),
            Self::ScrollLeft(count) => return format!("Scroll left {count}"),
            Self::ScrollUp(count) => return format!("Scroll up {count}"),
            Self::ScrollDown(count) => return format!("Scroll down {count}"),
            Self::Delete => "Delete",
            Self::ToggleStatusBar => "Toggle status bar",
            Self::ToggleGutter => "Toggle gutter",
            Self::ToggleTabs => "Toggle tabs",
            Self::ToggleLogs => "Toggle logs",
            Self::NextTab => "Next tab",
            Self::PrevTab => "Previous tab",
        }
        .to_owned()
    }
}
