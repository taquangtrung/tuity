//! Text for the terminal: widths per grapheme cluster, styled spans and
//! lines, sanitizing, ANSI SGR input, wrapping, and the layout cache.

mod ansi;
mod cache;
mod sanitize;
mod styled;
pub mod width;
mod wrap;

pub use ansi::parse_ansi;
pub use cache::{BlockId, CachedBlock, LayoutCache, Version};
pub use sanitize::{CONTROL_PLACEHOLDER, DEFAULT_TAB_STOP, SanitizeOptions, sanitize};
pub use styled::{Line, Span, Text};
pub use wrap::{LayoutRow, LineOffset, RowCol, TextLayout, WrapMode, wrap};
