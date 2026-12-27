//! Markdown, as a chat model or a coding agent writes it, rendered into
//! styled text, and split into top-level blocks so a streaming reply
//! rebuilds only its last one.

mod blocks;
mod code;
mod options;
mod parts;
mod render;
mod table;

use pulldown_cmark::Options;

pub use self::blocks::MarkdownBlocks;
pub use self::options::MarkdownOptions;
#[cfg(feature = "syntax-core")]
pub use self::render::render_markdown_highlighted;
pub use self::render::{render_markdown, render_markdown_with};

// ========================================================================
// Constants
// ========================================================================

/// The Markdown extensions read beyond CommonMark.
const EXTENSIONS: Options = Options::ENABLE_TABLES
    .union(Options::ENABLE_STRIKETHROUGH)
    .union(Options::ENABLE_TASKLISTS);
