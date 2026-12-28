//! Row and column layout in whole cells: [`place`] lays children out along
//! an axis, and [`content_rows`] says how tall a column or row of them is.
//!
//! # Why an integer solver, not taffy
//!
//! taffy is a full flexbox and grid engine working in `f32`. A terminal lays
//! out in whole cells, so every taffy result would be rounded, and rounding
//! is the hard part: three flex children sharing 10 cells must come out as
//! 4, 3, 3, summing exactly, with no cell lost or drawn twice, and a float
//! engine leaves that to the caller. tuity needs only one-axis stacking with
//! fixed, percent, flex, and content sizes, which this module does in a few
//! dozen lines of integer arithmetic, with the remainder rule stated and
//! tested. The cost of taffy (a dependency, floats at every boundary, a
//! node tree to mirror the element tree) buys features no tuity element
//! uses: wrapping, grids, absolute positioning, alignment beyond start.
//! Should those be needed, taffy can sit behind [`place`] without changing
//! its callers.
//!
//! # The rules
//!
//! Along the axis, a child takes [`Extent::Cells`] exactly,
//! [`Extent::Percent`] of the area, and [`Extent::Auto`] its content: its
//! measured rows in a column, its natural width in a row (a child with no
//! natural width shares the rest as `Flex(1)`). [`Extent::Flex`] children
//! share what is left by weight, the remainder cells going one each to the
//! first flex children, so sizes sum exactly. Across the axis a child fills
//! the area unless it has a fixed or percent size. Children are placed in
//! order with `gap` cells between them; what does not fit is cut at the
//! area's edge, never overlapped.
//!
//! A child with a minimum takes at least that many cells along the axis, the
//! flexible children sharing what is left. When the children do not fit and
//! were given different keep ranks, the lowest ranked give up their cells
//! first, down to none, the last placed first among equals.

use std::cmp::Reverse;

use crate::geometry::{Portion, Rect, percent_of, share};

// ========================================================================
// Constants
// ========================================================================

/// The weight a child with no natural width shares the rest of a row by.
const DEFAULT_FLEX: u16 = 1;

// ========================================================================
// Data Structures
// ========================================================================

/// The direction children are stacked in.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[doc(hidden)]
pub enum Axis {
    /// Top to bottom.
    #[default]
    Column,
    /// Left to right.
    Row,
}

/// A size along one axis.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum Extent {
    /// What the content needs.
    #[default]
    Auto,
    /// Exactly this many cells.
    Cells(u16),
    /// A share of the room fixed sizes leave, by weight.
    Flex(u16),
    /// This percent of the area.
    Percent(u8),
}

/// Space inside an element's edges, in cells.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct Edges {
    /// Rows below.
    pub bottom: u16,
    /// Columns on the left.
    pub left: u16,
    /// Columns on the right.
    pub right: u16,
    /// Rows above.
    pub top: u16,
}

/// How an element is sized and how it spaces what it holds.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub struct LayoutStyle {
    /// Cells between the children it holds.
    pub gap: u16,
    /// Its height.
    pub height: Extent,
    /// How long it holds its cells when its siblings do not all fit: the
    /// lowest give theirs up first. All equal, the area's edge cuts the last.
    pub keep: u8,
    /// The fewest cells it takes along the axis it is stacked on, while its
    /// siblings fit.
    pub min: u16,
    /// Space between its edges and what it holds.
    pub padding: Edges,
    /// Its width.
    pub width: Extent,
}

// ========================================================================
// Traits
// ========================================================================

/// What [`place`] asks of each child's content.
#[doc(hidden)]
pub trait Measure {
    /// The rows child `index` needs at `width`.
    fn rows(&self, index: usize, width: u16) -> usize;

    /// The columns child `index` needs on one row, or `None` when it has
    /// no natural width and shares the rest of a row instead.
    fn natural_width(&self, _index: usize) -> Option<u16> {
        None
    }
}

// ========================================================================
// Edges Implementations
// ========================================================================

impl Edges {
    /// The same space on every side.
    pub const fn all(cells: u16) -> Self {
        Self {
            bottom: cells,
            left: cells,
            right: cells,
            top: cells,
        }
    }

    /// `area` with this space taken off its edges; empty when they meet.
    pub fn shrink(self, area: Rect) -> Rect {
        let width = area
            .width
            .saturating_sub(self.left.saturating_add(self.right));
        let height = area
            .height
            .saturating_sub(self.top.saturating_add(self.bottom));
        Rect::new(
            area.x.saturating_add(self.left.min(area.width)),
            area.y.saturating_add(self.top.min(area.height)),
            width,
            height,
        )
    }

    /// The columns the left and right take together.
    pub fn horizontal(self) -> u16 {
        self.left.saturating_add(self.right)
    }

    /// The rows the top and bottom take together.
    pub fn vertical(self) -> u16 {
        self.top.saturating_add(self.bottom)
    }
}

// ========================================================================
// LayoutStyle Implementations
// ========================================================================

impl LayoutStyle {
    /// The style with its height set.
    #[must_use]
    pub const fn height(mut self, height: Extent) -> Self {
        self.height = height;
        self
    }

    /// The style with its keep rank set.
    #[must_use]
    pub const fn keep(mut self, keep: u8) -> Self {
        self.keep = keep;
        self
    }

    /// The style with its minimum set.
    #[must_use]
    pub const fn min(mut self, min: u16) -> Self {
        self.min = min;
        self
    }

    /// The style with its width set.
    #[must_use]
    pub const fn width(mut self, width: Extent) -> Self {
        self.width = width;
        self
    }
}

// ========================================================================
// Measure Implementations
// ========================================================================

impl<F: Fn(usize, u16) -> usize> Measure for F {
    fn rows(&self, index: usize, width: u16) -> usize {
        self(index, width)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The rects of `children` stacked along `axis` inside `area`, `gap` cells
/// apart, by the rules in the module docs.
#[doc(hidden)]
pub fn place(
    axis: Axis,
    area: Rect,
    gap: u16,
    children: &[LayoutStyle],
    measure: &impl Measure,
) -> Vec<Rect> {
    let (main, cross) = match axis {
        Axis::Column => (area.height, area.width),
        Axis::Row => (area.width, area.height),
    };
    let sizes = main_sizes(axis, main, cross, gap, children, measure);
    let mut rects = Vec::with_capacity(children.len());
    let mut offset: u16 = 0;
    for (style, size) in children.iter().zip(sizes) {
        let across = cross_size(axis, cross, style);
        let start = offset.min(main);
        let length = size.min(main - start);
        rects.push(match axis {
            Axis::Column => Rect::new(area.x, area.y + start, across, length),
            Axis::Row => Rect::new(area.x + start, area.y, length, across),
        });
        offset = offset.saturating_add(size).saturating_add(gap);
    }
    rects
}

/// The rows `children` stacked along `axis` take at `width`, `gap` cells
/// apart: a column's children's heights and gaps summed, a row's tallest
/// child at the width the row gives it. Flex and percent heights count as
/// their content in a column, which has no height to share yet.
#[doc(hidden)]
pub fn content_rows(
    axis: Axis,
    width: u16,
    gap: u16,
    children: &[LayoutStyle],
    measure: &impl Measure,
) -> usize {
    match axis {
        Axis::Column => {
            let gaps = usize::from(gap) * children.len().saturating_sub(1);
            let rows: usize = children
                .iter()
                .enumerate()
                .map(|(index, style)| {
                    let across = cross_size(axis, width, style);
                    let rows = match style.height {
                        Extent::Cells(cells) => usize::from(cells),
                        _ => measure.rows(index, across),
                    };
                    rows.max(usize::from(style.min))
                })
                .sum();
            rows + gaps
        }
        Axis::Row => {
            let widths = main_sizes(axis, width, u16::MAX, gap, children, measure);
            children
                .iter()
                .zip(widths)
                .enumerate()
                .map(|(index, (style, width))| match style.height {
                    Extent::Cells(cells) => usize::from(cells),
                    _ => measure.rows(index, width),
                })
                .max()
                .unwrap_or(0)
        }
    }
}

/// Each child's size along `axis`, in a `main` long and `cross` wide area,
/// before cutting at the area's edge.
fn main_sizes(
    axis: Axis,
    main: u16,
    cross: u16,
    gap: u16,
    children: &[LayoutStyle],
    measure: &impl Measure,
) -> Vec<u16> {
    let mut portions: Vec<Portion> = children
        .iter()
        .enumerate()
        .map(|(index, style)| {
            let extent = match axis {
                Axis::Column => style.height,
                Axis::Row => style.width,
            };
            match extent {
                Extent::Cells(cells) => Portion::Cells(cells),
                Extent::Percent(percent) => Portion::Percent(percent),
                Extent::Flex(weight) => Portion::Flex(weight),
                Extent::Auto => match axis {
                    Axis::Column => {
                        let rows = measure.rows(index, cross_size(axis, cross, style));
                        Portion::Cells(u16::try_from(rows).unwrap_or(u16::MAX))
                    }
                    Axis::Row => match measure.natural_width(index) {
                        Some(width) => Portion::Cells(width),
                        None => Portion::Flex(DEFAULT_FLEX),
                    },
                },
            }
        })
        .collect();
    let count = u16::try_from(children.len().saturating_sub(1)).unwrap_or(u16::MAX);
    let gaps = gap.saturating_mul(count);
    let mut sizes = share(main, gaps, &portions);
    // Fixing a child at its minimum leaves the flexible ones less to share,
    // which can take another below its own, so this repeats until none is.
    while let Some(index) = (0..children.len()).find(|&index| sizes[index] < children[index].min) {
        portions[index] = Portion::Cells(children[index].min);
        sizes = share(main, gaps, &portions);
    }
    yield_cells(&mut sizes, main.saturating_sub(gaps), children);
    sizes
}

/// Takes what `sizes` run past `room` from the children of the lowest keep
/// rank first, the last placed first among equals. Children all of one rank
/// are left for the area's edge to cut.
fn yield_cells(sizes: &mut [u16], room: u16, children: &[LayoutStyle]) {
    if children.windows(2).all(|pair| pair[0].keep == pair[1].keep) {
        return;
    }
    let total: u32 = sizes.iter().map(|&size| u32::from(size)).sum();
    let mut excess = total.saturating_sub(u32::from(room));
    let mut order: Vec<usize> = (0..children.len()).collect();
    order.sort_by_key(|&index| (children[index].keep, Reverse(index)));
    for index in order {
        let kept = u32::from(sizes[index]).saturating_sub(excess);
        excess -= u32::from(sizes[index]) - kept;
        sizes[index] = u16::try_from(kept).unwrap_or(u16::MAX);
    }
}

/// A child's size across `axis`, in an area `cross` wide that way.
fn cross_size(axis: Axis, cross: u16, style: &LayoutStyle) -> u16 {
    let extent = match axis {
        Axis::Column => style.width,
        Axis::Row => style.height,
    };
    match extent {
        Extent::Cells(cells) => cells.min(cross),
        Extent::Percent(percent) => percent_of(cross, percent),
        Extent::Auto | Extent::Flex(_) => cross,
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn sized(width: Extent, height: Extent) -> LayoutStyle {
        LayoutStyle {
            height,
            width,
            ..LayoutStyle::default()
        }
    }

    fn tall(height: Extent) -> LayoutStyle {
        sized(Extent::Auto, height)
    }

    fn wide(width: Extent) -> LayoutStyle {
        sized(width, Extent::Auto)
    }

    /// Every child needs as many rows as its index plus one.
    fn by_index(index: usize, _width: u16) -> usize {
        index + 1
    }

    #[test]
    fn test_fixed_children_take_their_size_and_flex_children_share_the_rest_by_weight() {
        let area = Rect::new(0, 0, 20, 4);
        let children = [
            wide(Extent::Cells(4)),
            wide(Extent::Flex(1)),
            wide(Extent::Flex(3)),
            wide(Extent::Percent(20)),
        ];
        let rects = place(Axis::Row, area, 0, &children, &by_index);
        let widths: Vec<u16> = rects.iter().map(|rect| rect.width).collect();
        assert_eq!(widths, [4, 3, 9, 4]);
        let xs: Vec<u16> = rects.iter().map(|rect| rect.x).collect();
        assert_eq!(xs, [0, 4, 7, 16]);
        assert!(
            rects.iter().all(|rect| rect.height == 4),
            "stretched across"
        );
    }

    #[test]
    fn test_percent_above_a_hundred_stays_inside_the_parent() {
        let area = Rect::new(0, 0, 10, 4);
        let column = place(
            Axis::Column,
            area,
            0,
            &[wide(Extent::Percent(150))],
            &by_index,
        );
        assert_eq!(column[0].width, 10, "across a column");
        let row = place(Axis::Row, area, 0, &[tall(Extent::Percent(200))], &by_index);
        assert_eq!(row[0].height, 4, "across a row");
    }

    #[test]
    fn test_column_height_is_the_sum_of_measured_children_plus_gaps() {
        let children = [
            tall(Extent::Auto),
            tall(Extent::Cells(5)),
            tall(Extent::Auto),
        ];
        assert_eq!(
            content_rows(Axis::Column, 30, 1, &children, &by_index),
            1 + 5 + 3 + 2
        );
        let rects = place(
            Axis::Column,
            Rect::new(2, 1, 30, 20),
            1,
            &children,
            &by_index,
        );
        let ys: Vec<u16> = rects.iter().map(|rect| rect.y).collect();
        assert_eq!(ys, [1, 3, 9]);
    }

    #[test]
    fn test_row_height_is_its_tallest_child_at_the_width_it_gets() {
        let children = [wide(Extent::Cells(10)), wide(Extent::Flex(1))];
        let rows = |index: usize, width: u16| match index {
            0 => 1,
            _ => usize::from(40 / width.max(1)),
        };
        assert_eq!(
            content_rows(Axis::Row, 30, 0, &children, &rows),
            2,
            "40 / 20"
        );
    }

    #[test]
    fn test_remainder_cells_go_to_the_first_flex_children_so_sizes_sum_exactly() {
        let children = [wide(Extent::Flex(1)); 3];
        let rects = place(Axis::Row, Rect::new(0, 0, 10, 1), 0, &children, &by_index);
        let widths: Vec<u16> = rects.iter().map(|rect| rect.width).collect();
        assert_eq!(widths, [4, 3, 3]);
        let rects = place(Axis::Row, Rect::new(0, 0, 11, 1), 0, &children, &by_index);
        let widths: Vec<u16> = rects.iter().map(|rect| rect.width).collect();
        assert_eq!(widths, [4, 4, 3]);
    }

    #[test]
    fn test_children_that_do_not_fit_are_clipped_not_overlapped() {
        let children = [
            tall(Extent::Cells(3)),
            tall(Extent::Cells(3)),
            tall(Extent::Cells(3)),
        ];
        let rects = place(Axis::Column, Rect::new(0, 0, 5, 5), 0, &children, &by_index);
        assert_eq!(rects[0], Rect::new(0, 0, 5, 3));
        assert_eq!(rects[1], Rect::new(0, 3, 5, 2), "cut at the edge");
        assert!(rects[2].is_empty(), "nothing left: {:?}", rects[2]);
        assert!(
            rects[2].y >= rects[1].bottom(),
            "never drawn over the others"
        );
    }

    /// The heights of `children` stacked in a column `height` rows tall.
    fn heights(height: u16, children: &[LayoutStyle]) -> Vec<u16> {
        let area = Rect::new(0, 0, 5, height);
        let rects = place(Axis::Column, area, 0, children, &by_index);
        rects.iter().map(|rect| rect.height).collect()
    }

    #[test]
    fn test_flex_children_share_what_a_minimum_leaves_and_still_sum_exactly() {
        let flex = tall(Extent::Flex(1));
        assert_eq!(heights(10, &[flex.min(8), flex]), [8, 2]);
        // Fixing the first at 7 takes the second below its own minimum.
        assert_eq!(heights(12, &[flex.min(7), flex.min(3), flex]), [7, 3, 2]);
        assert_eq!(heights(10, &[flex.min(2), flex]), [5, 5], "already met");
    }

    #[test]
    fn test_children_that_do_not_fit_give_up_cells_lowest_keep_first() {
        // A chat screen: messages, a progress line, an input box, a status bar.
        let screen = [
            tall(Extent::Flex(1)).min(1).keep(1),
            tall(Extent::Cells(1)),
            tall(Extent::Cells(3)).keep(2),
            tall(Extent::Cells(2)).keep(3),
        ];
        assert_eq!(heights(10, &screen), [4, 1, 3, 2]);
        assert_eq!(heights(6, &screen), [1, 0, 3, 2], "the progress line goes");
        assert_eq!(heights(4, &screen), [0, 0, 2, 2], "then the messages");
        assert_eq!(heights(1, &screen), [0, 0, 0, 1], "the status bar is last");
    }

    #[test]
    fn test_equal_keep_ranks_give_up_the_last_placed_first() {
        let children = [
            tall(Extent::Cells(3)),
            tall(Extent::Cells(3)),
            tall(Extent::Cells(3)).keep(1),
        ];
        assert_eq!(heights(7, &children), [3, 1, 3]);
    }

    #[test]
    fn test_row_child_with_a_natural_width_takes_it_and_the_rest_share() {
        struct Natural;
        impl Measure for Natural {
            fn rows(&self, _index: usize, _width: u16) -> usize {
                1
            }
            fn natural_width(&self, index: usize) -> Option<u16> {
                (index == 0).then_some(6)
            }
        }
        let children = [LayoutStyle::default(); 2];
        let rects = place(Axis::Row, Rect::new(0, 0, 20, 1), 2, &children, &Natural);
        assert_eq!(rects[0].width, 6);
        assert_eq!((rects[1].x, rects[1].width), (8, 12));
    }
}
