//! The first widget set: static text and frames, a scroll view, the

mod block;
mod context_menu;
mod paragraph;
mod popup;
mod rule;
mod scroll_view;
mod spinner;
mod status_line;
mod transcript;

pub use block::{Block, Borders};
pub use context_menu::{ContextMenu, MenuItem, MenuResponse};
pub use paragraph::Paragraph;
pub use popup::{Placement, Popup};
pub use rule::{Fill, Rule};
pub use scroll_view::ScrollState;
pub use spinner::{SPINNER_INTERVAL, Spinner};
pub use status_line::{Segment, StatusLine};
pub use transcript::{
    BlockHit, Granularity, Selection, TextPosition, Transcript, TranscriptResponse,
    TranscriptSource,
};
