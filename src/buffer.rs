use anyhow::Error as AnyhowError;
use camino::Utf8Path;
use mkutils::{PointUsize, Rope, Utils};
use ratatui::buffer::CellWidth;
use std::{io::Error as IoError, sync::OnceLock};
use ulid::Ulid;

pub struct Buffer {
    buffer_id: Ulid,
    rope: Rope,
    display_metrics: OnceLock<DisplayMetrics>,
}

#[derive(Default)]
struct DisplayMetrics {
    width: usize,
    checkpoints: Vec<LineCheckpoint>,
}

struct LineCheckpoint {
    row: usize,
    cell: usize,
    grapheme: usize,
}

impl DisplayMetrics {
    const CHECKPOINT_INTERVAL: usize = 256;

    // Every single-byte atom (including a tab or LF) occupies one cell. The rope's
    // newline indices suffice; include the displayed newline space in the line width.
    fn single_byte_width(rope: &Rope) -> usize {
        let mut width = 0;
        let mut column = 0;

        for chunk in rope.chunk_sum_tree().iter() {
            let mut start = 0;

            for newline in chunk.newline_indices_geq(0) {
                let end = newline + 1;

                width = width.max(column + (end - start));
                start = end;
                column = 0;
            }
            column += chunk.len_bytes() - start;
        }
        width.max(column)
    }

    fn measure(rope: &Rope) -> Self {
        if rope.len_bytes() == rope.len_extended_graphemes() {
            return Self {
                width: Self::single_byte_width(rope),
                checkpoints: Vec::new(),
            };
        }

        let mut metrics = Self::default();
        let mut cell = 0;
        let mut grapheme = 0;
        let mut row = 0;
        let mut next_checkpoint = None;

        for chunk in rope.chunk_sum_tree().iter() {
            for bytes in chunk.byte_index_intervals() {
                let text = &chunk.as_str()[bytes.clone()];
                let (_, width) = Buffer::display_atom(text);

                // Before the first non-unit width on a line, cell and grapheme columns coincide.
                if (next_checkpoint.is_none() && width != 1) || next_checkpoint == Some(grapheme) {
                    metrics.checkpoints.push(LineCheckpoint { row, cell, grapheme });
                    next_checkpoint = Some(grapheme + Self::CHECKPOINT_INTERVAL);
                }

                cell += width;
                grapheme += 1;
                if text.is_newline() {
                    metrics.width = metrics.width.max(cell);
                    row += 1;
                    cell = 0;
                    grapheme = 0;
                    next_checkpoint = None;
                }
            }
        }
        metrics.width = metrics.width.max(cell);

        metrics
    }
}

impl Buffer {
    const CONTEXT_READ_FILEPATH_TEXT: &str = "read filepath text";

    fn from_rope(rope: Rope) -> Self {
        let buffer_id = Ulid::new();

        Self {
            buffer_id,
            rope,
            display_metrics: OnceLock::new(),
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

    pub fn rope_mut(&mut self) -> &mut Rope {
        self.display_metrics.take();

        &mut self.rope
    }

    pub fn display_atom(text: &str) -> (Option<&str>, usize) {
        if text.is_newline() {
            (Some(" "), 1)
        } else if text.contains(char::is_control) {
            // Ratatui's Line advances over a control span, but paints no symbol or selection.
            (None, 1)
        } else {
            (Some(text), text.cell_width().into())
        }
    }

    fn display_metrics(&self) -> &DisplayMetrics {
        self.display_metrics.get_or_init(|| DisplayMetrics::measure(&self.rope))
    }

    /// A (grapheme column, cell column) from which to start rendering this viewport.
    pub fn render_start(&self, row: usize, left: usize) -> (usize, usize) {
        let checkpoints = &self.display_metrics().checkpoints;
        let end = checkpoints.partition_point(|point| (point.row, point.cell) <= (row, left));

        match checkpoints[..end].last() {
            Some(point) if point.row == row => (point.grapheme, point.cell),
            _ => (left, left),
        }
    }

    pub fn content_size(&self) -> PointUsize {
        PointUsize::new(self.display_metrics().width, self.rope.len_newlines() + 1)
    }

    pub fn set_rope(&mut self, rope: Rope) {
        *self.rope_mut() = rope;
    }
}
