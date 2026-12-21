//! [`Application`]: what the runtime drives. The runtime hands it each
//! input and each message posted from another thread, draws it when it
//! asked for a frame, and sleeps until the time it says it next needs one.

use std::time::Instant;

use crate::style::Theme;

use super::context::EventCx;
use super::frame::Frame;
use crate::backend::Input;

// ========================================================================
// Traits
// ========================================================================

/// An app the runtime drives.
pub trait Application {
    /// What other threads post through a [`Waker`](crate::runtime::Waker).
    type Message: Send + 'static;

    /// Reacts to `input`; ask for a frame with [`EventCx::request_redraw`].
    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>);

    /// Reacts to `message`, posted from another thread.
    fn update(&mut self, message: Self::Message, cx: &mut EventCx<'_>);

    /// Draws the app into `frame`.
    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme);

    /// When the app next needs a frame without any input (an animation),
    /// or `None` when it is at rest.
    fn about_to_wait(&mut self, _cx: &mut EventCx<'_>) -> Option<Instant> {
        None
    }

    /// The rows the app wants at `width` in an inline viewport, which
    /// sizes the live region each frame; a fullscreen viewport ignores it.
    /// Asked before each frame and again after drawing, so a measure that
    /// follows what drawing committed settles within the frame.
    fn measure(&self, _width: u16) -> usize {
        usize::MAX
    }

    /// The theme the app draws with.
    fn theme(&self) -> Theme {
        Theme::dark()
    }
}
