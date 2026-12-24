use derive_more::IsVariant;
use serde::Deserialize;

#[derive(Clone, Deserialize, IsVariant)]
#[serde(tag = "command", content = "args", rename_all = "snake_case")]
pub enum Command {
    Quit,
    MoveForward,
    MoveBackward,
    MoveUp,
    MoveDown,
    SplitSelection,
    MergeSelections,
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
