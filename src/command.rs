use serde::Deserialize;

#[derive(Clone, Deserialize)]
#[serde(tag = "command", content = "args", rename_all = "snake_case")]
pub enum Command {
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
    pub const fn is_scroll(&self) -> bool {
        matches!(
            self,
            Self::ScrollRight(_) | Self::ScrollLeft(_) | Self::ScrollUp(_) | Self::ScrollDown(_)
        )
    }

    pub const fn is_delete(&self) -> bool {
        matches!(self, Self::Delete)
    }
}
