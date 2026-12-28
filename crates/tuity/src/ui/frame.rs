//! [`Frame`]: the clipped drawing surface a frame is drawn on. It writes
//! into the screen's cell buffer (the base layer) or, inside
//! [`Frame::overlay`], into an [`Overlay`] that is composited above the
//! base when the frame ends, so a popup drawn early still covers what the
//! base draws after it.
//!
//! [`Frame::scrolled`] draws content taller than its view moved up by
//! some rows, and [`Frame::scrolled_by`] content wider than it moved left
//! by some columns too: what draws inside lands that much higher and
//! further left on screen, cut to the view, and widgets register the
//! rects where they show.
//!
//! [`Frame::draw_layout`] draws a row range of a cached layout, which is
//! what keeps drawing a long transcript proportional to the visible rows.
//!
//! A linked [`Span`] adds its URL to the frame's links and draws in the
//! theme's link style ([`Frame::with_link_style`]) under its own style.

use std::time::Instant;

use crate::cell::{Cell, CellBuffer, CellWidth, Cursor};
use crate::geometry::{Point, Rect, Size};
use crate::image::Image;
use crate::style::link::LinkId;
use crate::style::{ColorDepth, Style};
use crate::text::width::{clusters, truncate, width};
use crate::text::{CachedBlock, Line, Span, TextLayout};

use super::focus::{FocusTree, ScrollWindow};

// ========================================================================
// Constants
// ========================================================================

/// What a column no character fits in is drawn as.
const BLANK: &str = " ";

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
    /// How many colours the terminal shows.
    depth: ColorDepth,
    /// The focus tree being rebuilt this frame.
    focus: &'a mut FocusTree,
    /// Whether drawing goes to the overlay.
    in_overlay: bool,
    /// The style a linked span draws in under its own.
    link_style: Style,
    /// The time the frame is drawn at.
    now: Instant,
    /// The overlay layer.
    overlay: &'a mut Overlay,
    /// Where committed rows go, when the screen has scrollback.
    scrollback: Option<&'a mut Vec<CellBuffer>>,
    /// The columns and rows drawing is moved left and up by, inside
    /// [`Frame::scrolled_by`]; the clip and every area drawn to are in
    /// cells before the move.
    shift: Point,
}

/// The layer drawn above the base: its cells and which of them were drawn.
#[doc(hidden)]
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
    #[doc(hidden)]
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
            depth: ColorDepth::TrueColor,
            focus,
            in_overlay: false,
            link_style: Style::new(),
            now,
            overlay,
            scrollback: None,
            shift: Point::new(0, 0),
        }
    }

    /// The frame, committing rows to `scrollback` when given one.
    #[doc(hidden)]
    #[must_use]
    pub fn with_scrollback(mut self, scrollback: Option<&'a mut Vec<CellBuffer>>) -> Self {
        self.scrollback = scrollback;
        self
    }

    /// The frame, drawing linked spans in `style` (the theme's
    /// [`Role::Link`](crate::style::Role::Link)) under their own style.
    #[doc(hidden)]
    #[must_use]
    pub fn with_link_style(mut self, style: Style) -> Self {
        self.link_style = style;
        self
    }

    /// The frame, on a terminal showing colours to `depth`.
    #[doc(hidden)]
    #[must_use]
    pub fn with_color_depth(mut self, depth: ColorDepth) -> Self {
        self.depth = depth;
        self
    }

    /// How many colours the terminal shows. Colours are brought down to it
    /// after drawing; ask to draw what no colour tells apart another way.
    pub fn color_depth(&self) -> ColorDepth {
        self.depth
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
            for (piece, line_style, span) in layout_row_pieces(block, usize::from(y)) {
                let rest = Rect::new(x, y, area.right().saturating_sub(x), 1);
                let style = span_style(&mut buffer, self.link_style, line_style, span);
                x += buffer.set_str(rest, piece, style);
            }
            if let Some(fill) = row_line(block, usize::from(y)).and_then(|line| line.fill) {
                let rest = Rect::new(x, y, area.right().saturating_sub(x), 1);
                buffer.fill(rest, Cell::styled(' ', fill));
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
        let area = self.to_screen(area.intersection(self.clip));
        self.mark(area);
        self.target().fill(area, Cell::styled(' ', style));
    }

    /// Blanks every cell of `area`, removing whatever was drawn there.
    pub fn clear(&mut self, area: Rect) {
        self.fill(area, Style::new());
    }

    /// Writes `text` along the top row of `area`, cropped to the clip; a
    /// wide cluster the clip cuts in half leaves a blank in its visible
    /// half. Returns the columns the text takes in `area`, clipped or not,
    /// so the next piece of a row starts after it.
    pub fn draw_str(&mut self, area: Rect, text: &str, style: Style) -> u16 {
        let row = Rect::new(area.x, area.y, area.width, area.height.min(1));
        let visible = row.intersection(self.clip);
        let mut x = area.x;
        for cluster in clusters(text) {
            let cells = match cluster.width {
                0 => continue,
                1 => 1,
                _ => 2,
            };
            let Some(end) = x.checked_add(cells).filter(|end| *end <= area.right()) else {
                break;
            };
            let shown = self.to_screen(Rect::new(x, area.y, cells, 1).intersection(visible));
            if shown.width == cells {
                self.target().set_str(shown, cluster.text, style);
            } else if !shown.is_empty() {
                self.target().fill(shown, Cell::styled(' ', style));
            }
            x = end;
        }
        let drawn_right = x.clamp(visible.x, visible.right());
        let drawn = Rect::new(
            visible.x,
            visible.y,
            drawn_right - visible.x,
            visible.height,
        );
        let drawn = self.to_screen(drawn);
        self.mark(drawn);
        x - area.x
    }

    /// Writes `line` along the top row of `area`; returns the cells written.
    pub fn draw_line(&mut self, area: Rect, line: &Line) -> u16 {
        let mut x = area.x;
        for span in line.prefix_spans(true).iter().chain(&line.spans) {
            let rest = Rect::new(x, area.y, area.right().saturating_sub(x), area.height);
            if rest.is_empty() {
                break;
            }
            let style = span_style(self.base, self.link_style, line.style, span);
            x += self.draw_str(rest, &span.content, style);
        }
        self.fill_rest(area, x, line);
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
        for (piece, line_style, span) in layout_row_pieces(block, row) {
            let rest = Rect::new(x, area.y, area.right().saturating_sub(x), 1);
            let style = span_style(self.base, self.link_style, line_style, span);
            x += self.draw_str(rest, piece, style);
        }
        if let Some(line) = row_line(block, row) {
            self.fill_rest(area, x, line);
        }
        x - area.x
    }

    /// Draws `image` over the whole of `area`, stretched to it;
    /// [`Image::fit`] gives a size that keeps its shape. It is drawn as
    /// cells of two pixels each, and with the terminal's own graphics where
    /// the screen was given some and nothing is drawn over it. A terminal
    /// without colours shows it in characters of different weight.
    pub fn draw_image(&mut self, area: Rect, image: &Image) {
        let visible = area.intersection(self.clip);
        if visible.is_empty() {
            return;
        }
        let offset = Point::new(visible.x - area.x, visible.y - area.y);
        let shown = self.to_screen(visible);
        self.mark(shown);
        match self.depth == ColorDepth::Monochrome {
            true => self
                .target()
                .place_shaded(image, area.size(), shown, offset),
            false => self.target().place(image, area.size(), shown, offset),
        }
    }

    /// Lays `style` over every cell of `area`.
    pub fn patch_style(&mut self, area: Rect, style: Style) {
        let area = self.to_screen(area.intersection(self.clip));
        self.target().patch_style(area, style);
    }

    /// Lays `style` over every cell of `area`, a part of the screen, on
    /// whichever layer shows there.
    pub(crate) fn highlight(&mut self, area: Rect, style: Style) {
        self.base.patch_style(area, style);
        self.overlay.cells.patch_style(area, style);
    }

    /// Shows the terminal cursor at `cursor` when it is inside the clip,
    /// or hides it with `None`.
    pub fn set_cursor(&mut self, cursor: Option<Cursor>) {
        let cursor = cursor
            .filter(|cursor| self.clip.contains(cursor.position))
            .map(|mut cursor| {
                cursor.position.x -= self.shift.x;
                cursor.position.y -= self.shift.y;
                cursor
            });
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

    /// Runs `draw` with the rows of `area` from `rows` below its top
    /// shown in `area`: what draws at row `area.y + rows` lands on row
    /// `area.y`, and drawing is clipped to what shows. Lay content out
    /// from `area`'s top at its full height; a widget registered in it
    /// registers the part of its rect that shows, empty when none does, so
    /// it stays a tab stop while scrolled out of sight.
    pub fn scrolled<T>(&mut self, area: Rect, rows: u16, draw: impl FnOnce(&mut Self) -> T) -> T {
        self.scrolled_by(area, Point::new(0, rows), draw)
    }

    /// Runs `draw` as [`Frame::scrolled`] does, moved left by `offset.x`
    /// columns as well as up by `offset.y` rows: what draws at
    /// `area.x + offset.x` lands on column `area.x`. Lay content out from
    /// `area`'s top left at its full size; what lies left of or above the
    /// view is cut, and a widget there registers an empty rect.
    pub fn scrolled_by<T>(
        &mut self,
        area: Rect,
        offset: Point,
        draw: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let (saved_clip, saved_shift) = (self.clip, self.shift);
        let shown = area.intersection(saved_clip);
        self.clip = Rect::new(
            shown.x.saturating_add(offset.x),
            shown.y.saturating_add(offset.y),
            shown.width,
            shown.height,
        );
        self.shift = Point::new(
            saved_shift.x.saturating_add(offset.x),
            saved_shift.y.saturating_add(offset.y),
        );
        let saved_window = self.focus.set_window(Some(self.window()));
        let result = draw(self);
        self.focus.set_window(saved_window);
        self.clip = saved_clip;
        self.shift = saved_shift;
        result
    }

    /// The part of `area` that shows, where it shows on screen.
    pub(crate) fn on_screen(&self, area: Rect) -> Rect {
        self.to_screen(area.intersection(self.clip))
    }

    /// Runs `draw` on the overlay layer, above everything in the base
    /// layer, with the clip opened to the whole screen. Inside
    /// [`Frame::scrolled_by`], areas stay in the scrolled cells, so a
    /// popup anchored to a scrolled widget opens beside it.
    pub fn overlay<T>(&mut self, draw: impl FnOnce(&mut Self) -> T) -> T {
        let (saved_clip, saved_layer) = (self.clip, self.in_overlay);
        let screen = self.base.area();
        self.clip = Rect::new(
            screen.x.saturating_add(self.shift.x),
            screen.y.saturating_add(self.shift.y),
            screen.width,
            screen.height,
        );
        self.in_overlay = true;
        let saved_focus_layer = self.focus.set_overlay(true);
        let window = (self.shift != Point::new(0, 0)).then(|| self.window());
        let saved_window = self.focus.set_window(window);
        let result = draw(self);
        self.focus.set_window(saved_window);
        self.focus.set_overlay(saved_focus_layer);
        self.clip = saved_clip;
        self.in_overlay = saved_layer;
        result
    }

    /// The cell drawn at `point` so far, the overlay's where it drew.
    pub fn cell(&self, point: Point) -> Option<&Cell> {
        let point = Point::new(
            point.x.checked_sub(self.shift.x)?,
            point.y.checked_sub(self.shift.y)?,
        );
        match self.overlay.is_drawn(point) {
            true => self.overlay.cells.get(point),
            false => self.base.get(point),
        }
    }

    /// Ends the frame: copies the overlay's drawn cells onto the base.
    #[doc(hidden)]
    pub fn finish(self) {
        self.overlay.composite(self.base);
    }

    /// Paints the top row of `area` from column `x` on when `line` asks.
    fn fill_rest(&mut self, area: Rect, x: u16, line: &Line) {
        if let Some(fill) = line.fill {
            let rest = Rect::new(
                x,
                area.y,
                area.right().saturating_sub(x),
                area.height.min(1),
            );
            self.fill(rest, fill);
        }
    }

    /// The scrolled view drawing is in now, for the focus tree.
    fn window(&self) -> ScrollWindow {
        ScrollWindow {
            clip: self.clip,
            shift: self.shift,
        }
    }

    /// Where `area`, inside the clip, lands on screen.
    fn to_screen(&self, area: Rect) -> Rect {
        let x = area.x.saturating_sub(self.shift.x);
        let y = area.y.saturating_sub(self.shift.y);
        Rect::new(x, y, area.width, area.height)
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

    /// Copies the drawn cells onto `base`. A continuation cell is left to
    /// its wide cell, which writes both halves; one whose wide cell was not
    /// drawn is copied as a blank, so no half is left dangling.
    fn composite(&self, base: &mut CellBuffer) {
        base.take_placements(&self.cells);
        let size = self.cells.size();
        for y in 0..size.height {
            for x in 0..size.width {
                let point = Point::new(x, y);
                if !self.is_drawn(point) {
                    continue;
                }
                let Some(cell) = self.cells.get(point) else {
                    continue;
                };
                if cell.width != CellWidth::Continuation {
                    base.set(point, cell.clone());
                    continue;
                }
                let wide_drawn = x
                    .checked_sub(1)
                    .is_some_and(|left| self.is_drawn(Point::new(left, y)));
                if !wide_drawn {
                    base.set(point, Cell::styled(' ', cell.style));
                }
            }
        }
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The style `span` draws in on a line in `line_style`: a linked span adds
/// its URL to `links` and draws in `link_style` under its own style.
fn span_style(links: &mut CellBuffer, link_style: Style, line_style: Style, span: &Span) -> Style {
    let base = match span.link.as_deref() {
        Some(url) => line_style.patch(link_style).link(links.insert_link(url)),
        None => line_style,
    };
    base.patch(span.style)
}

/// The line visual row `row` of `block` is cut from; none past its end.
fn row_line(block: &CachedBlock, row: usize) -> Option<&Line> {
    block.text.lines.get(block.layout.rows().get(row)?.line)
}

/// The pieces of text visual row `row` of `block` draws, left to right, its
/// prefix first, each with its line's style and its span; none past the layout's end.
fn layout_row_pieces(block: &CachedBlock, row: usize) -> Vec<(&str, Style, &Span)> {
    let layout: &TextLayout = &block.layout;
    let Some(layout_row) = layout.rows().get(row) else {
        return Vec::new();
    };
    let Some(line) = block.text.lines.get(layout_row.line) else {
        return Vec::new();
    };
    let mut pieces = Vec::new();
    let mut room = usize::from(layout_row.prefix);
    for span in line.prefix_spans(layout_row.range.start == 0) {
        let piece = truncate(&span.content, room);
        room -= width(piece);
        pieces.push((piece, line.style, span));
        // A wide character cut in half leaves its column blank.
        if room > 0 && piece.len() < span.content.len() {
            room -= 1;
            pieces.push((BLANK, line.style, span));
        }
    }
    let mut start = 0;
    for span in &line.spans {
        let end = start + span.content.len();
        let from = start.max(layout_row.range.start);
        let to = end.min(layout_row.range.end);
        if from < to {
            pieces.push((&span.content[from - start..to - start], line.style, span));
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
    use crate::geometry::Size;
    use crate::style::{Attributes, Color, UnderlineStyle};
    use crate::text::{Prefix, Span, Text, WrapMode, wrap};
    use crate::ui::WidgetId;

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
    fn test_widget_registered_on_the_overlay_takes_the_pointer_over_the_base() {
        let mut base = CellBuffer::new(Size::new(6, 3));
        let mut overlay = Overlay::new();
        let mut focus = FocusTree::new();
        focus.begin_frame();
        let mut frame = Frame::new(&mut base, &mut overlay, &mut focus, Instant::now());
        frame.overlay(|frame| {
            frame
                .focus()
                .register(WidgetId::new("menu"), Rect::new(0, 0, 6, 3))
        });
        frame
            .focus()
            .register(WidgetId::new("field"), Rect::new(0, 1, 6, 1));
        frame.finish();
        focus.end_frame();
        assert_eq!(
            focus.tab_stop_at(Point::new(1, 1)),
            Some(WidgetId::new("menu"))
        );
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
    fn test_wide_cluster_drawn_on_the_overlay_keeps_both_halves() {
        let buffer = with_frame(Size::new(4, 1), |frame| {
            frame.draw_str(Rect::new(0, 0, 4, 1), "abcd", Style::new());
            frame.overlay(|frame| frame.draw_str(Rect::new(1, 0, 2, 1), "漢", Style::new()));
        });
        assert_eq!(buffer.row_text(0), "a漢d");
        let widths: Vec<CellWidth> = buffer.row(0).iter().map(|cell| cell.width).collect();
        assert_eq!(
            widths,
            [
                CellWidth::Single,
                CellWidth::Wide,
                CellWidth::Continuation,
                CellWidth::Single
            ]
        );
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
    fn test_linked_span_draws_in_the_link_style_under_its_own_and_resolves() {
        let mut base = CellBuffer::new(Size::new(4, 1));
        let mut overlay = Overlay::new();
        let mut focus = FocusTree::new();
        let link_style = Style::new()
            .fg(Color::Indexed(4))
            .underlined(UnderlineStyle::Single);
        let mut frame = Frame::new(&mut base, &mut overlay, &mut focus, Instant::now())
            .with_link_style(link_style);
        let bold = Style::new().with(Attributes::BOLD);
        let line = Line::new(vec![
            Span::styled("ab", bold).with_link("https://a.example"),
            Span::raw("c"),
        ]);
        frame.draw_line(Rect::new(0, 0, 4, 1), &line);
        frame.finish();
        let style_at = |x| base.get(Point::new(x, 0)).map(|cell| cell.style);
        let linked = style_at(1).unwrap_or_default();
        assert_eq!(linked.fg, Some(Color::Indexed(4)));
        assert!(linked.attributes.contains(Attributes::BOLD));
        assert_eq!(
            linked.link.and_then(|id| base.link_url(id)),
            Some("https://a.example")
        );
        assert_eq!(style_at(2), Some(Style::new()), "a plain span is unlinked");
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
    fn test_clip_crops_text_from_the_left_instead_of_shifting_it() {
        let mut written = 0;
        let buffer = with_frame(Size::new(8, 1), |frame| {
            frame.clipped(Rect::new(3, 0, 5, 1), |frame| {
                written = frame.draw_str(Rect::new(0, 0, 8, 1), "abcdefgh", Style::new());
            });
        });
        assert_eq!(buffer.row_text(0), "   defgh");
        assert_eq!(written, 8, "the columns the text takes, clipped or not");
    }

    #[test]
    fn test_text_whose_row_is_above_the_clip_is_not_drawn_on_a_lower_row() {
        let buffer = with_frame(Size::new(4, 2), |frame| {
            frame.clipped(Rect::new(0, 1, 4, 1), |frame| {
                frame.draw_str(Rect::new(0, 0, 4, 2), "abcd", Style::new());
            });
        });
        assert_eq!(buffer.row_text(0), "    ");
        assert_eq!(buffer.row_text(1), "    ");
    }

    #[test]
    fn test_wide_cluster_cut_by_the_left_clip_edge_leaves_a_blank() {
        let buffer = with_frame(Size::new(6, 1), |frame| {
            frame.draw_str(Rect::new(0, 0, 6, 1), "xxxxxx", Style::new());
            frame.clipped(Rect::new(1, 0, 5, 1), |frame| {
                frame.draw_str(Rect::new(0, 0, 6, 1), "\u{4e16}ab", Style::new());
            });
        });
        assert_eq!(buffer.row_text(0), "x abxx");
    }

    #[test]
    fn test_draw_line_keeps_span_columns_under_a_left_clip() {
        let line = Line::new(vec![Span::raw("ab"), Span::raw("cdef")]);
        let buffer = with_frame(Size::new(8, 1), |frame| {
            frame.clipped(Rect::new(3, 0, 5, 1), |frame| {
                frame.draw_line(Rect::new(0, 0, 8, 1), &line);
            });
        });
        assert_eq!(buffer.row_text(0), "   def  ");
    }

    #[test]
    fn test_content_scrolled_left_is_cut_at_the_view_and_registers_where_it_shows() {
        let mut base = CellBuffer::new(Size::new(6, 1));
        let mut overlay = Overlay::new();
        let mut focus = FocusTree::new();
        focus.begin_frame();
        let mut frame = Frame::new(&mut base, &mut overlay, &mut focus, Instant::now());
        frame.scrolled_by(Rect::new(1, 0, 4, 1), Point::new(4, 0), |frame| {
            frame.draw_str(Rect::new(1, 0, 20, 1), "abc界defgh", Style::new());
            frame
                .focus()
                .register(WidgetId::new("cut"), Rect::new(1, 0, 6, 1));
            frame
                .focus()
                .register(WidgetId::new("gone"), Rect::new(1, 0, 2, 1));
        });
        frame.finish();
        focus.end_frame();
        assert_eq!(base.row_text(0), "  def ", "the wide cluster cut in half");
        assert_eq!(
            focus.tab_stop_at(Point::new(1, 0)),
            Some(WidgetId::new("cut"))
        );
        assert_eq!(focus.tab_stop_at(Point::new(0, 0)), None, "cut at the view");
        assert_eq!(focus.tab_stops().len(), 2, "a stop out of sight stays one");
    }

    #[test]
    fn test_scrolled_content_lands_rows_higher_and_registers_where_it_shows() {
        let mut base = CellBuffer::new(Size::new(4, 4));
        let mut overlay = Overlay::new();
        let mut focus = FocusTree::new();
        focus.begin_frame();
        let mut frame = Frame::new(&mut base, &mut overlay, &mut focus, Instant::now());
        frame.scrolled(Rect::new(0, 1, 4, 2), 3, |frame| {
            for y in 1..7 {
                frame.draw_str(Rect::new(0, y, 4, 1), &format!("r{y}"), Style::new());
            }
            frame
                .focus()
                .register(WidgetId::new("half"), Rect::new(0, 3, 4, 2));
            frame
                .focus()
                .register(WidgetId::new("gone"), Rect::new(0, 1, 4, 1));
        });
        frame.draw_str(Rect::new(0, 3, 4, 1), "out", Style::new());
        frame.finish();
        focus.end_frame();
        let rows: Vec<String> = (0..4).map(|y| base.row_text(y)).collect();
        assert_eq!(rows, ["    ", "r4  ", "r5  ", "out "]);
        assert_eq!(
            focus.tab_stop_at(Point::new(0, 1)),
            Some(WidgetId::new("half"))
        );
        assert_eq!(focus.tab_stop_at(Point::new(0, 2)), None, "cut at the view");
        assert_eq!(focus.tab_stops().len(), 2, "a stop out of sight stays one");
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

    #[test]
    fn test_prefix_is_drawn_on_every_row_and_cut_where_the_text_starts() {
        let prefix = Prefix::new(vec![Span::raw("1 ")], vec![Span::raw("表")]);
        let text = Text::from(Line::raw("abcd").with_prefix(prefix));
        for (width, expected) in [(4, ["1 ab", "表cd"]), (2, ["1a", " b"])] {
            let block = CachedBlock {
                layout: wrap(&text, width, WrapMode::Word),
                text: text.clone(),
            };
            let drawn = with_frame(Size::new(width, 2), |frame| {
                frame.draw_layout(frame.area(), &block, 0);
            });
            assert_eq!([drawn.row_text(0), drawn.row_text(1)], expected);
        }
    }

    #[test]
    fn test_decoration_reaches_the_last_column_and_is_cut_there() {
        let rule = Line::decoration(vec![Span::raw("+--"), Span::raw("--")]);
        for (width, expected) in [(5, "+----"), (4, "+---")] {
            let text = Text::from(rule.clone());
            let block = CachedBlock {
                layout: wrap(&text, width, WrapMode::Word),
                text,
            };
            let drawn = with_frame(Size::new(width, 1), |frame| {
                frame.draw_layout(frame.area(), &block, 0);
            });
            assert_eq!(drawn.row_text(0), expected);
        }
    }

    #[test]
    fn test_filled_line_reaches_the_right_edge_on_every_row_and_in_scrollback() {
        let band = Style::new().bg(Color::Indexed(22));
        let filled = Line::styled("ab cde", band).with_fill(band);
        let text = Text::new(vec![
            filled,
            Line::default().with_fill(band),
            Line::raw("x"),
        ]);
        let block = CachedBlock {
            layout: wrap(&text, 5, WrapMode::Word),
            text,
        };
        let mut scrollback = Vec::new();
        let mut base = CellBuffer::new(Size::new(6, 5));
        let mut overlay = Overlay::new();
        let mut focus = FocusTree::new();
        let mut frame = Frame::new(&mut base, &mut overlay, &mut focus, Instant::now())
            .with_scrollback(Some(&mut scrollback));
        frame.commit(&block, 0);
        frame.draw_layout(Rect::new(0, 0, 5, 5), &block, 0);
        frame.finish();
        let banded = |buffer: &CellBuffer, y: u16| -> usize {
            let cells = buffer.row(y).iter();
            cells.filter(|cell| cell.style.bg == band.bg).count()
        };
        let drawn: Vec<usize> = (0..4).map(|y| banded(&base, y)).collect();
        assert_eq!(drawn, [5, 5, 5, 0], "to the area's edge, not the screen's");
        let committed: Vec<usize> = (0..4).map(|y| banded(&scrollback[0], y)).collect();
        assert_eq!(committed, [6, 6, 6, 0]);
        assert_eq!(base.row_text(1).trim_end(), "cde");
    }
}
