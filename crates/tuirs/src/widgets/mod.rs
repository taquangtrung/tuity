//! The first widget set: static text and frames, a scroll view, the
//! virtualized transcript, editors, a fuzzy picker, and overlays.

mod block;
mod context_menu;
mod paragraph;
mod picker;
mod popup;
mod rule;
mod scroll_view;
mod spinner;
mod status_line;
mod text_area;
mod text_field;
mod transcript;

pub use block::{Block, Borders};
pub use context_menu::{ContextMenu, MenuItem, MenuResponse};
pub use paragraph::Paragraph;
pub use picker::{Picker, PickerResponse, PickerSource};
pub use popup::{Placement, Popup};
pub use rule::{Fill, Rule};
pub use scroll_view::ScrollState;
pub use spinner::{SPINNER_INTERVAL, Spinner};
pub use status_line::{Segment, StatusLine};
pub use text_area::TextArea;
pub use text_field::{TextField, TextResponse};
pub use transcript::{
    BlockHit, Granularity, Selection, TextPosition, Transcript, TranscriptResponse,
    TranscriptSource,
};
