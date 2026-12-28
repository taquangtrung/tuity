//! The terminal backend: the session that sets the terminal up and puts it
//! back, input translated into tuity's own [`Input`], and the [`Screen`]
//! that writes only the cells that changed. This is the only module that
//! names crossterm.

mod error;
mod graphics;
mod inline;
mod input;
pub(crate) mod osc;
mod output;
mod plain;
mod probe;
mod session;
mod sixel;
mod surface;

pub use error::TerminalError;
pub use graphics::{Graphics, GraphicsProtocol};
pub use inline::InlineScreen;
pub use input::InputReader;
#[cfg(feature = "event-stream")]
pub use input::{InputStream, input_stream};
pub use output::Screen;
pub use plain::PlainScreen;
pub use probe::TerminalTraits;
#[cfg(unix)]
pub use session::stop_process;
pub use session::{
    InlineOptions, MouseMode, SessionOptions, TerminalSession, Viewport, color_depth_from_env,
};
pub use surface::Surface;

#[doc(no_inline)]
pub use crate::input::{ButtonInput, Input, PointerButton, PointerMove, WheelInput};
