//! [`Popup`]: a box drawn on the overlay layer near an anchor and kept
//! fully on screen. It blanks its whole area before its content draws, so
//! nothing under it shows through, and registers itself as a focus
//! container, so opening a trap or popover on its id keeps Tab inside.

use crate::geometry::{Point, Rect, Size};
use crate::style::{Role, Theme};

use crate::ui::{Frame, WidgetId};

// ========================================================================
// Constants
// ========================================================================

/// How far below its anchor a popup placed below it starts: the next row.
const BELOW: u16 = 1;

// ========================================================================
// Data Structures
// ========================================================================

/// A box above the rest of the frame.
#[derive(Clone, Debug)]
pub struct Popup {
    /// The popup's id, its focus container.
    id: WidgetId,
    /// Where it opens.
    placement: Placement,
    /// Where it was last shown.
    rect: Rect,
    /// The size it asks for, cut down to the screen.
    size: Size,
}

/// Where a [`Popup`] opens.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum Placement {
    /// Its bottom row just above the point, its left edge at the point;
    /// below the point when only there it fits.
    Above(Point),
    /// Its top row just below the point, its left edge at the point; above
    /// the point when only there it fits.
    Below(Point),
    /// In the middle of the screen.
    Centered,
}

// ========================================================================
// Popup Implementations
// ========================================================================

impl Popup {
    /// A popup of `size` opening at `placement`.
    pub fn new(id: WidgetId, placement: Placement, size: Size) -> Self {
        Self {
            id,
            placement,
            rect: Rect::default(),
            size,
        }
    }

    /// Opens it at `placement`, `size` large, from the next frame on.
    pub(super) fn set_place(&mut self, placement: Placement, size: Size) {
        self.placement = placement;
        self.size = size;
    }

    /// The popup's id, its focus container.
    pub fn id(&self) -> WidgetId {
        self.id
    }

    /// Where the popup was last shown.
    pub fn rect(&self) -> Rect {
        self.rect
    }

    /// Opens the overlay, clears the area, traps focus, and draws `content`
    /// inside, clipped to the popup's rect, which it is passed. What
    /// `content` registers with the focus tree is inside the popup.
    pub fn show<T>(
        &mut self,
        frame: &mut Frame<'_>,
        theme: &Theme,
        content: impl FnOnce(&mut Frame<'_>, Rect) -> T,
    ) -> T {
        frame.overlay(|frame| {
            let rect = place(self.placement, self.size, frame.area());
            self.rect = rect;
            frame.fill(rect, theme.style(Role::Text));
            frame.focus().enter(self.id, rect);
            let result = frame.clipped(rect, |frame| content(frame, rect));
            frame.focus().leave();
            result
        })
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The rect of `size` at `placement`, moved as little as needed to stay
/// inside `screen` and cut down to it when larger.
fn place(placement: Placement, size: Size, screen: Rect) -> Rect {
    let width = size.width.min(screen.width);
    let height = size.height.min(screen.height);
    let last_x = screen.right() - width;
    let last_y = screen.bottom() - height;
    let (x, y) = match placement {
        Placement::Above(anchor) => {
            let above = anchor.y.checked_sub(height).filter(|y| *y >= screen.y);
            let below = Some(anchor.y.saturating_add(BELOW)).filter(|y| *y <= last_y);
            (anchor.x, above.or(below).unwrap_or(screen.y))
        }
        Placement::Below(anchor) => {
            let below = Some(anchor.y.saturating_add(BELOW)).filter(|y| *y <= last_y);
            let above = anchor.y.checked_sub(height).filter(|y| *y >= screen.y);
            (anchor.x, below.or(above).unwrap_or(last_y))
        }
        Placement::Centered => (
            screen.x + (screen.width - width) / 2,
            screen.y + (screen.height - height) / 2,
        ),
    };
    Rect::new(
        x.clamp(screen.x, last_x),
        y.clamp(screen.y, last_y),
        width,
        height,
    )
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use crate::cell::CellBuffer;
    use crate::style::Style;

    use super::*;
    use crate::ui::{FocusTree, Overlay};

    const SCREEN: Size = Size::new(80, 24);
    const POPUP: Size = Size::new(10, 5);

    /// Shows a popup at `placement` on a screen of `SCREEN` and returns
    /// the rect its content was given.
    fn shown_rect(placement: Placement, size: Size) -> Rect {
        let mut buffer = CellBuffer::new(SCREEN);
        let mut overlay = Overlay::new();
        let mut focus = FocusTree::new();
        let mut frame = Frame::new(&mut buffer, &mut overlay, &mut focus, Instant::now());
        let mut popup = Popup::new(WidgetId::new("popup"), placement, size);
        let rect = popup.show(&mut frame, &Theme::default(), |_, rect| rect);
        assert_eq!(popup.rect(), rect);
        rect
    }

    #[test]
    fn test_popup_blanks_every_cell_of_its_area_before_drawing_content() {
        let mut buffer = CellBuffer::new(Size::new(12, 5));
        let mut overlay = Overlay::new();
        let mut focus = FocusTree::new();
        let mut frame = Frame::new(&mut buffer, &mut overlay, &mut focus, Instant::now());
        let screen = frame.area();
        let mut popup = Popup::new(WidgetId::new("popup"), Placement::Centered, Size::new(6, 3));
        let rect = popup.show(&mut frame, &Theme::default(), |frame, rect| {
            frame.draw_str(rect, "hi", Style::new());
            rect
        });
        for y in 0..screen.height {
            frame.draw_str(
                Rect::new(0, y, screen.width, 1),
                &"x".repeat(12),
                Style::new(),
            );
        }
        frame.finish();
        assert_eq!(rect, Rect::new(3, 1, 6, 3));
        assert_eq!(buffer.row_text(0), "x".repeat(12));
        assert_eq!(buffer.row_text(1), "xxxhi    xxx");
        assert_eq!(buffer.row_text(2), "xxx      xxx");
        assert_eq!(buffer.row_text(3), "xxx      xxx");
        assert_eq!(buffer.row_text(4), "x".repeat(12));
    }

    #[test]
    fn test_popup_is_placed_fully_on_screen_near_its_anchor() {
        let below = shown_rect(Placement::Below(Point::new(3, 2)), POPUP);
        assert_eq!(below, Rect::new(3, 3, 10, 5), "just below the anchor");
        let above = shown_rect(Placement::Above(Point::new(3, 12)), POPUP);
        assert_eq!(above, Rect::new(3, 7, 10, 5), "just above the anchor");
        let flipped_up = shown_rect(Placement::Below(Point::new(75, 20)), POPUP);
        assert_eq!(flipped_up, Rect::new(70, 15, 10, 5), "no room below");
        let flipped_down = shown_rect(Placement::Above(Point::new(3, 2)), POPUP);
        assert_eq!(flipped_down, Rect::new(3, 3, 10, 5), "no room above");
        let tall = shown_rect(Placement::Below(Point::new(3, 12)), Size::new(10, 20));
        assert_eq!(tall, Rect::new(3, 4, 10, 20), "no room either side");
        let huge = shown_rect(Placement::Centered, Size::new(100, 30));
        assert_eq!(huge, Rect::new(0, 0, 80, 24), "cut down to the screen");
        let centered = shown_rect(Placement::Centered, POPUP);
        assert_eq!(centered, Rect::new(35, 9, 10, 5));
    }

    #[test]
    fn test_popup_keeps_tab_inside_its_content_when_trapped() {
        let id = WidgetId::new("popup");
        let mut buffer = CellBuffer::new(SCREEN);
        let mut overlay = Overlay::new();
        let mut focus = FocusTree::new();
        focus.begin_frame();
        let mut frame = Frame::new(&mut buffer, &mut overlay, &mut focus, Instant::now());
        frame
            .focus()
            .register(WidgetId::new("behind"), Rect::new(0, 0, 5, 1));
        let mut popup = Popup::new(id, Placement::Centered, POPUP);
        popup.show(&mut frame, &Theme::default(), |frame, rect| {
            frame.focus().register(id.child(0), rect);
            frame.focus().register(id.child(1), rect);
        });
        frame
            .focus()
            .register(WidgetId::new("after"), Rect::new(0, 1, 5, 1));
        frame.finish();
        focus.end_frame();
        focus.open_trap(id);
        assert_eq!(focus.tab_stops(), [id.child(0), id.child(1)]);
    }
}
