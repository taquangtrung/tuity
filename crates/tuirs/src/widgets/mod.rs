//! The first widget set: static text and frames, a scroll view, the
//! virtualized transcript, editors, a fuzzy picker, and overlays.

mod block;
mod context_menu;
mod paragraph;
mod popup;
mod rule;
mod spinner;
mod status_line;

pub use block::{Block, Borders};
pub use context_menu::{ContextMenu, MenuItem, MenuResponse};
pub use paragraph::Paragraph;
pub use popup::{Placement, Popup};
pub use rule::{Fill, Rule};
pub use spinner::{SPINNER_INTERVAL, Spinner};
pub use status_line::{Segment, StatusLine};
