//! Text for the terminal: widths per grapheme cluster, styled spans and
//! lines, sanitizing, ANSI SGR input, diffs, Markdown with the `markdown` feature
//! and code highlighting with `syntax`, wrapping, and the layout cache.

mod ansi;
mod cache;
mod diff;
#[cfg(feature = "markdown")]
mod markdown;
mod sanitize;
mod styled;
#[cfg(feature = "syntax-core")]
mod syntax;
pub mod width;
mod word;
mod wrap;

pub use ansi::parse_ansi;
pub use cache::{BlockId, CachedBlock, LayoutCache, Version};
#[cfg(feature = "syntax-core")]
pub use diff::render_diff_highlighted;
pub use diff::{DiffNumbers, DiffOptions, render_diff};
#[cfg(feature = "syntax-core")]
pub use markdown::render_markdown_highlighted;
#[cfg(feature = "markdown")]
pub use markdown::{MarkdownBlocks, MarkdownOptions, render_markdown, render_markdown_with};
pub use sanitize::{CONTROL_PLACEHOLDER, DEFAULT_TAB_STOP, SanitizeOptions, sanitize};
pub use styled::{Line, Prefix, Span, Text};
#[cfg(feature = "syntax-core")]
pub(crate) use syntax::Reuse;
#[cfg(feature = "syntax-core")]
pub use syntax::{GrammarError, SyntaxHighlighter};
pub(crate) use word::is_word_char;
pub use wrap::{LayoutRow, LineOffset, RowCol, TextLayout, WrapMode, wrap};
