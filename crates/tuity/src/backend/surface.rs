//! [`Surface`]: what the runtime draws through, implemented by the
//! fullscreen [`Screen`](super::Screen) and the
//! [`InlineScreen`](super::InlineScreen).

use std::io::Write;

use crate::cell::CellBuffer;
use crate::geometry::Size;
use crate::style::ColorDepth;

use super::error::TerminalError;

// ========================================================================
// Traits
// ========================================================================

/// A screen the runtime draws frames on.
pub trait Surface {
    /// Where the bytes go.
    type Writer: Write;

    /// The buffer the next frame is drawn into, cleared. An inline screen
    /// makes it `wanted_rows` tall, as far as the terminal allows; a
    /// fullscreen one is always the whole terminal.
    fn begin_frame(&mut self, wanted_rows: u16) -> &mut CellBuffer;

    /// Diffs the drawn frame against the last, writes the changes, and
    /// keeps the drawn frame as [`Surface::last_frame`].
    fn present(&mut self) -> Result<(), TerminalError>;

    /// The last frame written: what the terminal shows of the live area.
    fn last_frame(&self) -> &CellBuffer;

    /// How many colours the terminal shows.
    fn color_depth(&self) -> ColorDepth {
        ColorDepth::TrueColor
    }

    /// The terminal's size in cells.
    fn size(&self) -> Size;

    /// Changes the terminal's size to `size`; the next present repaints.
    fn resize(&mut self, size: Size);

    /// Forces the next present to repaint, after something outside the
    /// screen (an external editor) drew on the terminal.
    fn invalidate(&mut self);

    /// Writes bytes outside the cell grid (title, OSC 52, notifications).
    fn write_raw(&mut self, bytes: &[u8]) -> Result<(), TerminalError>;

    /// The writer the screen writes to.
    fn writer(&self) -> &Self::Writer;

    /// The writer the screen writes to, to change.
    fn writer_mut(&mut self) -> &mut Self::Writer;

    /// Whether rows can be committed to the terminal's own scrollback.
    fn has_scrollback(&self) -> bool {
        false
    }

    /// Queues `rows` to be written above the live area, into the
    /// terminal's scrollback, on the next present. A screen without
    /// scrollback drops them.
    fn commit(&mut self, _rows: CellBuffer) {}

    /// Leaves the terminal ready for the shell: the cursor below what was
    /// drawn.
    fn leave(&mut self) -> Result<(), TerminalError> {
        Ok(())
    }

    /// Leaves the terminal ready for another program to draw on; the next
    /// present repaints.
    fn suspend(&mut self) -> Result<(), TerminalError> {
        self.leave()?;
        self.invalidate();
        Ok(())
    }
}
