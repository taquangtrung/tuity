//! [`Block`]: borders on any of an area's four sides and a title on the
//! top one, cut to fit and never wrapped; drawing it returns the inner
//! area, where the block's content goes.

use std::ops::{BitAnd, BitOr, BitOrAssign};

use crate::geometry::Rect;
use crate::style::{Role, Theme};
use crate::text::Line;

use crate::backend::Input;
use crate::ui::{EventCx, Frame, Widget, WidgetId};

// ========================================================================
// Constants
// ========================================================================

/// The glyphs a border is drawn with.
const HORIZONTAL: &str = "─";
const VERTICAL: &str = "│";
const TOP_LEFT: &str = "┌";
const TOP_RIGHT: &str = "┐";
const BOTTOM_LEFT: &str = "└";
const BOTTOM_RIGHT: &str = "┘";

// ========================================================================
// Data Structures
// ========================================================================

/// A frame around an area, with an optional title.
#[derive(Clone, Debug)]
pub struct Block {
    /// The sides drawn.
    borders: Borders,
    /// The widget's id.
    id: WidgetId,
    /// The title, on the top row between the corners.
    title: Option<Line>,
}

/// The sides of a [`Block`] that have a border, as a set of flags.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct Borders(u8);

// ========================================================================
// Block Implementations
// ========================================================================

impl Block {
    /// A block with a border on each side in `borders`.
    pub fn new(id: WidgetId, borders: Borders) -> Self {
        Self {
            borders,
            id,
            title: None,
        }
    }

    /// The block with `title` on its top row, cut to fit.
    #[must_use]
    pub fn title(self, title: Line) -> Self {
        Self {
            title: Some(title),
            ..self
        }
    }

    /// The cells the border on `side` takes: 1 when drawn, else 0.
    fn side(&self, side: Borders) -> u16 {
        u16::from(self.borders.contains(side))
    }

    /// The rows above the inner area: the top border's, or the title's.
    fn top_rows(&self) -> u16 {
        u16::from(self.borders.contains(Borders::TOP) || self.title.is_some())
    }
}

impl Widget for Block {
    type Response = ();
    type Output = Rect;

    fn id(&self) -> WidgetId {
        self.id
    }

    fn handle(&mut self, _input: &Input, _cx: &mut EventCx<'_>) {}

    /// Draws the borders and title; returns the area inside them.
    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, theme: &Theme) -> Rect {
        if area.is_empty() {
            return area;
        }
        let style = theme.style(Role::Border);
        let (left, right) = (self.side(Borders::LEFT), self.side(Borders::RIGHT));
        let (top, bottom) = (self.side(Borders::TOP), self.side(Borders::BOTTOM));
        let (rest, bottom_row) = area.split_bottom(bottom);
        let (top_row, _) = rest.split_top(top);
        for row in [top_row, bottom_row]
            .into_iter()
            .filter(|row| !row.is_empty())
        {
            frame.draw_str(row, &HORIZONTAL.repeat(usize::from(row.width)), style);
        }
        let (left_column, rest) = area.split_left(left);
        let (middle, right_column) = rest.split_right(right);
        for column in [left_column, right_column] {
            for y in column.y..column.bottom() {
                frame.draw_str(Rect::new(column.x, y, column.width, 1), VERTICAL, style);
            }
        }
        let (last_x, last_y) = (area.right() - 1, area.bottom() - 1);
        let corners = [
            (Borders::TOP | Borders::LEFT, area.x, area.y, TOP_LEFT),
            (Borders::TOP | Borders::RIGHT, last_x, area.y, TOP_RIGHT),
            (Borders::BOTTOM | Borders::LEFT, area.x, last_y, BOTTOM_LEFT),
            (
                Borders::BOTTOM | Borders::RIGHT,
                last_x,
                last_y,
                BOTTOM_RIGHT,
            ),
        ];
        for (sides, x, y, glyph) in corners {
            if self.borders.contains(sides) {
                frame.draw_str(Rect::new(x, y, 1, 1), glyph, style);
            }
        }
        if let Some(title) = &self.title {
            frame.draw_line(Rect::new(middle.x, area.y, middle.width, 1), title);
        }
        let (_, inner) = middle.split_top(self.top_rows());
        let (inner, _) = inner.split_bottom(bottom);
        inner
    }

    /// The rows the top and bottom borders take.
    fn measure(&self, _width: u16, _theme: &Theme) -> usize {
        usize::from(self.top_rows() + self.side(Borders::BOTTOM))
    }
}

// ========================================================================
// Borders Implementations
// ========================================================================

impl Borders {
    /// Every side.
    pub const ALL: Self = Self(Self::BOTTOM.0 | Self::LEFT.0 | Self::RIGHT.0 | Self::TOP.0);
    /// The bottom side.
    pub const BOTTOM: Self = Self(1 << 0);
    /// The left side.
    pub const LEFT: Self = Self(1 << 1);
    /// No side.
    pub const NONE: Self = Self(0);
    /// The right side.
    pub const RIGHT: Self = Self(1 << 2);
    /// The top side.
    pub const TOP: Self = Self(1 << 3);

    /// Whether every side in `other` is in this set.
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

impl BitOr for Borders {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl BitAnd for Borders {
    type Output = Self;

    fn bitand(self, rhs: Self) -> Self {
        Self(self.0 & rhs.0)
    }
}

impl BitOrAssign for Borders {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use crate::cell::CellBuffer;
    use crate::geometry::Size;

    use super::*;
    use crate::testing::draw_widget;
    use crate::ui::{FocusTree, Overlay};

    #[test]
    fn test_block_title_is_truncated_not_wrapped_when_too_long() {
        let title = Line::raw("a very long title");
        let mut block = Block::new(WidgetId::new("b"), Borders::ALL).title(title);
        let buffer = draw_widget(&mut block, Size::new(8, 4), &Theme::default());
        assert_eq!(buffer.row_text(0), "┌a very┐");
        assert_eq!(buffer.row_text(1), "│      │");
        assert_eq!(buffer.row_text(2), "│      │");
        assert_eq!(buffer.row_text(3), "└──────┘");
    }

    #[test]
    fn test_block_inner_area_excludes_only_the_drawn_sides() {
        let mut buffer = CellBuffer::new(Size::new(10, 5));
        let mut overlay = Overlay::new();
        let mut focus = FocusTree::new();
        let mut frame = Frame::new(&mut buffer, &mut overlay, &mut focus, Instant::now());
        let area = Rect::new(1, 1, 8, 4);
        let theme = Theme::default();
        let all = Block::new(WidgetId::new("b"), Borders::ALL).draw(&mut frame, area, &theme);
        assert_eq!(all, Rect::new(2, 2, 6, 2));
        let sides = Borders::LEFT | Borders::BOTTOM;
        let some = Block::new(WidgetId::new("b"), sides).draw(&mut frame, area, &theme);
        assert_eq!(some, Rect::new(2, 1, 7, 3));
        let titled = Block::new(WidgetId::new("b"), Borders::NONE)
            .title(Line::raw("t"))
            .draw(&mut frame, area, &theme);
        assert_eq!(titled, Rect::new(1, 2, 8, 3), "a title takes the top row");
    }
}
