//! [`Frame`]: the clipped drawing surface a frame is drawn on. It writes
//! into the screen's cell buffer (the base layer) or, inside
//! [`Frame::overlay`], into an [`Overlay`] that is composited above the
//! base when the frame ends, so a popup drawn early still covers what the
//! base draws after it.
//!
//! [`Frame::draw_layout`] draws a row range of a cached layout, which is
//! what keeps drawing a long transcript proportional to the visible rows.

use std::time::Instant;

use tuirs_core::cell::{Cell, CellBuffer, Cursor};
use tuirs_core::geometry::{Point, Rect, Size};
use tuirs_core::link::LinkId;
use tuirs_core::style::Style;
use tuirs_core::text::{CachedBlock, Line, TextLayout};

use super::focus::FocusTree;

// ========================================================================
// Data Structures
// ========================================================================

/// A frame being drawn: the base layer, the overlay, the clip, and the
/// focus tree widgets register with.
#[derive(Debug)]
pub struct Frame<'a> {
    /// The screen's buffer.
    base: &'a mut CellBuffer,
    /// What drawing is cut to.
    clip: Rect,
    /// The focus tree being rebuilt this frame.
    focus: &'a mut FocusTree,
    /// Whether drawing goes to the overlay.
    in_overlay: bool,
    /// The time the frame is drawn at.
    now: Instant,
    /// The overlay layer.
    overlay: &'a mut Overlay,
    /// Where committed rows go, when the screen has scrollback.
    scrollback: Option<&'a mut Vec<CellBuffer>>,
}

/// The layer drawn above the base: its cells and which of them were drawn.
#[derive(Clone, Debug, Default)]
pub struct Overlay {
    /// The overlay's cells.
    cells: CellBuffer,
    /// Whether each cell was drawn this frame, row after row.
    drawn: Vec<bool>,
}

// ========================================================================
// Frame Implementations
// ========================================================================

impl<'a> Frame<'a> {
    /// A frame drawing into `base` and `overlay` at `now`, registering
    /// widgets with `focus`. The overlay is cleared to `base`'s size.
    pub fn new(
        base: &'a mut CellBuffer,
        overlay: &'a mut Overlay,
        focus: &'a mut FocusTree,
        now: Instant,
    ) -> Self {
        overlay.reset(base);
        let clip = base.area();
        Self {
            base,
            clip,
            focus,
            in_overlay: false,
            now,
            overlay,
            scrollback: None,
        }
    }

    /// The frame, committing rows to `scrollback` when given one.
    pub fn with_scrollback(mut self, scrollback: Option<&'a mut Vec<CellBuffer>>) -> Self {
        self.scrollback = scrollback;
        self
    }

    /// Whether rows can be committed to the terminal's scrollback: the
    /// screen is inline.
    pub fn has_scrollback(&self) -> bool {
        self.scrollback.is_some()
    }

    /// Commits every row of `block` and `gap` blank rows after it to the
    /// terminal's scrollback, at the frame's width, above the live region.
    /// Committed rows are never drawn again. Returns `false`, committing
    /// nothing, when the screen has no scrollback.
    pub fn commit(&mut self, block: &CachedBlock, gap: u16) -> bool {
        let Some(scrollback) = self.scrollback.as_deref_mut() else {
            return false;
        };
        let rows = block.layout.rows().len() + usize::from(gap);
        let height = u16::try_from(rows).unwrap_or(u16::MAX);
        let mut buffer = CellBuffer::new(Size::new(self.base.size().width, height));
        for y in 0..height {
            let area = Rect::new(0, y, buffer.size().width, 1);
            let mut x = 0;
            for (piece, style) in layout_row_pieces(block, usize::from(y)) {
                let rest = Rect::new(x, y, area.right().saturating_sub(x), 1);
                x += buffer.set_str(rest, piece, style);
            }
        }
        scrollback.push(buffer);
        true
    }

    /// The whole drawable area: the clip.
    pub fn area(&self) -> Rect {
        self.clip
    }

    /// The time the frame is drawn at.
    pub fn now(&self) -> Instant {
        self.now
    }

    /// The focus tree widgets register with this frame.
    pub fn focus(&mut self) -> &mut FocusTree {
        self.focus
    }

    /// Paints every cell of `area` blank in `style`.
    pub fn fill(&mut self, area: Rect, style: Style) {
        let area = area.intersection(self.clip);
        self.mark(area);
        self.target().fill(area, Cell::styled(' ', style));
    }

    /// Blanks every cell of `area`, removing whatever was drawn there.
    pub fn clear(&mut self, area: Rect) {
        self.fill(area, Style::new());
    }

    /// Writes `text` along the top row of `area`; returns the cells written.
    pub fn draw_str(&mut self, area: Rect, text: &str, style: Style) -> u16 {
        let area = area.intersection(self.clip);
        let written = self.target().set_str(area, text, style);
        self.mark(Rect::new(area.x, area.y, written, area.height.min(1)));
        written
    }

    /// Writes `line` along the top row of `area`; returns the cells written.
    pub fn draw_line(&mut self, area: Rect, line: &Line) -> u16 {
        let mut x = area.x;
        for span in &line.spans {
            let rest = Rect::new(x, area.y, area.right().saturating_sub(x), area.height);
            if rest.is_empty() {
                break;
            }
            x += self.draw_str(rest, &span.content, line.style.patch(span.style));
        }
        x - area.x
    }

    /// Draws the visual rows of `block` from `first_row`, one per row of
    /// `area`, top to bottom, stopping at the layout's end.
    pub fn draw_layout(&mut self, area: Rect, block: &CachedBlock, first_row: usize) {
        let rows = block.layout.rows().len();
        for (offset, row) in (first_row..rows).take(usize::from(area.height)).enumerate() {
            let y = area.y + offset as u16;
            self.draw_layout_row(Rect::new(area.x, y, area.width, 1), block, row);
        }
    }

    /// Draws visual row `row` of `block` along the top row of `area`.
    pub fn draw_layout_row(&mut self, area: Rect, block: &CachedBlock, row: usize) -> u16 {
        let mut x = area.x;
        for (piece, style) in layout_row_pieces(block, row) {
            let rest = Rect::new(x, area.y, area.right().saturating_sub(x), 1);
            x += self.draw_str(rest, piece, style);
        }
        x - area.x
    }

    /// Lays `style` over every cell of `area`.
    pub fn patch_style(&mut self, area: Rect, style: Style) {
        let area = area.intersection(self.clip);
        self.target().patch_style(area, style);
    }

    /// Shows the terminal cursor at `cursor` when it is inside the clip,
    /// or hides it with `None`.
    pub fn set_cursor(&mut self, cursor: Option<Cursor>) {
        let cursor = cursor.filter(|cursor| self.clip.contains(cursor.position));
        self.base.set_cursor(cursor);
    }

    /// Adds a hyperlink to `url` for this frame, on either layer, and
    /// returns the id a style names it by.
    pub fn link(&mut self, url: &str) -> LinkId {
        self.base.insert_link(url)
    }

    /// Runs `draw` clipped to `area` within the current clip.
    pub fn clipped<T>(&mut self, area: Rect, draw: impl FnOnce(&mut Self) -> T) -> T {
        let saved = self.clip;
        self.clip = area.intersection(saved);
        let result = draw(self);
        self.clip = saved;
        result
    }

    /// Runs `draw` on the overlay layer, above everything in the base
    /// layer, with the clip opened to the whole screen.
    pub fn overlay<T>(&mut self, draw: impl FnOnce(&mut Self) -> T) -> T {
        let (saved_clip, saved_layer) = (self.clip, self.in_overlay);
        self.clip = self.base.area();
        self.in_overlay = true;
        let result = draw(self);
        self.clip = saved_clip;
        self.in_overlay = saved_layer;
        result
    }

    /// The cell drawn at `point` so far, the overlay's where it drew.
    pub fn cell(&self, point: Point) -> Option<&Cell> {
        match self.overlay.is_drawn(point) {
            true => self.overlay.cells.get(point),
            false => self.base.get(point),
        }
    }

    /// Ends the frame: copies the overlay's drawn cells onto the base.
    pub fn finish(self) {
        self.overlay.composite(self.base);
    }

    /// The buffer drawing goes to now.
    fn target(&mut self) -> &mut CellBuffer {
        match self.in_overlay {
            true => &mut self.overlay.cells,
            false => self.base,
        }
    }

    /// Marks `area` drawn on the overlay, when drawing goes there.
    fn mark(&mut self, area: Rect) {
        if self.in_overlay {
            self.overlay.mark(area);
        }
    }
}

// ========================================================================
// Overlay Implementations
// ========================================================================

impl Overlay {
    /// An empty overlay.
    pub fn new() -> Self {
        Self::default()
    }

    /// Clears the overlay to the size of `base`, nothing drawn.
    fn reset(&mut self, base: &CellBuffer) {
        if self.cells.size() != base.size() {
            self.cells.resize(base.size());
        } else {
            self.cells.clear();
        }
        self.drawn.clear();
        self.drawn.resize(base.size().area(), false);
    }

    /// Marks every cell of `area` drawn.
    fn mark(&mut self, area: Rect) {
        let width = usize::from(self.cells.size().width);
        for y in area.y..area.bottom() {
            for x in area.x..area.right() {
                if let Some(drawn) = self.drawn.get_mut(usize::from(y) * width + usize::from(x)) {
                    *drawn = true;
                }
            }
        }
    }

    /// Whether the cell at `point` was drawn.
    fn is_drawn(&self, point: Point) -> bool {
        let width = usize::from(self.cells.size().width);
        let inside = point.x < self.cells.size().width;
        inside
            && self
                .drawn
                .get(usize::from(point.y) * width + usize::from(point.x))
                == Some(&true)
    }

    /// Copies the drawn cells onto `base`.
    fn composite(&self, base: &mut CellBuffer) {
        let size = self.cells.size();
        for y in 0..size.height {
            for x in 0..size.width {
                let point = Point::new(x, y);
                if !self.is_drawn(point) {
                    continue;
                }
                if let Some(cell) = self.cells.get(point) {
                    base.set(point, cell.clone());
                }
            }
        }
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The pieces of text visual row `row` of `block` draws, left to right,
/// each with its style; none past the layout's end.
fn layout_row_pieces(block: &CachedBlock, row: usize) -> Vec<(&str, Style)> {
    let layout: &TextLayout = &block.layout;
    let Some(layout_row) = layout.rows().get(row) else {
        return Vec::new();
    };
    let Some(line) = block.text.lines.get(layout_row.line) else {
        return Vec::new();
    };
    let mut pieces = Vec::new();
    let mut start = 0;
    for span in &line.spans {
        let end = start + span.content.len();
        let from = start.max(layout_row.range.start);
        let to = end.min(layout_row.range.end);
        if from < to {
            pieces.push((
                &span.content[from - start..to - start],
                line.style.patch(span.style),
            ));
        }
        start = end;
    }
    pieces
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use tuirs_core::geometry::Size;
    use tuirs_core::text::{Text, WrapMode, wrap};

    use super::*;

    fn with_frame(size: Size, draw: impl FnOnce(&mut Frame<'_>)) -> CellBuffer {
        let mut base = CellBuffer::new(size);
        let mut overlay = Overlay::new();
        let mut focus = FocusTree::new();
        let mut frame = Frame::new(&mut base, &mut overlay, &mut focus, Instant::now());
        draw(&mut frame);
        frame.finish();
        base
    }

    #[test]
    fn test_overlay_layer_is_composited_above_the_base_layer() {
        let buffer = with_frame(Size::new(6, 1), |frame| {
            frame.overlay(|frame| frame.draw_str(Rect::new(1, 0, 2, 1), "OV", Style::new()));
            frame.draw_str(Rect::new(0, 0, 6, 1), "basexx", Style::new());
        });
        assert_eq!(buffer.row_text(0), "bOVexx");
    }

    #[test]
    fn test_link_drawn_on_the_overlay_resolves_in_the_composited_frame() {
        let buffer = with_frame(Size::new(4, 1), |frame| {
            frame.overlay(|frame| {
                let link = frame.link("https://a.example");
                frame.draw_str(Rect::new(0, 0, 2, 1), "ok", Style::new().link(link));
            });
        });
        let link = buffer
            .get(Point::new(1, 0))
            .and_then(|cell| cell.style.link);
        assert_eq!(
            link.and_then(|id| buffer.link_url(id)),
            Some("https://a.example")
        );
    }

    #[test]
    fn test_overlay_clear_covers_the_base_even_where_it_writes_blanks() {
        let buffer = with_frame(Size::new(4, 1), |frame| {
            frame.draw_str(Rect::new(0, 0, 4, 1), "xxxx", Style::new());
            frame.overlay(|frame| frame.clear(Rect::new(1, 0, 2, 1)));
        });
        assert_eq!(buffer.row_text(0), "x  x");
    }

    #[test]
    fn test_drawing_outside_the_clip_changes_no_cell() {
        let buffer = with_frame(Size::new(6, 2), |frame| {
            frame.clipped(Rect::new(2, 0, 2, 1), |frame| {
                frame.draw_str(Rect::new(0, 0, 6, 2), "abcdef", Style::new());
                frame.fill(Rect::new(0, 1, 6, 1), Style::new());
                frame.draw_str(Rect::new(2, 0, 6, 1), "XYZ", Style::new());
            });
        });
        assert_eq!(buffer.row_text(0), "  XY  ");
        assert_eq!(buffer.row_text(1), "      ");
    }

    #[test]
    fn test_draw_layout_writes_only_the_requested_row_range() {
        let lines: Vec<String> = (0..100).map(|row| format!("row {row}")).collect();
        let text = Text::raw(lines.join("\n"));
        let block = CachedBlock {
            layout: wrap(&text, 10, WrapMode::Word),
            text,
        };
        let buffer = with_frame(Size::new(10, 7), |frame| {
            frame.draw_layout(Rect::new(0, 1, 10, 5), &block, 40);
        });
        assert_eq!(buffer.row_text(0).trim_end(), "");
        assert_eq!(buffer.row_text(1).trim_end(), "row 40");
        assert_eq!(buffer.row_text(5).trim_end(), "row 44");
        assert_eq!(buffer.row_text(6).trim_end(), "");
    }
}
