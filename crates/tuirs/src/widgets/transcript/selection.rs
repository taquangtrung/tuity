//! [`Selection`]: a span of a transcript's text between two positions,
//! each a block, a source line, and a byte offset, so it survives scrolling
//! and rewrapping.

use std::ops::Range;

use tuirs_core::text::LineOffset;

// ========================================================================
// Data Structures
// ========================================================================

/// A selection from where the press was to where the pointer is.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Selection {
    /// Where the selection started.
    pub anchor: TextPosition,
    /// How it grows: by cell, word, or line, from the click count.
    pub granularity: Granularity,
    /// Where the selection ends now.
    pub head: TextPosition,
}

/// A position in a transcript's text.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct TextPosition {
    /// The block's index.
    pub index: usize,
    /// The line and byte offset within the block.
    pub offset: LineOffset,
}

/// How a selection grows as the pointer drags.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Granularity {
    /// By cluster: a single click.
    #[default]
    Cell,
    /// By whole lines: a triple click.
    Line,
    /// By whole words: a double click.
    Word,
}

// ========================================================================
// Granularity Implementations
// ========================================================================

impl Granularity {
    /// The granularity a press of `click_count` clicks selects by.
    pub fn from_clicks(click_count: u8) -> Self {
        match click_count {
            0 | 1 => Self::Cell,
            2 => Self::Word,
            _ => Self::Line,
        }
    }
}

// ========================================================================
// Selection Implementations
// ========================================================================

impl Selection {
    /// The selection's ends, first in reading order first.
    pub fn ordered(&self) -> (TextPosition, TextPosition) {
        match self.anchor <= self.head {
            true => (self.anchor, self.head),
            false => (self.head, self.anchor),
        }
    }

    /// Whether the selection covers nothing.
    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    /// The bytes of line `line` of block `index` the selection covers, of a
    /// line `line_len` bytes long; `None` when it covers none of the line.
    pub fn covered(&self, index: usize, line: usize, line_len: usize) -> Option<Range<usize>> {
        let (start, end) = self.ordered();
        let here = TextPosition {
            index,
            offset: LineOffset { line, offset: 0 },
        };
        let line_end = TextPosition {
            index,
            offset: LineOffset {
                line,
                offset: line_len,
            },
        };
        if end < here || start > line_end {
            return None;
        }
        let from = match start.index == index && start.offset.line == line {
            true => start.offset.offset,
            false => 0,
        };
        let to = match end.index == index && end.offset.line == line {
            true => end.offset.offset,
            false => line_len,
        };
        (from < to).then_some(from..to)
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn at(index: usize, line: usize, offset: usize) -> TextPosition {
        TextPosition {
            index,
            offset: LineOffset { line, offset },
        }
    }

    #[test]
    fn test_covered_spans_the_middle_lines_whole_and_the_ends_in_part() {
        let selection = Selection {
            anchor: at(2, 1, 4),
            granularity: Granularity::Cell,
            head: at(0, 3, 2),
        };
        assert_eq!(selection.covered(0, 2, 10), None, "before the start");
        assert_eq!(selection.covered(0, 3, 10), Some(2..10));
        assert_eq!(selection.covered(1, 0, 7), Some(0..7));
        assert_eq!(selection.covered(2, 1, 9), Some(0..4));
        assert_eq!(selection.covered(2, 2, 9), None, "after the end");
    }
}
