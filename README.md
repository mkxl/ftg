### Editing keys

| Default key | MKL command | Effect |
| --- | --- | --- |
| Enter | `insert_newline` | Insert a line feed (LF). |
| Tab | `insert_tab` | Insert a literal tab, displayed as one blank cell. |
| Backspace | `delete` | Delete each selected range, or the preceding grapheme at a caret. |
| Ctrl+Z | `undo` | Undo one edit to this buffer. |
| Ctrl+Y | `redo` | Reapply one undone edit. |

Typing, Enter, Tab and Backspace apply to every region of the active selection
in one undo step. Replacement leaves a caret after each insertion. The latest
256 edits are shared by all views of the buffer; undo/redo restores the edit's
before/after selection in the invoking view. Other views retain their own
offsets, clamped to the buffer end. A new edit discards the redo branch.

Movement, typing and undo/redo keep the first region's cursor in view, both
horizontally and vertically. Scrolling with the mouse or Shift+Alt+Arrow leaves
the cursor in place and suspends following until the next movement or edit.
