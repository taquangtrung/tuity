//! [`InlineScreen`]: a live region drawn below the shell's prompt instead
//! of on the alternate screen. Rows the app is done with are committed
//! above the live region, into the terminal's own scrollback, and never
//! written again; only the live region is redrawn frame by frame.
//!
//! The screen knows nothing of absolute positions: every move is relative
//! to the live region's top row, which is where the cursor was when the
//! screen started. Committed rows keep the width they were committed at;
//! on a resize the terminal reflows or truncates them as it does any
//! other output.

use std::cmp::Ordering;
use std::io::Write;
use std::mem;

use crate::cell::{Cell, CellBuffer, Run};
use crate::geometry::Size;
use crate::style::ColorDepth;

use super::error::TerminalError;
use super::output::{CURSOR_HIDE, Pen, SYNC_BEGIN, SYNC_END, write_cursor, write_runs};
use super::session::InlineOptions;
use super::surface::Surface;

// ========================================================================
// Constants
// ========================================================================

/// Erases from the cursor to the end of the screen.
const ERASE_BELOW: &[u8] = b"\x1b[J";

/// Moves to the start of the next row, scrolling at the bottom.
const NEWLINE: &[u8] = b"\r\n";

/// Moves to the start of the row.
const CARRIAGE_RETURN: &[u8] = b"\r";

// ========================================================================
// Data Structures
// ========================================================================

/// A live region below committed scrollback.
#[derive(Debug)]
pub struct InlineScreen<W: Write> {
    /// The row of the live region the terminal's cursor is on.
    at: u16,
    /// The live region being drawn.
    back: CellBuffer,
    /// The rows committed so far.
    committed: usize,
    /// How many colours the terminal shows.
    depth: ColorDepth,
    /// The live region last written.
    front: CellBuffer,
    /// Whether linked cells are written as OSC 8 hyperlinks.
    hyperlinks: bool,
    /// Whether the next present must repaint the live region.
    invalidated: bool,
    /// How the live region is bounded.
    options: InlineOptions,
    /// Rows waiting to be committed on the next present.
    pending: Vec<CellBuffer>,
    /// The terminal's size.
    size: Size,
    /// Where the bytes go.
    writer: W,
}

// ========================================================================
// InlineScreen Implementations
// ========================================================================

impl<W: Write> InlineScreen<W> {
    /// An empty live region at the cursor of a terminal of `size`, writing
    /// to `writer` in colours of `depth`.
    pub fn new(writer: W, size: Size, depth: ColorDepth, options: InlineOptions) -> Self {
        Self {
            at: 0,
            back: CellBuffer::default(),
            committed: 0,
            depth,
            front: CellBuffer::default(),
            hyperlinks: true,
            invalidated: true,
            options,
            pending: Vec::new(),
            size,
            writer,
        }
    }

    /// This screen, writing linked cells as OSC 8 hyperlinks only when
    /// `hyperlinks`; they are on by default.
    #[must_use]
    pub fn with_hyperlinks(mut self, hyperlinks: bool) -> Self {
        self.hyperlinks = hyperlinks;
        self
    }

    /// The rows committed to scrollback so far.
    pub fn committed_rows(&self) -> usize {
        self.committed
    }

    /// The rows the live region takes when `wanted` are asked for.
    fn live_rows(&self, wanted: u16) -> u16 {
        wanted.min(self.options.max_rows).min(self.size.height)
    }

    /// Writes the pending rows and then the whole live region from its top
    /// row, erasing whatever was below.
    fn repaint(&mut self, out: &mut Vec<u8>) {
        move_relative(out, &mut self.at, 0, 0);
        out.extend_from_slice(CARRIAGE_RETURN);
        out.extend_from_slice(ERASE_BELOW);
        for rows in mem::take(&mut self.pending) {
            for y in 0..rows.size().height {
                write_row(out, &rows, y, self.depth, Pen::new(self.hyperlinks));
                out.extend_from_slice(NEWLINE);
            }
            self.committed += usize::from(rows.size().height);
        }
        let height = self.back.size().height;
        for y in 0..height {
            if y > 0 {
                out.extend_from_slice(NEWLINE);
            }
            write_row(out, &self.back, y, self.depth, Pen::new(self.hyperlinks));
        }
        self.at = height.saturating_sub(1);
    }
}

impl<W: Write> Surface for InlineScreen<W> {
    type Writer = W;

    fn begin_frame(&mut self, wanted_rows: u16) -> &mut CellBuffer {
        let size = Size::new(self.size.width, self.live_rows(wanted_rows));
        match self.back.size() == size {
            true => self.back.clear(),
            false => self.back.resize(size),
        }
        &mut self.back
    }

    fn present(&mut self) -> Result<(), TerminalError> {
        let mut out = Vec::new();
        let repaint =
            self.invalidated || !self.pending.is_empty() || self.back.size() != self.front.size();
        let mut changed = repaint;
        if repaint {
            out.extend_from_slice(SYNC_BEGIN);
            out.extend_from_slice(CURSOR_HIDE);
            self.repaint(&mut out);
        } else {
            let runs: Vec<Run<'_>> = self.back.diff(&self.front).collect();
            changed = !runs.is_empty();
            if changed {
                out.extend_from_slice(SYNC_BEGIN);
                out.extend_from_slice(CURSOR_HIDE);
                let at = &mut self.at;
                let pen = Pen::new(self.hyperlinks);
                write_runs(&mut out, &runs, &self.back, self.depth, pen, |out, x, y| {
                    move_relative(out, at, x, y);
                });
            }
        }
        let at = &mut self.at;
        write_cursor(&mut out, self.back.cursor(), |out, x, y| {
            move_relative(out, at, x, y);
        });
        if changed {
            out.extend_from_slice(SYNC_END);
        }
        self.writer.write_all(&out)?;
        self.writer.flush()?;
        mem::swap(&mut self.front, &mut self.back);
        self.invalidated = false;
        Ok(())
    }

    fn last_frame(&self) -> &CellBuffer {
        &self.front
    }

    fn color_depth(&self) -> ColorDepth {
        self.depth
    }

    fn size(&self) -> Size {
        self.size
    }

    fn resize(&mut self, size: Size) {
        self.size = size;
        self.at = self.at.min(size.height.saturating_sub(1));
        self.invalidated = true;
    }

    fn invalidate(&mut self) {
        self.invalidated = true;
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
        if rows.size().height > 0 {
            self.pending.push(rows);
        }
    }

    /// Moves the cursor to the start of the row after the live region.
    fn leave(&mut self) -> Result<(), TerminalError> {
        let mut out = Vec::new();
        let last = self.front.size().height.saturating_sub(1);
        move_relative(&mut out, &mut self.at, 0, last);
        out.extend_from_slice(match self.front.size().height {
            0 => CARRIAGE_RETURN,
            _ => NEWLINE,
        });
        self.write_raw(&out)
    }

    /// Erases the live region, so the other program starts where it was.
    fn suspend(&mut self) -> Result<(), TerminalError> {
        let mut out = Vec::new();
        move_relative(&mut out, &mut self.at, 0, 0);
        out.extend_from_slice(ERASE_BELOW);
        self.invalidated = true;
        self.write_raw(&out)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Moves the cursor from live row `at` to column `x` of live row `y`, by
/// relative moves only, and records `y` as the cursor's row.
fn move_relative(out: &mut Vec<u8>, at: &mut u16, x: u16, y: u16) {
    match y.cmp(at) {
        Ordering::Greater => {
            out.extend_from_slice(format!("\x1b[{}B", y - *at).as_bytes());
        }
        Ordering::Less => out.extend_from_slice(format!("\x1b[{}A", *at - y).as_bytes()),
        Ordering::Equal => {}
    }
    out.extend_from_slice(format!("\x1b[{}G", u32::from(x) + 1).as_bytes());
    *at = y;
}

/// Writes row `y` of `rows` from the cursor with `pen`, its trailing
/// blanks left off so a cleared row stays clear and no write reaches the
/// last column needlessly.
fn write_row(out: &mut Vec<u8>, rows: &CellBuffer, y: u16, depth: ColorDepth, pen: Pen) {
    let row = rows.row(y);
    let blank = Cell::default();
    let end = row
        .iter()
        .rposition(|cell| *cell != blank)
        .map_or(0, |last| last + 1);
    let run = Run {
        cells: &row[..end],
        x: 0,
        y,
    };
    write_runs(out, &[run], rows, depth, pen, |_, _, _| {});
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::cell::{Cursor, CursorShape};
    use crate::geometry::{Point, Rect};
    use crate::style::Style;

    use super::*;

    const WIDTH: u16 = 10;

    fn screen(height: u16, max_rows: u16) -> InlineScreen<Vec<u8>> {
        InlineScreen::new(
            Vec::new(),
            Size::new(WIDTH, height),
            ColorDepth::TrueColor,
            InlineOptions { max_rows },
        )
    }

    fn written(screen: &mut InlineScreen<Vec<u8>>) -> String {
        String::from_utf8(mem::take(screen.writer_mut())).unwrap_or_default()
    }

    fn draw(screen: &mut InlineScreen<Vec<u8>>, rows: &[&str]) {
        let wanted = u16::try_from(rows.len()).unwrap_or(u16::MAX);
        let frame = screen.begin_frame(wanted);
        for (y, row) in (0..).zip(rows) {
            frame.set_str(Rect::new(0, y, WIDTH, 1), row, Style::new());
        }
    }

    fn rows(text: &[&str]) -> CellBuffer {
        let height = u16::try_from(text.len()).unwrap_or(u16::MAX);
        let mut buffer = CellBuffer::new(Size::new(WIDTH, height));
        for (y, row) in (0..).zip(text) {
            buffer.set_str(Rect::new(0, y, WIDTH, 1), row, Style::new());
        }
        buffer
    }

    #[test]
    fn test_committed_rows_are_written_above_the_live_region_and_never_rewritten() {
        let mut screen = screen(10, 10);
        draw(&mut screen, &["> typing"]);
        screen.present().unwrap();
        written(&mut screen);
        screen.commit(rows(&["done one", "done two"]));
        draw(&mut screen, &["> typing"]);
        screen.present().unwrap();
        let bytes = written(&mut screen);
        let first = bytes.find("done one").unwrap();
        let second = bytes.find("done two").unwrap();
        let live = bytes.find("> typing").unwrap();
        assert!(first < second && second < live, "{bytes:?}");
        assert!(bytes.contains("done two\x1b[0m\r\n"), "{bytes:?}");
        assert_eq!(screen.committed_rows(), 2);
        draw(&mut screen, &["> typed"]);
        screen.present().unwrap();
        let bytes = written(&mut screen);
        assert!(
            !bytes.contains("done"),
            "committed rows stay put: {bytes:?}"
        );
        assert!(
            !bytes.contains("\x1b[J"),
            "a live change is a diff: {bytes:?}"
        );
    }

    #[test]
    fn test_live_region_shrinking_erases_the_rows_it_gave_up() {
        let mut screen = screen(10, 10);
        draw(&mut screen, &["a", "b", "c"]);
        screen.present().unwrap();
        written(&mut screen);
        draw(&mut screen, &["a"]);
        screen.present().unwrap();
        let bytes = written(&mut screen);
        assert!(
            bytes.contains("\x1b[2A\x1b[1G\r\x1b[J"),
            "back to the top, then erase below: {bytes:?}"
        );
        assert_eq!(screen.last_frame().size(), Size::new(WIDTH, 1));
    }

    #[test]
    fn test_live_region_taller_than_the_terminal_is_clamped_to_its_height() {
        let mut screen = screen(4, 10);
        assert_eq!(screen.begin_frame(50).size(), Size::new(WIDTH, 4));
        let mut screen = self::screen(40, 6);
        assert_eq!(
            screen.begin_frame(50).size(),
            Size::new(WIDTH, 6),
            "and to the option's maximum"
        );
    }

    #[test]
    fn test_resize_repaints_the_live_region_only() {
        let mut screen = screen(10, 10);
        screen.commit(rows(&["old"]));
        draw(&mut screen, &["live"]);
        screen.present().unwrap();
        written(&mut screen);
        screen.resize(Size::new(WIDTH, 8));
        draw(&mut screen, &["live"]);
        screen.present().unwrap();
        let bytes = written(&mut screen);
        assert!(bytes.contains("live"), "{bytes:?}");
        assert!(!bytes.contains("old"), "{bytes:?}");
        assert!(
            !bytes.contains("\x1b[2J"),
            "never the whole screen: {bytes:?}"
        );
    }

    #[test]
    fn test_leaving_puts_the_cursor_on_the_row_after_the_live_region() {
        let mut screen = screen(10, 10);
        draw(&mut screen, &["a", "b", "c"]);
        screen.back.set_cursor(Some(Cursor {
            position: Point::new(2, 0),
            shape: CursorShape::Bar,
        }));
        screen.present().unwrap();
        written(&mut screen);
        screen.leave().unwrap();
        assert_eq!(written(&mut screen), "\x1b[2B\x1b[1G\r\n");
    }
}
