//! The first widget set: static text and frames, a scroll view, the
//! virtualized transcript, editors, a fuzzy picker, and overlays.

mod scroll_view;
mod transcript;

pub use scroll_view::ScrollState;
pub use transcript::{
    BlockHit, Granularity, Selection, TextPosition, Transcript, TranscriptResponse,
    TranscriptSource,
};
