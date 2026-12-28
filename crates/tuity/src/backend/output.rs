//! Damage-tracked screen output: [`Screen`] keeps the last frame it wrote
//! and the frame being drawn, and writes only the cells that changed
//! between them, as styled runs inside synchronized output so the terminal
//! never shows half a frame. Linked cells are written inside OSC 8
//! hyperlinks, closed before every cursor move and at the end, unless the
//! screen was told the terminal shows them as garbage.

use std::io::Write;
use std::mem;

use crate::cell::{Cell, CellBuffer, CellWidth, CompactSymbol, Cursor, CursorShape, Run};
use crate::geometry::{Rect, Size};
use crate::style::link::LinkId;
use crate::style::{Attributes, Color, ColorDepth, Style, UnderlineStyle};
use crate::text::CONTROL_PLACEHOLDER;
use crate::text::width::cluster_width;

use super::error::TerminalError;
use super::graphics::{Graphics, Painter};
use super::osc::{hyperlink_close, hyperlink_open};
use super::surface::Surface;

// ========================================================================
// Constants
// ========================================================================

/// Starts synchronized output (DEC mode 2026).
pub(super) const SYNC_BEGIN: &[u8] = b"\x1b[?2026h";

/// Ends synchronized output.
pub(super) const SYNC_END: &[u8] = b"\x1b[?2026l";

/// Hides the cursor.
pub(super) const CURSOR_HIDE: &[u8] = b"\x1b[?25l";

/// Shows the cursor.
pub(super) const CURSOR_SHOW: &[u8] = b"\x1b[?25h";

/// Moves home and erases the whole screen.
const CLEAR_SCREEN: &[u8] = b"\x1b[H\x1b[2J";

/// What a cell whose symbol takes no column writes, so the terminal still
/// moves on one column.
const ZERO_WIDTH_STAND_IN: &[u8] = b" ";

/// Resets every SGR attribute.
pub(super) const SGR_RESET: &[u8] = b"\x1b[0m";

/// The SGR codes of the attributes, in the order they are written.
const ATTRIBUTE_CODES: [(Attributes, u8); 6] = [
    (Attributes::BOLD, 1),
    (Attributes::DIM, 2),
    (Attributes::ITALIC, 3),
    (Attributes::REVERSED, 7),
    (Attributes::HIDDEN, 8),
    (Attributes::STRIKE, 9),
];

/// The DECSCUSR shapes of a steady bar, block, and underline cursor.
const SHAPE_BAR: u8 = 6;
const SHAPE_BLOCK: u8 = 2;
const SHAPE_UNDERLINE: u8 = 4;

/// The first SGR code of the eight normal foreground colours.
const FG_BASE: u8 = 30;

/// The first SGR code of the eight bright foreground colours.
const FG_BRIGHT_BASE: u8 = 90;

/// How far the background codes sit above the foreground ones.
const BG_OFFSET: u8 = 10;

/// The number of normal (and of bright) named colours.
const NAMED_COLORS: u8 = 8;

// ========================================================================
// Data Structures
// ========================================================================

/// A terminal screen drawn frame by frame through a pair of cell buffers.
#[derive(Debug)]
pub struct Screen<W: Write> {
    /// The frame being drawn.
    back: CellBuffer,
    /// How many colours the terminal shows.
    depth: ColorDepth,
    /// The last frame written.
    front: CellBuffer,
    /// Whether linked cells are written as OSC 8 hyperlinks.
    hyperlinks: bool,
    /// Whether the next present must repaint every cell.
    invalidated: bool,
    /// Draws the pictures.
    painter: Painter,
    /// Where the bytes go.
    writer: W,
}

/// What the terminal is drawing with as runs are written.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Pen {
    /// Whether linked cells are written as OSC 8 hyperlinks.
    hyperlinks: bool,
    /// The open hyperlink.
    link: Option<LinkId>,
    /// The style last set, or `None` before the first SGR.
    style: Option<Style>,
}

// ========================================================================
// Pen Implementations
// ========================================================================

impl Pen {
    /// A pen at the terminal's defaults, writing hyperlinks when
    /// `hyperlinks`.
    pub(super) fn new(hyperlinks: bool) -> Self {
        Self {
            hyperlinks,
            ..Self::default()
        }
    }

    /// Closes the open hyperlink, if any.
    fn close_link(&mut self, out: &mut Vec<u8>) {
        if self.link.take().is_some() {
            out.extend_from_slice(&hyperlink_close());
        }
    }

    /// Writes one cell, preceded by a hyperlink change and an SGR where its
    /// link or style differs from the pen's. A continuation cell writes
    /// nothing: its wide cell drew it. A control character in the cell's
    /// symbol is written as [`CONTROL_PLACEHOLDER`], so a cell cannot send
    /// the terminal an escape sequence.
    fn write_cell(
        &mut self,
        out: &mut Vec<u8>,
        cell: &Cell,
        frame: &CellBuffer,
        depth: ColorDepth,
    ) {
        if cell.width == CellWidth::Continuation {
            return;
        }
        let link = cell.style.link.filter(|_| self.hyperlinks);
        let url = link.and_then(|id| frame.link_url(id));
        let link = url.and(link);
        if self.link != link {
            self.close_link(out);
            if let Some(url) = url {
                out.extend_from_slice(&hyperlink_open(url));
            }
            self.link = link;
        }
        if self.style != Some(cell.style) {
            write_sgr(out, cell.style, depth);
            self.style = Some(cell.style);
        }
        write_symbol(out, &cell.symbol);
    }
}

// ========================================================================
// Screen Implementations
// ========================================================================

impl<W: Write> Screen<W> {
    /// A screen of `size` writing to `writer` in colours of `depth`. Its
    /// first present repaints every cell.
    pub fn new(writer: W, size: Size, depth: ColorDepth) -> Self {
        Self {
            back: CellBuffer::new(size),
            depth,
            front: CellBuffer::new(size),
            hyperlinks: true,
            invalidated: true,
            painter: Painter::new(Graphics::default()),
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

    /// This screen, drawing pictures as `graphics` says; as cells by default.
    #[must_use]
    pub fn with_graphics(mut self, graphics: Graphics) -> Self {
        self.painter = Painter::new(graphics);
        self
    }

    /// The whole screen as a rect at the origin.
    pub fn area(&self) -> Rect {
        self.back.area()
    }
}

impl<W: Write> Surface for Screen<W> {
    type Writer = W;

    /// The whole screen, whatever `wanted_rows` says.
    fn begin_frame(&mut self, _wanted_rows: u16) -> &mut CellBuffer {
        self.back.clear();
        &mut self.back
    }

    fn present(&mut self) -> Result<(), TerminalError> {
        let mut out = Vec::new();
        let repaint = self.invalidated;
        let pictures = self.painter.paint(&mut self.back, &mut self.front, repaint);
        let runs: Vec<Run<'_>> = match repaint {
            true => self.back.diff(&CellBuffer::default()).collect(),
            false => self.back.diff(&self.front).collect(),
        };
        if !runs.is_empty() || !pictures.is_empty() || repaint {
            out.extend_from_slice(SYNC_BEGIN);
            out.extend_from_slice(CURSOR_HIDE);
            if repaint {
                out.extend_from_slice(CLEAR_SCREEN);
            }
            let pen = Pen::new(self.hyperlinks);
            write_runs(&mut out, &runs, &self.back, self.depth, pen, write_move);
            out.extend_from_slice(&pictures);
            write_cursor(&mut out, self.back.cursor(), write_move);
            out.extend_from_slice(SYNC_END);
        } else {
            write_cursor(&mut out, self.back.cursor(), write_move);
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
        self.back.size()
    }

    fn resize(&mut self, size: Size) {
        self.back.resize(size);
        self.front.resize(size);
        self.invalidated = true;
    }

    fn invalidate(&mut self) {
        self.invalidated = true;
        self.painter.forget();
    }

    /// Takes the pictures off the terminal.
    fn leave(&mut self) -> Result<(), TerminalError> {
        let bytes = self.painter.leave();
        self.write_raw(bytes)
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
}

// ========================================================================
// Functions
// ========================================================================

/// Writes `runs` to `out` with `pen` as cursor moves (made by `move_to`)
/// and styled text, starting a new SGR only where the style changes and a
/// new hyperlink only where the link does, with the URLs from `frame`; the
/// link is closed before each move, so it never spans one, and the link is
/// closed and the style reset after.
pub(super) fn write_runs(
    out: &mut Vec<u8>,
    runs: &[Run<'_>],
    frame: &CellBuffer,
    depth: ColorDepth,
    mut pen: Pen,
    mut move_to: impl FnMut(&mut Vec<u8>, u16, u16),
) {
    for run in runs {
        pen.close_link(out);
        move_to(out, run.x, run.y);
        for cell in run.cells {
            pen.write_cell(out, cell, frame, depth);
        }
    }
    pen.close_link(out);
    if pen.style.is_some() {
        out.extend_from_slice(SGR_RESET);
    }
}

/// Writes `symbol` to `out`, each control character in it replaced by
/// [`CONTROL_PLACEHOLDER`]; a symbol taking no column, such as a lone
/// combining mark or a zero-width space, is written as a blank, so the
/// cells after it stay in their columns.
fn write_symbol(out: &mut Vec<u8>, symbol: &CompactSymbol) {
    let shown: String = symbol
        .to_string()
        .chars()
        .map(|c| match c.is_control() {
            true => CONTROL_PLACEHOLDER,
            false => c,
        })
        .collect();
    match cluster_width(&shown) {
        0 => out.extend_from_slice(ZERO_WIDTH_STAND_IN),
        _ => out.extend_from_slice(shown.as_bytes()),
    }
}

/// Writes the cursor move to column `x`, row `y` (CUP, 1-based).
pub(super) fn write_move(out: &mut Vec<u8>, x: u16, y: u16) {
    out.extend_from_slice(format!("\x1b[{};{}H", u32::from(y) + 1, u32::from(x) + 1).as_bytes());
}

/// Writes the SGR that sets exactly `style`, from a reset.
fn write_sgr(out: &mut Vec<u8>, style: Style, depth: ColorDepth) {
    let mut codes = vec![String::from("0")];
    for (attribute, code) in ATTRIBUTE_CODES {
        if style.attributes.contains(attribute) {
            codes.push(code.to_string());
        }
    }
    if let Some(code) = style.underline.and_then(underline_code) {
        codes.push(code.to_string());
    }
    if let Some(code) = style
        .fg
        .and_then(|color| color_code(color.downgrade(depth), 0))
    {
        codes.push(code);
    }
    if let Some(code) = style
        .bg
        .and_then(|color| color_code(color.downgrade(depth), BG_OFFSET))
    {
        codes.push(code);
    }
    out.extend_from_slice(format!("\x1b[{}m", codes.join(";")).as_bytes());
}

/// The SGR code of `underline`, or `None` for no underline.
fn underline_code(underline: UnderlineStyle) -> Option<&'static str> {
    match underline {
        UnderlineStyle::Curly => Some("4:3"),
        UnderlineStyle::Dashed => Some("4:5"),
        UnderlineStyle::Dotted => Some("4:4"),
        UnderlineStyle::Double => Some("4:2"),
        UnderlineStyle::None => None,
        UnderlineStyle::Single => Some("4"),
    }
}

/// The SGR code of `color` as a foreground, or as a background when
/// `offset` is [`BG_OFFSET`]; `None` for the default colour.
fn color_code(color: Color, offset: u8) -> Option<String> {
    let extended = FG_BASE + offset + NAMED_COLORS;
    match color {
        Color::Indexed(index) if index < NAMED_COLORS => {
            Some((FG_BASE + offset + index).to_string())
        }
        Color::Indexed(index) if index < 2 * NAMED_COLORS => {
            Some((FG_BRIGHT_BASE + offset + index - NAMED_COLORS).to_string())
        }
        Color::Indexed(index) => Some(format!("{extended};5;{index}")),
        Color::Rgb(rgb) => Some(format!("{extended};2;{};{};{}", rgb.r, rgb.g, rgb.b)),
        _ => None,
    }
}

/// Writes the cursor: moved (by `move_to`) and shown in its shape, or left
/// hidden.
pub(super) fn write_cursor(
    out: &mut Vec<u8>,
    cursor: Option<Cursor>,
    move_to: impl FnOnce(&mut Vec<u8>, u16, u16),
) {
    let Some(cursor) = cursor else {
        out.extend_from_slice(CURSOR_HIDE);
        return;
    };
    move_to(out, cursor.position.x, cursor.position.y);
    let shape = match cursor.shape {
        CursorShape::Bar => SHAPE_BAR,
        CursorShape::Block => SHAPE_BLOCK,
        CursorShape::Underline => SHAPE_UNDERLINE,
    };
    out.extend_from_slice(format!("\x1b[{shape} q").as_bytes());
    out.extend_from_slice(CURSOR_SHOW);
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::geometry::Point;
    use crate::style::Rgb;

    use super::*;

    fn screen(width: u16, height: u16) -> Screen<Vec<u8>> {
        Screen::new(Vec::new(), Size::new(width, height), ColorDepth::TrueColor)
    }

    fn written(screen: &mut Screen<Vec<u8>>) -> String {
        String::from_utf8(mem::take(screen.writer_mut())).unwrap_or_default()
    }

    fn draw(screen: &mut Screen<Vec<u8>>, rows: &[&str], style: Style) {
        let frame = screen.begin_frame(0);
        for (y, row) in (0..).zip(rows) {
            frame.set_str(Rect::new(0, y, frame.size().width, 1), row, style);
        }
    }

    /// The bytes of a first frame of one row holding `symbols`, one cell
    /// each.
    fn render_symbols(symbols: &[&str]) -> String {
        let mut screen = screen(4, 1);
        let frame = screen.begin_frame(0);
        for (x, symbol) in (0..).zip(symbols) {
            let cell = Cell {
                style: Style::new(),
                symbol: CompactSymbol::new(symbol),
                width: CellWidth::Single,
            };
            frame.set(Point::new(x, 0), cell);
        }
        screen.present().unwrap();
        written(&mut screen)
    }

    #[test]
    fn test_control_characters_in_a_cell_are_written_as_the_placeholder() {
        let bytes = render_symbols(&["\x1b", "\x1b]52;c;aGk=\x07", "\u{9b}"]);
        let placeholder = CONTROL_PLACEHOLDER.to_string();
        let expected = render_symbols(&[
            &placeholder,
            &format!("{placeholder}]52;c;aGk={placeholder}"),
            &placeholder,
        ]);
        assert_eq!(bytes, expected, "only the renderer's own escapes");
        assert!(bytes.contains(&format!("{placeholder}]52;c;aGk={placeholder}")));
    }

    #[test]
    fn test_a_zero_width_symbol_is_written_as_a_blank_so_the_row_keeps_its_columns() {
        let bytes = render_symbols(&["\u{301}", "a", "\u{200B}", "b"]);
        assert_eq!(bytes, render_symbols(&[" ", "a", " ", "b"]));
    }

    #[test]
    fn test_first_frame_writes_every_row_inside_synchronized_output() {
        let mut screen = screen(3, 2);
        draw(&mut screen, &["ab", "cd"], Style::new());
        screen.present().unwrap();
        let bytes = written(&mut screen);
        assert!(bytes.starts_with("\x1b[?2026h"), "{bytes:?}");
        assert!(bytes.ends_with("\x1b[?2026l"), "{bytes:?}");
        assert!(bytes.contains("\x1b[1;1H") && bytes.contains("ab "));
        assert!(bytes.contains("\x1b[2;1H") && bytes.contains("cd "));
    }

    #[test]
    fn test_unchanged_frame_writes_nothing_but_the_cursor() {
        let mut screen = screen(4, 1);
        draw(&mut screen, &["ab"], Style::new());
        screen.present().unwrap();
        written(&mut screen);
        draw(&mut screen, &["ab"], Style::new());
        screen.present().unwrap();
        assert_eq!(written(&mut screen), "\x1b[?25l");
    }

    #[test]
    fn test_changed_cell_writes_only_its_run() {
        let mut screen = screen(6, 2);
        draw(&mut screen, &["abcdef", "ghijkl"], Style::new());
        screen.present().unwrap();
        written(&mut screen);
        draw(&mut screen, &["abcdef", "ghiXkl"], Style::new());
        screen.present().unwrap();
        let bytes = written(&mut screen);
        assert!(bytes.contains("\x1b[2;4H\x1b[0mX\x1b[0m"), "{bytes:?}");
        assert!(
            !bytes.contains("abc") && !bytes.contains("ghi"),
            "{bytes:?}"
        );
    }

    #[test]
    fn test_linked_cells_are_bracketed_by_one_hyperlink_and_closed_after() {
        let mut screen = screen(6, 1);
        let frame = screen.begin_frame(0);
        let link = frame.insert_link("https://a.example");
        frame.set_str(Rect::new(0, 0, 6, 1), "go", Style::new().link(link));
        frame.set_str(Rect::new(2, 0, 4, 1), "!", Style::new());
        screen.present().unwrap();
        let bytes = written(&mut screen);
        let open = "\x1b]8;;https://a.example\x1b\\";
        let close = "\x1b]8;;\x1b\\";
        assert_eq!(bytes.matches(open).count(), 1, "{bytes:?}");
        assert!(
            bytes.contains(&format!("{open}\x1b[0mgo{close}")),
            "{bytes:?}"
        );
        assert!(bytes.find(close) < bytes.find('!'), "{bytes:?}");
    }

    #[test]
    fn test_link_still_open_at_the_end_of_the_frame_is_closed() {
        let mut screen = screen(2, 1);
        let frame = screen.begin_frame(0);
        let link = frame.insert_link("https://a.example");
        frame.set_str(Rect::new(0, 0, 2, 1), "ab", Style::new().link(link));
        screen.present().unwrap();
        let bytes = written(&mut screen);
        assert!(bytes.contains("ab\x1b]8;;\x1b\\"), "{bytes:?}");
    }

    #[test]
    fn test_link_across_rows_is_closed_at_each_row_end_and_reopened() {
        let mut screen = screen(2, 2);
        let frame = screen.begin_frame(0);
        let link = frame.insert_link("https://a.example");
        frame.set_str(Rect::new(0, 0, 2, 2), "ab", Style::new().link(link));
        frame.set_str(Rect::new(0, 1, 2, 1), "cd", Style::new().link(link));
        screen.present().unwrap();
        let bytes = written(&mut screen);
        let open = "\x1b]8;;https://a.example\x1b\\";
        let close = "\x1b]8;;\x1b\\";
        assert!(bytes.contains(&format!("ab{close}\x1b[2;1H{open}cd{close}")));
    }

    #[test]
    fn test_changing_only_a_cells_link_redraws_it() {
        let mut screen = screen(4, 1);
        let draw_linked = |screen: &mut Screen<Vec<u8>>, url: &str| {
            let frame = screen.begin_frame(0);
            let link = frame.insert_link(url);
            frame.set_str(Rect::new(0, 0, 4, 1), "go", Style::new().link(link));
            screen.present().unwrap();
            written(screen)
        };
        draw_linked(&mut screen, "https://a.example");
        assert_eq!(draw_linked(&mut screen, "https://a.example"), "\x1b[?25l");
        let bytes = draw_linked(&mut screen, "https://b.example");
        assert!(
            bytes.contains("\x1b]8;;https://b.example\x1b\\\x1b[0mgo"),
            "{bytes:?}"
        );
    }

    #[test]
    fn test_hyperlinks_turned_off_write_the_text_without_osc8() {
        let mut screen = screen(2, 1).with_hyperlinks(false);
        let frame = screen.begin_frame(0);
        let link = frame.insert_link("https://a.example");
        frame.set_str(Rect::new(0, 0, 2, 1), "ab", Style::new().link(link));
        screen.present().unwrap();
        let bytes = written(&mut screen);
        assert!(
            bytes.contains("ab") && !bytes.contains("\x1b]8"),
            "{bytes:?}"
        );
    }

    #[test]
    fn test_adjacent_cells_with_one_style_share_a_single_sgr() {
        let mut screen = screen(5, 1);
        let red = Style::new().fg(Color::Indexed(1)).with(Attributes::BOLD);
        draw(&mut screen, &["hello"], red);
        screen.present().unwrap();
        let bytes = written(&mut screen);
        assert_eq!(bytes.matches("\x1b[0;1;31m").count(), 1, "{bytes:?}");
        assert!(bytes.contains("\x1b[0;1;31mhello"));
    }

    #[test]
    fn test_completed_frame_stays_readable_after_present() {
        let mut screen = screen(4, 1);
        draw(&mut screen, &["hi"], Style::new());
        screen.present().unwrap();
        assert_eq!(screen.last_frame().row_text(0), "hi  ");
        screen.begin_frame(0);
        assert_eq!(
            screen.last_frame().row_text(0),
            "hi  ",
            "drawing does not touch it"
        );
    }

    #[test]
    fn test_rgb_is_downgraded_when_depth_is_indexed() {
        let mut screen = Screen::new(Vec::new(), Size::new(1, 1), ColorDepth::Indexed256);
        draw(
            &mut screen,
            &["x"],
            Style::new().fg(Color::Rgb(Rgb::new(255, 135, 0))),
        );
        screen.present().unwrap();
        let bytes = written(&mut screen);
        assert!(bytes.contains("38;5;208"), "{bytes:?}");
        assert!(!bytes.contains("38;2;"), "{bytes:?}");
    }

    #[test]
    fn test_wide_cluster_is_written_once_and_cursor_is_shown_in_its_shape() {
        let mut screen = screen(4, 1);
        let frame = screen.begin_frame(0);
        frame.set_str(Rect::new(0, 0, 4, 1), "漢a", Style::new());
        frame.set_cursor(Some(Cursor {
            position: Point::new(3, 0),
            shape: CursorShape::Bar,
        }));
        screen.present().unwrap();
        let bytes = written(&mut screen);
        assert!(bytes.contains("漢a "), "{bytes:?}");
        assert!(bytes.contains("\x1b[1;4H\x1b[6 q\x1b[?25h"), "{bytes:?}");
    }
}
