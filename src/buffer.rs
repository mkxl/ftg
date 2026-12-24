use crate::{region::Region, selection::Selection};
use anyhow::Error as AnyhowError;
use camino::Utf8Path;
use mkutils::{PointUsize, Rope, Utils};
use std::{collections::VecDeque, io::Error as IoError, mem};
use ulid::Ulid;

struct Edit {
    // The rope's persistent sum tree shares unchanged chunks. Swap this snapshot with
    // the live rope when crossing the history entry in either direction.
    other_rope: Rope,
    before: Selection,
    after: Selection,
}

pub struct Buffer {
    buffer_id: Ulid,
    rope: Rope,
    edits: VecDeque<Edit>,
    applied: usize,
}

impl Buffer {
    const CONTEXT_READ_FILEPATH_TEXT: &str = "read filepath text";
    const HISTORY_LIMIT: usize = 256;

    fn from_rope(rope: Rope) -> Self {
        let buffer_id = Ulid::new();

        Self {
            buffer_id,
            rope,
            edits: VecDeque::new(),
            applied: 0,
        }
    }

    pub fn new() -> Self {
        Self::from_rope(Rope::new())
    }

    async fn rope_from_filepath_impl(filepath: &Utf8Path) -> Result<Rope, IoError> {
        filepath.open_async().await?.buf_reader_async().to_rope_async().await
    }

    // TODO: use the mkutils context attribute macro here
    pub async fn rope_from_filepath(filepath: &Utf8Path) -> Result<Rope, AnyhowError> {
        Self::rope_from_filepath_impl(filepath)
            .await
            .context_path(Self::CONTEXT_READ_FILEPATH_TEXT, filepath)
    }

    pub const fn buffer_id(&self) -> Ulid {
        self.buffer_id
    }

    pub const fn rope(&self) -> &Rope {
        &self.rope
    }

    pub const fn rope_mut(&mut self) -> &mut Rope {
        &mut self.rope
    }

    pub fn size(&self) -> PointUsize {
        let mut size = self.rope.size();

        size.x = size.x.max(self.rope.line_lengths().last).saturating_add(1);
        size.y.increment();

        size
    }

    pub fn set_rope(&mut self, rope: Rope) {
        self.rope = rope;
        self.edits.clear();
        self.applied = 0;
    }

    // None is Backspace: extend empty regions one grapheme left.
    pub fn edit(&mut self, selection: &mut Selection, replacement: Option<&str>) {
        let before = selection.clone();
        let other_rope = self.rope.chunk_sum_tree().clone().into();
        let text = replacement.unwrap_or_default();
        let inserted = text.extended_graphemes().count();
        let mut old_end = 0;
        let mut new_end = 0;
        let mut carets = Vec::new();
        let mut changed = false;

        for region in selection.regions() {
            let mut range = region.range();

            if replacement.is_none() && range.is_empty() {
                range.start = range.start.saturating_sub(1);
            }

            let start = new_end + (range.start - old_end);
            let end = start + range.len();

            if start != end || !text.is_empty() {
                self.rope_mut().replace(start..end, text);
                changed = true;
            }

            old_end = range.end;
            new_end = start + inserted;
            carets.push(Region::from_offset(new_end));
        }

        if !changed {
            return;
        }

        let Some(after) = Selection::from_regions(carets) else { return };

        self.edits.truncate(self.applied);
        if self.edits.len() == Self::HISTORY_LIMIT {
            self.edits.pop_front();
        }
        self.edits.push_back(Edit {
            other_rope,
            before,
            after: after.clone(),
        });
        self.applied = self.edits.len();
        *selection = after;
    }

    pub fn undo(&mut self) -> Option<Selection> {
        self.applied = self.applied.checked_sub(1)?;
        let edit = &mut self.edits[self.applied];

        mem::swap(&mut self.rope, &mut edit.other_rope);
        edit.before.clone().some()
    }

    pub fn redo(&mut self) -> Option<Selection> {
        let edit = self.edits.get_mut(self.applied)?;

        mem::swap(&mut self.rope, &mut edit.other_rope);
        self.applied.increment();
        edit.after.clone().some()
    }
}
