//! The terminal-free core of tuirs: cell geometry, styles, keys and their
//! notation, text width, styled text, wrapping and its cache, the cell grid,
//! and the editing, list, fuzzy-match, and motion models the widgets build on.
//!
//! Nothing here names a terminal crate; the `tuirs` crate draws these types.

pub mod cell;
pub mod clock;
pub mod fuzzy;
pub mod geometry;
pub mod key;
pub mod line_edit;
pub mod link;
pub mod list;
pub mod motion;
pub mod scroll;
pub mod style;
pub mod text;
