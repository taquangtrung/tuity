//! [`PlainScreen`]: output a screen reader can follow. Finished rows are
//! printed once, as text, and the only thing ever rewritten is the line
//! being typed, as at a shell's prompt.

use std::io::Write;
use std::mem;

use crate::cell::CellBuffer;
use crate::geometry::Size;
use crate::style::ColorDepth;
use crate::text::width::width;

use super::error::TerminalError;
use super::output::CURSOR_SHOW;
use super::surface::Surface;

// ========================================================================
// Constants
// ========================================================================

/// Moves to the start of the next row, scrolling at the bottom.
const NEWLINE: &[u8] = b"\r\n";

/// Moves to the start of the row and erases it.
const CLEAR_ROW: &[u8] = b"\r\x1b[K";

/// Erases from the cursor to the end of the row.
const ERASE_RIGHT: &[u8] = b"\x1b[K";

// ========================================================================
// Data Structures
// ========================================================================

/// Finished rows as plain text, above the line being typed.
///
/// Of a frame only the row with the cursor is shown, without its style.
/// What an app draws elsewhere, such as a status line or a list, is not:
/// commit what the user must hear.
#[derive(Debug)]
pub struct PlainScreen<W: Write> {
    /// The frame being drawn.
    back: CellBuffer,
    /// The frame last drawn.
    front: CellBuffer,
    /// Rows waiting to be printed on the next present.
    pending: Vec<CellBuffer>,
    /// The line being typed, as the terminal shows it.
    prompt: Prompt,
    /// The terminal's size.
    size: Size,
    /// Whether the terminal shows nothing of the prompt yet.
    unshown: bool,
    /// Where the bytes go.
    writer: W,
}

/// A line being typed.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct Prompt {
    /// The column of the cursor.
    column: usize,
    /// The text, up to its last character or the cursor.
    text: String,
}

// ========================================================================
// PlainScreen Implementations
// ========================================================================

impl<W: Write> PlainScreen<W> {
    /// Nothing yet, at the cursor of a terminal of `size`, writing to
    /// `writer`.
    pub fn new(writer: W, size: Size) -> Self {
        Self {
            back: CellBuffer::default(),
            front: CellBuffer::default(),
            pending: Vec::new(),
            prompt: Prompt::default(),
            size,
            unshown: true,
            writer,
        }
    }
}

impl<W: Write> Surface for PlainScreen<W> {
    type Writer = W;

    fn begin_frame(&mut self, wanted_rows: u16) -> &mut CellBuffer {
        let size = Size::new(self.size.width, wanted_rows.min(self.size.height));
        match self.back.size() == size {
            true => self.back.clear(),
            false => self.back.resize(size),
        }
        &mut self.back
    }

    fn present(&mut self) -> Result<(), TerminalError> {
        let mut out = Vec::new();
        if self.unshown || !self.pending.is_empty() {
            out.extend_from_slice(CLEAR_ROW);
            self.prompt = Prompt::default();
        }
        for rows in mem::take(&mut self.pending) {
            for y in 0..rows.size().height {
                out.extend_from_slice(rows.row_text(y).trim_end().as_bytes());
                out.extend_from_slice(NEWLINE);
            }
        }
        if self.unshown {
            out.extend_from_slice(CURSOR_SHOW);
        }
        let prompt = Prompt::of(&self.back);
        self.prompt.write_change(&prompt, &mut out);
        self.prompt = prompt;
        self.unshown = false;
        mem::swap(&mut self.front, &mut self.back);
        match out.is_empty() {
            true => Ok(()),
            false => self.write_raw(&out),
        }
    }

    fn last_frame(&self) -> &CellBuffer {
        &self.front
    }

    fn color_depth(&self) -> ColorDepth {
        ColorDepth::Monochrome
    }

    fn size(&self) -> Size {
        self.size
    }

    fn resize(&mut self, size: Size) {
        self.size = size;
        self.unshown = true;
    }

    fn invalidate(&mut self) {
        self.unshown = true;
    }

    fn write_raw(&mut self, bytes: &[u8]) -> Result<(), TerminalError> {
        self.writer.write_all(bytes)?;
        self.writer.flush()?;
        Ok(())
    }

    fn writer(&self) -> &W {
        &self.writer
    }

    fn writer_mut(&mut self) -> &mut W {
        &mut self.writer
    }

    fn has_scrollback(&self) -> bool {
        true
    }

    fn commit(&mut self, rows: CellBuffer) {
        self.pending.push(rows);
    }

    /// Moves the cursor to the start of the row after the prompt.
    fn leave(&mut self) -> Result<(), TerminalError> {
        self.write_raw(NEWLINE)
    }
}

// ========================================================================
// Prompt Implementations
// ========================================================================

impl Prompt {
    /// The row of `frame` the cursor is on; empty without a cursor.
    fn of(frame: &CellBuffer) -> Self {
        let Some(cursor) = frame.cursor() else {
            return Self::default();
        };
        let column = usize::from(cursor.position.x);
        let row = frame.row_text(cursor.position.y);
        let mut text = row.trim_end().to_owned();
        let missing = column.saturating_sub(width(&text));
        text.extend((0..missing).map(|_| ' '));
        Self { column, text }
    }

    /// Writes what turns this line into `next`, and no more: a screen
    /// reader reads out all that is written.
    fn write_change(&self, next: &Self, out: &mut Vec<u8>) {
        let mut column = self.column;
        if self.text != next.text {
            let same = shared_start(&self.text, &next.text);
            move_to(out, &mut column, width(&next.text[..same]));
            if same < self.text.len() {
                out.extend_from_slice(ERASE_RIGHT);
            }
            out.extend_from_slice(&next.text.as_bytes()[same..]);
            column = width(&next.text);
        }
        move_to(out, &mut column, next.column);
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The bytes `a` and `b` start with alike, in whole characters.
fn shared_start(a: &str, b: &str) -> usize {
    a.char_indices()
        .zip(b.chars())
        .find(|((_, a), b)| a != b)
        .map_or(a.len().min(b.len()), |((at, _), _)| at)
}

/// Moves the cursor along its row from column `at` to column `to`.
fn move_to(out: &mut Vec<u8>, at: &mut usize, to: usize) {
    if *at != to {
        out.extend_from_slice(format!("\x1b[{}G", to + 1).as_bytes());
        *at = to;
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::cell::Cursor;
    use crate::geometry::{Point, Rect};
    use crate::style::{Attributes, Style};

    use super::*;

    const SIZE: Size = Size::new(20, 5);

    /// Draws `prompt` with the cursor on column `x`, above a status line,
    /// and returns what was written.
    fn show(screen: &mut PlainScreen<Vec<u8>>, prompt: &str, x: u16) -> String {
        let frame = screen.begin_frame(2);
        let style = Style::new().with(Attributes::BOLD);
        frame.set_str(Rect::new(0, 0, SIZE.width, 1), prompt, style);
        frame.set_str(Rect::new(0, 1, SIZE.width, 1), "status", style);
        frame.set_cursor(Some(Cursor {
            position: Point::new(x, 0),
            shape: Default::default(),
        }));
        screen.present().unwrap();
        String::from_utf8(mem::take(screen.writer_mut())).unwrap()
    }

    fn started() -> PlainScreen<Vec<u8>> {
        let mut screen = PlainScreen::new(Vec::new(), SIZE);
        show(&mut screen, "> ", 2);
        screen
    }

    #[test]
    fn test_typing_writes_only_what_changed() {
        let mut screen = started();
        assert_eq!(show(&mut screen, "> h", 3), "h");
        assert_eq!(show(&mut screen, "> h ", 4), " ");
        assert_eq!(show(&mut screen, "> h 漢", 6), "漢");
        assert_eq!(show(&mut screen, "> h 漢", 6), "", "nothing changed");
        assert_eq!(show(&mut screen, "> h ", 4), "\x1b[5G\x1b[K");
        assert_eq!(show(&mut screen, "> h", 2), "\x1b[4G\x1b[K\x1b[3G");
        assert_eq!(show(&mut screen, "> oh", 3), "\x1b[Koh\x1b[4G");
    }

    #[test]
    fn test_finished_rows_are_printed_once_as_text_above_the_prompt() {
        let mut screen = started();
        let mut rows = CellBuffer::new(Size::new(SIZE.width, 2));
        let style = Style::new().with(Attributes::BOLD);
        rows.set_str(Rect::new(0, 0, SIZE.width, 1), "a reply", style);
        screen.commit(rows);
        assert_eq!(
            show(&mut screen, "> x", 3),
            "\r\x1b[Ka reply\r\n\r\n> x",
            "no style, no trailing blanks"
        );
        assert_eq!(show(&mut screen, "> xy", 4), "y");
    }
}
