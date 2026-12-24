use crate::syntax::{BufferSyntax, Highlights};
use anyhow::Error as AnyhowError;
use camino::Utf8Path;
use mkutils::{PointUsize, Rope, Utils};
use std::io::Error as IoError;
use ulid::Ulid;

pub struct Buffer {
    buffer_id: Ulid,
    rope: Rope,
    syntax: BufferSyntax,
}

impl Buffer {
    const CONTEXT_READ_FILEPATH_TEXT: &str = "read filepath text";

    pub fn new(filepath: Option<&Utf8Path>) -> Self {
        let buffer_id = Ulid::new();
        let rope = Rope::new();
        let syntax = BufferSyntax::for_path(filepath);

        Self {
            buffer_id,
            rope,
            syntax,
        }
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

    pub fn rope_mut(&mut self) -> &mut Rope {
        self.syntax.invalidate();

        &mut self.rope
    }

    pub fn highlights(&self) -> &Highlights {
        self.syntax.highlights(&self.rope)
    }

    pub fn size(&self) -> PointUsize {
        let mut size = self.rope.size();

        size.y.increment();

        size
    }

    pub fn set_rope(&mut self, rope: Rope) {
        *self.rope_mut() = rope;
    }
}
