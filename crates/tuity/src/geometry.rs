//! Positions and sizes on screen, in whole terminal cells.
//!
//! Every operation saturates instead of underflowing: an inset larger than
//! its rect, or a split past its edge, yields an empty rect, never a panic
//! or a wrapped-around coordinate.

// ========================================================================
// Constants
// ========================================================================

/// What a percent is out of.
const PERCENT: u32 = 100;

// ========================================================================
// Data Structures
// ========================================================================

/// A length in a run of cells that [`share`] lays out.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum Portion {
    /// Exactly this many cells.
    Cells(u16),
    /// A share, by weight, of the cells the others leave.
    Flex(u16),
    /// This percent of the run, by [`percent_of`].
    Percent(u8),
}

/// A cell position, from 0 at the top left.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct Point {
    /// The column.
    pub x: u16,
    /// The row.
    pub y: u16,
}

/// A rectangle of cells: its top left corner and its size.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct Rect {
    /// The height in rows.
    pub height: u16,
    /// The width in columns.
    pub width: u16,
    /// The left column.
    pub x: u16,
    /// The top row.
    pub y: u16,
}

/// A size in cells.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct Size {
    /// The height in rows.
    pub height: u16,
    /// The width in columns.
    pub width: u16,
}

// ========================================================================
// Point Implementations
// ========================================================================

impl Point {
    /// The point at column `x` and row `y`.
    pub const fn new(x: u16, y: u16) -> Self {
        Self { x, y }
    }
}

// ========================================================================
// Rect Implementations
// ========================================================================

impl Rect {
    /// The rect with its top left at `x`, `y` and the given size. A rect
    /// that would reach past `u16::MAX` is cut at it.
    pub const fn new(x: u16, y: u16, width: u16, height: u16) -> Self {
        Self {
            height: if height > u16::MAX - y {
                u16::MAX - y
            } else {
                height
            },
            width: if width > u16::MAX - x {
                u16::MAX - x
            } else {
                width
            },
            x,
            y,
        }
    }

    /// The rect at the origin covering `size`.
    pub const fn from_size(size: Size) -> Self {
        Self::new(0, 0, size.width, size.height)
    }

    /// The column just right of the rect.
    pub const fn right(self) -> u16 {
        self.x.saturating_add(self.width)
    }

    /// The row just below the rect.
    pub const fn bottom(self) -> u16 {
        self.y.saturating_add(self.height)
    }

    /// The rect's size.
    pub const fn size(self) -> Size {
        Size::new(self.width, self.height)
    }

    /// Whether `point` lies inside the rect.
    pub const fn contains(self, point: Point) -> bool {
        point.x >= self.x && point.x < self.right() && point.y >= self.y && point.y < self.bottom()
    }

    /// The cell inside nearest `point`; the first cell when there is none.
    pub(crate) fn nearest(self, point: Point) -> Point {
        let (right, bottom) = (
            self.right().saturating_sub(1),
            self.bottom().saturating_sub(1),
        );
        Point::new(
            point.x.min(right).max(self.x),
            point.y.min(bottom).max(self.y),
        )
    }

    /// The rect shrunk by `horizontal` columns on the left and right and
    /// `vertical` rows on the top and bottom; empty when the insets meet.
    #[must_use]
    pub fn inset(self, horizontal: u16, vertical: u16) -> Self {
        let width = self.width.saturating_sub(horizontal.saturating_mul(2));
        let height = self.height.saturating_sub(vertical.saturating_mul(2));
        if width == 0 || height == 0 {
            return Self::new(self.x, self.y, 0, 0);
        }
        Self::new(self.x + horizontal, self.y + vertical, width, height)
    }

    /// The cells both rects cover; empty, at `self`'s corner, when they share none.
    #[must_use]
    pub fn intersection(self, other: Self) -> Self {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        if right <= x || bottom <= y {
            return Self::new(self.x, self.y, 0, 0);
        }
        Self::new(x, y, right - x, bottom - y)
    }

    /// Whether the rect covers no cell.
    pub const fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }

    /// Splits off `rows` from the top; returns (top, rest).
    pub fn split_top(self, rows: u16) -> (Self, Self) {
        let rows = rows.min(self.height);
        let top = Self::new(self.x, self.y, self.width, rows);
        let rest = Self::new(self.x, self.y + rows, self.width, self.height - rows);
        (top, rest)
    }

    /// Splits off `rows` from the bottom; returns (rest, bottom).
    pub fn split_bottom(self, rows: u16) -> (Self, Self) {
        let (rest, bottom) = self.split_top(self.height - rows.min(self.height));
        (rest, bottom)
    }

    /// Splits off `cols` from the left; returns (left, rest).
    pub fn split_left(self, cols: u16) -> (Self, Self) {
        let cols = cols.min(self.width);
        let left = Self::new(self.x, self.y, cols, self.height);
        let rest = Self::new(self.x + cols, self.y, self.width - cols, self.height);
        (left, rest)
    }

    /// Splits off `cols` from the right; returns (rest, right).
    pub fn split_right(self, cols: u16) -> (Self, Self) {
        self.split_left(self.width - cols.min(self.width))
    }
}

// ========================================================================
// Size Implementations
// ========================================================================

impl Size {
    /// The size `width` columns by `height` rows.
    pub const fn new(width: u16, height: u16) -> Self {
        Self { height, width }
    }

    /// The number of cells the size covers.
    pub const fn area(self) -> usize {
        self.width as usize * self.height as usize
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The lengths of `portions` in a run `total` cells long, `reserved` of
/// which are kept back (for gaps): fixed and percent portions take their
/// length, percents of `total`, and the flexible ones share what is left by
/// weight, the remainder one cell each to the first of them, so the lengths
/// sum exactly. Nothing is cut to fit; that is the caller's to do.
pub(crate) fn share(total: u16, reserved: u16, portions: &[Portion]) -> Vec<u16> {
    let mut lengths: Vec<u16> = portions
        .iter()
        .map(|portion| match *portion {
            Portion::Cells(cells) => cells,
            Portion::Percent(percent) => percent_of(total, percent),
            Portion::Flex(_) => 0,
        })
        .collect();
    let fixed: u32 = lengths.iter().map(|&length| u32::from(length)).sum();
    let rest = u32::from(total).saturating_sub(fixed + u32::from(reserved));
    let weights: Vec<u32> = portions
        .iter()
        .map(|portion| match *portion {
            Portion::Flex(weight) => u32::from(weight),
            Portion::Cells(_) | Portion::Percent(_) => 0,
        })
        .collect();
    let weight: u32 = weights.iter().sum();
    if weight == 0 {
        return lengths;
    }
    let parts: Vec<u32> = weights.iter().map(|each| rest * each / weight).collect();
    let mut left = rest - parts.iter().sum::<u32>();
    for ((length, each), part) in lengths.iter_mut().zip(weights).zip(parts) {
        if each == 0 {
            continue;
        }
        let extra = u32::from(left > 0);
        left -= extra;
        *length = u16::try_from(part + extra).unwrap_or(u16::MAX);
    }
    lengths
}

/// `percent` of `cells`, rounded down; a percent above 100 takes all of
/// them.
pub(crate) fn percent_of(cells: u16, percent: u8) -> u16 {
    let part = u32::from(cells) * u32::from(percent).min(PERCENT) / PERCENT;
    u16::try_from(part).unwrap_or(cells)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_intersection_of_disjoint_rects_is_empty() {
        let a = Rect::new(0, 0, 3, 3);
        let b = Rect::new(5, 5, 2, 2);
        assert!(a.intersection(b).is_empty());
        assert!(
            a.intersection(Rect::new(3, 0, 2, 2)).is_empty(),
            "edges touch"
        );
    }

    #[test]
    fn test_intersection_of_overlapping_rects_is_the_shared_cells() {
        let a = Rect::new(0, 0, 4, 4);
        let b = Rect::new(2, 1, 5, 5);
        assert_eq!(a.intersection(b), Rect::new(2, 1, 2, 3));
    }

    #[test]
    fn test_inset_larger_than_rect_saturates_to_empty() {
        let rect = Rect::new(2, 2, 4, 3);
        assert!(rect.inset(2, 0).is_empty());
        assert!(rect.inset(0, 2).is_empty());
        assert!(rect.inset(u16::MAX, u16::MAX).is_empty());
        assert_eq!(rect.inset(1, 1), Rect::new(3, 3, 2, 1));
    }

    #[test]
    fn test_splits_past_the_edge_take_the_whole_rect() {
        let rect = Rect::new(1, 1, 4, 3);
        assert_eq!(rect.split_top(9), (rect, Rect::new(1, 4, 4, 0)));
        assert_eq!(
            rect.split_bottom(1),
            (Rect::new(1, 1, 4, 2), Rect::new(1, 3, 4, 1))
        );
        assert_eq!(
            rect.split_left(1),
            (Rect::new(1, 1, 1, 3), Rect::new(2, 1, 3, 3))
        );
        assert_eq!(rect.split_right(9).1, rect);
    }

    #[test]
    fn test_new_cuts_a_rect_reaching_past_the_coordinate_range() {
        let rect = Rect::new(u16::MAX - 2, 0, 10, 1);
        assert_eq!(rect.right(), u16::MAX);
    }
}
