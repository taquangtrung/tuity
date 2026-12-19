//! The terminal backend: the session that sets the terminal up and puts it
//! back, input translated into tuirs's own [`Input`], and the [`Screen`]
//! that writes only the cells that changed. This is the only module that
//! names crossterm.

mod error;
mod input;
pub mod osc;
mod output;
mod session;

pub use error::TerminalError;
pub use input::{ButtonInput, Input, InputReader, PointerButton, PointerMove, WheelInput};
#[cfg(feature = "event-stream")]
pub use input::{InputStream, input_stream};
pub use output::Screen;
pub use session::{
    MouseMode, SessionOptions, TerminalSession, color_depth_from_env, detect_color_depth,
    enter_sequence, leave_sequence,
};
