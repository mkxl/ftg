use camino::Utf8Path;
use mkutils::{CaptureName, ColorScheme, Highlight, Rope, SyntaxHighlighter};
use ratatui::style::{Color, Style};
use std::{cell::RefCell, ops::Range, sync::OnceLock};
use tree_sitter_highlight::HighlightConfiguration;

pub enum BufferSyntax {
    Plain,
    Rust(OnceLock<Highlights>),
}

impl BufferSyntax {
    pub fn for_path(path: Option<&Utf8Path>) -> Self {
        match path.and_then(Utf8Path::extension) {
            Some("rs") => Self::Rust(OnceLock::new()),
            _ => Self::Plain,
        }
    }

    pub fn invalidate(&mut self) {
        // mkutils highlights a complete rope. Incremental highlighting would need per-buffer
        // parse state and edit ranges; clearing this cache remains necessary without that API.
        if let Self::Rust(cache) = self {
            cache.take();
        }
    }

    pub fn highlights(&self, rope: &Rope) -> &Highlights {
        static PLAIN: Highlights = Highlights::EMPTY;

        match self {
            Self::Plain => &PLAIN,
            Self::Rust(cache) => cache.get_or_init(|| Highlights::for_rust(rope)),
        }
    }
}

pub struct Highlights {
    spans: Vec<(Range<usize>, Color)>,
}

impl Highlights {
    const EMPTY: Self = Self { spans: Vec::new() };
    const RUST: &str = "rust";

    fn rust_highlighter() -> SyntaxHighlighter<Option<Color>> {
        let scheme = ColorScheme::new(None)
            .insert(CaptureName::KEYWORD, Some(Color::Magenta))
            .insert(CaptureName::COMMENT, Some(Color::DarkGray))
            .insert(CaptureName::STRING, Some(Color::Green))
            .insert("escape", Some(Color::Yellow))
            .insert(CaptureName::CONSTANT, Some(Color::Yellow))
            .insert(CaptureName::CONSTRUCTOR, Some(Color::Cyan))
            .insert(CaptureName::TYPE, Some(Color::Cyan))
            .insert(CaptureName::FUNCTION, Some(Color::Blue))
            .insert(CaptureName::ATTRIBUTE, Some(Color::LightMagenta));
        let rust = HighlightConfiguration::new(
            tree_sitter_rust::LANGUAGE.into(),
            Self::RUST,
            tree_sitter_rust::HIGHLIGHTS_QUERY,
            "",
            "",
        )
        .expect("Rust highlights query must match the bundled Rust grammar");

        SyntaxHighlighter::new(scheme).with_language(rust)
    }

    fn for_rust(rope: &Rope) -> Self {
        thread_local! {
            static HIGHLIGHTER: RefCell<SyntaxHighlighter<Option<Color>>> = RefCell::new(Highlights::rust_highlighter());
        }
        let mut highlights = Self::EMPTY;

        if let Err(error) =
            HIGHLIGHTER.with_borrow_mut(|highlighter| highlighter.highlight(Self::RUST, rope, &mut highlights))
        {
            tracing::warn!(%error, "could not highlight Rust buffer");
            return Self::EMPTY;
        }

        highlights
    }

    pub fn style_at(&self, byte: usize) -> Style {
        let index = self.spans.partition_point(|(range, _)| range.end <= byte);

        if let Some((range, color)) = self.spans.get(index)
            && range.start <= byte
        {
            return Style::default().fg(*color);
        }

        Style::default()
    }
}

impl Highlight<Option<Color>> for Highlights {
    type Output = ();

    fn highlight(&mut self, start: usize, end: usize, color: &Option<Color>) {
        if let Some(color) = color {
            self.spans.push((start..end, *color));
        }
    }

    fn finish(&mut self) {}
}
