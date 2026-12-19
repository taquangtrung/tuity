//! [`ScrollState`]: the scroll position of a view taller than its
//! viewport, in rows counted with `usize`, so content longer than 65,535
//! rows still scrolls. It sticks to the bottom and follows growth until the
//! user scrolls up, and follows the user back to the bottom.

use std::ops::Range;

// ========================================================================
// Data Structures
// ========================================================================

/// How far a view is scrolled, and whether it follows the bottom.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScrollState {
    /// The rows of content.
    content_rows: usize,
    /// The first row shown.
    offset: usize,
    /// Whether the view follows the bottom as content grows.
    stick_to_bottom: bool,
    /// The rows the viewport shows.
    viewport_rows: u16,
}

// ========================================================================
// ScrollState Implementations
// ========================================================================

impl ScrollState {
    /// A view of no content, stuck to the bottom.
    pub const fn new() -> Self {
        Self {
            content_rows: 0,
            offset: 0,
            stick_to_bottom: true,
            viewport_rows: 0,
        }
    }

    /// Sets how many rows the content and the viewport have. A view stuck
    /// to the bottom moves to the new bottom; any other keeps its offset,
    /// held inside the content.
    pub fn set_extent(&mut self, content_rows: usize, viewport_rows: u16) {
        self.content_rows = content_rows;
        self.viewport_rows = viewport_rows;
        self.offset = match self.stick_to_bottom {
            true => self.max_offset(),
            false => self.offset.min(self.max_offset()),
        };
    }

    /// Sets the extent after a relayout (a width change) that moved every
    /// row: the row at the top moves to where `map` says it went, so it
    /// stays in view. A view stuck to the bottom stays there.
    pub fn relayout(
        &mut self,
        content_rows: usize,
        viewport_rows: u16,
        map: impl FnOnce(usize) -> usize,
    ) {
        if !self.stick_to_bottom {
            self.offset = map(self.offset);
        }
        self.set_extent(content_rows, viewport_rows);
    }

    /// Scrolls `rows` rows, positive toward the end. Reaching the bottom
    /// sticks to it; leaving it unsticks.
    pub fn scroll_by(&mut self, rows: isize) {
        let target = match rows.is_negative() {
            true => self.offset.saturating_sub(rows.unsigned_abs()),
            false => self.offset.saturating_add(rows.unsigned_abs()),
        };
        self.scroll_to(target);
    }

    /// Scrolls `pages` viewports, positive toward the end.
    pub fn page(&mut self, pages: isize) {
        let page = isize::try_from(self.viewport_rows.max(1)).unwrap_or(isize::MAX);
        self.scroll_by(pages.saturating_mul(page));
    }

    /// Shows row `offset` at the top, held inside the content.
    pub fn scroll_to(&mut self, offset: usize) {
        self.offset = offset.min(self.max_offset());
        self.stick_to_bottom = self.offset == self.max_offset();
    }

    /// Scrolls to the bottom and follows it.
    pub fn to_bottom(&mut self) {
        self.stick_to_bottom = true;
        self.offset = self.max_offset();
    }

    /// The first row shown.
    pub fn offset(&self) -> usize {
        self.offset
    }

    /// The rows below the viewport.
    pub fn rows_below(&self) -> usize {
        self.max_offset() - self.offset
    }

    /// The rows shown.
    pub fn visible(&self) -> Range<usize> {
        let end = self.offset.saturating_add(usize::from(self.viewport_rows));
        self.offset..end.min(self.content_rows)
    }

    /// Whether the view follows the bottom.
    pub fn is_stuck_to_bottom(&self) -> bool {
        self.stick_to_bottom
    }

    /// The rows of content.
    pub fn content_rows(&self) -> usize {
        self.content_rows
    }

    /// The rows the viewport shows.
    pub fn viewport_rows(&self) -> u16 {
        self.viewport_rows
    }

    /// The largest offset: the bottom row at the viewport's bottom.
    fn max_offset(&self) -> usize {
        self.content_rows
            .saturating_sub(usize::from(self.viewport_rows))
    }
}

impl Default for ScrollState {
    fn default() -> Self {
        Self::new()
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_offset_past_u16_max_rows_scrolls_correctly() {
        let mut scroll = ScrollState::new();
        scroll.set_extent(200_000, 40);
        assert_eq!(scroll.offset(), 200_000 - 40);
        scroll.scroll_by(-100_000);
        assert_eq!(scroll.offset(), 99_960);
        assert_eq!(scroll.visible(), 99_960..100_000);
        assert_eq!(scroll.rows_below(), 100_000);
        scroll.page(-1);
        assert_eq!(scroll.offset(), 99_920);
    }

    #[test]
    fn test_stick_to_bottom_follows_growth_until_the_user_scrolls_up() {
        let mut scroll = ScrollState::new();
        scroll.set_extent(100, 10);
        scroll.set_extent(120, 10);
        assert_eq!(scroll.offset(), 110, "follows growth");
        scroll.scroll_by(-5);
        scroll.set_extent(150, 10);
        assert_eq!(scroll.offset(), 105, "stays put once scrolled up");
        assert!(!scroll.is_stuck_to_bottom());
        scroll.scroll_by(1_000);
        scroll.set_extent(160, 10);
        assert_eq!(scroll.offset(), 150, "scrolling back down sticks again");
    }

    #[test]
    fn test_content_shorter_than_the_viewport_does_not_scroll() {
        let mut scroll = ScrollState::new();
        scroll.set_extent(3, 10);
        scroll.scroll_by(5);
        assert_eq!(scroll.offset(), 0);
        assert_eq!(scroll.visible(), 0..3);
    }

    #[test]
    fn test_width_change_keeps_the_anchor_row_in_view() {
        let mut scroll = ScrollState::new();
        scroll.set_extent(1_000, 20);
        scroll.scroll_to(300);
        scroll.relayout(2_000, 20, |row| row * 2);
        assert_eq!(scroll.offset(), 600);
        assert!(scroll.visible().contains(&600));
    }
}
