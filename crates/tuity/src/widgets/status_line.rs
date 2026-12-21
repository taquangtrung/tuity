//! [`StatusLine`]: one row of segments, some flush left and some flush
//! right. When the row is too narrow for all of them, the segments of
//! lowest priority are dropped first, never cut in half.

use std::cmp::Reverse;

use crate::geometry::Rect;
use crate::style::{Role, Theme};
use crate::text::Line;

use crate::backend::Input;
use crate::ui::{EventCx, Frame, Widget, WidgetId};

// ========================================================================
// Constants
// ========================================================================

/// The blank columns between two segments.
const SEGMENT_GAP: u16 = 1;

/// The rows a status line takes.
const ROW_HEIGHT: u16 = 1;

// ========================================================================
// Data Structures
// ========================================================================

/// One piece of a [`StatusLine`].
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub struct Segment {
    /// What it shows.
    pub line: Line,
    /// How much it matters: when the row is narrow, the lowest goes first.
    pub priority: u8,
}

/// A row of segments, flush left and flush right.
#[derive(Clone, Debug)]
pub struct StatusLine {
    /// The widget's id.
    id: WidgetId,
    /// The segments drawn from the left edge, left first.
    left: Vec<Segment>,
    /// The segments drawn up to the right edge, left first.
    right: Vec<Segment>,
}

// ========================================================================
// Segment Implementations
// ========================================================================

impl Segment {
    /// A segment showing `line` at `priority`.
    pub fn new(line: Line, priority: u8) -> Self {
        Self { line, priority }
    }
}

// ========================================================================
// StatusLine Implementations
// ========================================================================

impl StatusLine {
    /// A status line with no segment.
    pub fn new(id: WidgetId) -> Self {
        Self {
            id,
            left: Vec::new(),
            right: Vec::new(),
        }
    }

    /// The line with `segment` added after its left segments.
    #[must_use]
    pub fn left(mut self, segment: Segment) -> Self {
        self.left.push(segment);
        self
    }

    /// The line with `segment` added after its right segments.
    #[must_use]
    pub fn right(mut self, segment: Segment) -> Self {
        self.right.push(segment);
        self
    }
}

impl Widget for StatusLine {
    type Response = ();
    type Output = ();

    fn id(&self) -> WidgetId {
        self.id
    }

    fn handle(&mut self, _input: &Input, _cx: &mut EventCx<'_>) {}

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        let (row, _) = area.split_top(ROW_HEIGHT);
        frame.fill(row, theme.style(Role::Text));
        let segments: Vec<&Segment> = self.left.iter().chain(&self.right).collect();
        let mut kept = vec![true; segments.len()];
        let split = self.left.len();
        while needed_width(&segments, &kept, split) > usize::from(row.width) {
            let lowest = (0..segments.len())
                .filter(|index| kept[*index])
                .min_by_key(|index| (segments[*index].priority, Reverse(*index)));
            match lowest {
                Some(index) => kept[index] = false,
                None => break,
            }
        }
        let right = kept_segments(&segments[split..], &kept[split..]);
        let right_width = side_width(&right);
        let right_x = row.right() - right_width.min(usize::from(row.width)) as u16;
        let left = kept_segments(&segments[..split], &kept[..split]);
        for (segments, x) in [(left, row.x), (right, right_x)] {
            let mut x = x;
            for segment in segments {
                let at = Rect::new(x, row.y, row.right().saturating_sub(x), ROW_HEIGHT);
                x += frame.draw_line(at, &segment.line) + SEGMENT_GAP;
            }
        }
    }

    fn measure(&self, _width: u16, _theme: &Theme) -> usize {
        usize::from(ROW_HEIGHT)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The segments of `segments` that `kept` says are kept.
fn kept_segments<'a>(segments: &[&'a Segment], kept: &[bool]) -> Vec<&'a Segment> {
    segments
        .iter()
        .zip(kept)
        .filter(|(_, kept)| **kept)
        .map(|(segment, _)| *segment)
        .collect()
}

/// The cells `segments` take side by side, a gap between each two.
fn side_width(segments: &[&Segment]) -> usize {
    let gaps = segments.len().saturating_sub(1) * usize::from(SEGMENT_GAP);
    segments
        .iter()
        .map(|segment| segment.line.width())
        .sum::<usize>()
        + gaps
}

/// The cells the kept segments take, the first `split` of them on the
/// left, with a gap between the sides when both show something.
fn needed_width(segments: &[&Segment], kept: &[bool], split: usize) -> usize {
    let left = side_width(&kept_segments(&segments[..split], &kept[..split]));
    let right = side_width(&kept_segments(&segments[split..], &kept[split..]));
    let between = match left > 0 && right > 0 {
        true => usize::from(SEGMENT_GAP),
        false => 0,
    };
    left + between + right
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::geometry::Size;

    use super::*;
    use crate::testing::draw_widget;

    fn status() -> StatusLine {
        StatusLine::new(WidgetId::new("status"))
            .left(Segment::new(Line::raw("mode"), 9))
            .left(Segment::new(Line::raw("file.rs"), 5))
            .right(Segment::new(Line::raw("utf-8"), 1))
            .right(Segment::new(Line::raw("ln 1"), 7))
    }

    fn row(width: u16) -> String {
        let buffer = draw_widget(&mut status(), Size::new(width, 1), &Theme::default());
        buffer.row_text(0)
    }

    #[test]
    fn test_status_line_drops_lowest_priority_segments_first_when_narrow() {
        assert_eq!(row(30), "mode file.rs        utf-8 ln 1");
        assert_eq!(row(20), "mode file.rs    ln 1", "utf-8 goes first");
        assert_eq!(row(12), "mode    ln 1", "then file.rs");
        assert_eq!(row(6), "mode  ", "then ln 1");
        assert_eq!(row(3), "   ", "a segment is never cut");
    }
}
