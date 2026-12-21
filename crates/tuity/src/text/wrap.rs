//! Wrapping styled text to a width: [`wrap`] splits each line of a
//! [`Text`] into visual rows, and the [`TextLayout`] it returns maps both
//! ways between byte offsets in a line and rows and columns on screen.
//!
//! The rows of a line partition its bytes: every byte belongs to exactly
//! one row, so the same layout serves drawing, hit-testing, and selection.
//! In word mode, whitespace that reaches past the width hangs at the end of
//! its row instead of starting the next one; a row's `width` never counts
//! more than the wrap width.

use std::ops::Range;

use super::styled::{Line, Text};
use super::width::clusters;

// ========================================================================
// Data Structures
// ========================================================================

/// The visual rows of a [`Text`] at one width.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TextLayout {
    /// The first row of each source line, in line order.
    line_starts: Vec<usize>,
    /// Every row, top to bottom.
    rows: Vec<LayoutRow>,
    /// The width wrapped to.
    width: u16,
}

/// One visual row: a byte range of one flattened source line and its width.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq)]
pub struct LayoutRow {
    /// The source line the row belongs to.
    pub line: usize,
    /// The bytes of the line, its spans' text joined, the row shows.
    pub range: Range<usize>,
    /// The cells the row's text takes, at most the wrap width.
    pub width: u16,
}

/// A visual row and a column in it.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct RowCol {
    /// The column, from 0 at the left.
    pub col: u16,
    /// The row, from 0 at the top of the layout.
    pub row: usize,
}

/// A byte offset within a source line.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct LineOffset {
    /// The source line.
    pub line: usize,
    /// The byte offset in the line's spans' text joined.
    pub offset: usize,
}

/// Where a line may break.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum WrapMode {
    /// After any cluster.
    Character,
    /// Never: each line is one row, cut at the width when drawn.
    None,
    /// After whitespace, or inside a word too long for a row.
    #[default]
    Word,
}

/// The state of one row while a line is being wrapped.
struct RowBuilder {
    /// Where the last whitespace run ended, and the row's width there.
    last_break: Option<BreakPoint>,
    /// The row's first byte.
    start: usize,
    /// The cells taken so far.
    used: usize,
}

/// A place a row may end: after whitespace.
#[derive(Clone, Copy)]
struct BreakPoint {
    /// The byte after the whitespace.
    offset: usize,
    /// The row's width up to there.
    used: usize,
}

// ========================================================================
// RowBuilder Implementations
// ========================================================================

impl RowBuilder {
    /// A row starting at byte `start`.
    fn new(start: usize) -> Self {
        Self {
            last_break: None,
            start,
            used: 0,
        }
    }
}

// ========================================================================
// TextLayout Implementations
// ========================================================================

impl TextLayout {
    /// The number of visual rows.
    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    /// Every row, top to bottom.
    pub fn rows(&self) -> &[LayoutRow] {
        &self.rows
    }

    /// The width the text was wrapped to.
    pub fn width(&self) -> u16 {
        self.width
    }

    /// The rows of source line `line`.
    pub fn line_rows(&self, line: usize) -> Range<usize> {
        let start = self
            .line_starts
            .get(line)
            .copied()
            .unwrap_or(self.rows.len());
        let end = self
            .line_starts
            .get(line + 1)
            .copied()
            .unwrap_or(self.rows.len());
        start..end
    }

    /// The row and column of the byte `offset` within source line `line` of
    /// `text`, the text this layout was built from. An offset on a row
    /// boundary is at the start of the later row; the line's end is after
    /// its last row's text. `None` when the line or offset is out of range
    /// or not on a cluster boundary.
    pub fn position_of(&self, text: &Text, line: usize, offset: usize) -> Option<RowCol> {
        let source = text.lines.get(line)?.plain();
        let rows = self.line_rows(line);
        let row = rows.clone().find(|&row| {
            let range = &self.rows[row].range;
            range.contains(&offset) || (row + 1 == rows.end && offset == range.end)
        })?;
        let range = &self.rows[row].range;
        let start = range.start;
        let row_text = source.get(start..range.end)?;
        let mut col = 0;
        for cluster in clusters(row_text) {
            if start + cluster.offset == offset {
                return Some(RowCol {
                    col: saturate(col),
                    row,
                });
            }
            col += cluster.width;
        }
        (offset == range.end).then_some(RowCol {
            col: saturate(col),
            row,
        })
    }

    /// The byte offset in `text` drawn at `position`: the start of the
    /// cluster covering the column, or the row's end past its text. `None`
    /// when the row is out of range.
    pub fn offset_at(&self, text: &Text, position: RowCol) -> Option<LineOffset> {
        let row = self.rows.get(position.row)?;
        let source = text.lines.get(row.line).map(Line::plain)?;
        let row_text = source.get(row.range.clone())?;
        let target = usize::from(position.col);
        let mut col = 0;
        for cluster in clusters(row_text) {
            if col + cluster.width > target {
                return Some(LineOffset {
                    line: row.line,
                    offset: row.range.start + cluster.offset,
                });
            }
            col += cluster.width;
        }
        Some(LineOffset {
            line: row.line,
            offset: row.range.end,
        })
    }
}

// ========================================================================
// Functions
// ========================================================================

/// `text` wrapped to `width` cells by `mode`. Each line yields at least one
/// row, an empty line one empty row; a width of zero yields no rows.
pub fn wrap(text: &Text, width: u16, mode: WrapMode) -> TextLayout {
    let mut layout = TextLayout {
        line_starts: Vec::with_capacity(text.lines.len()),
        rows: Vec::new(),
        width,
    };
    if width == 0 {
        return layout;
    }
    for (index, line) in text.lines.iter().enumerate() {
        layout.line_starts.push(layout.rows.len());
        let source = line.plain();
        match mode {
            WrapMode::None => layout.rows.push(LayoutRow {
                line: index,
                range: 0..source.len(),
                width: saturate(line.width()).min(width),
            }),
            WrapMode::Character | WrapMode::Word => {
                wrap_line(&source, index, usize::from(width), mode, &mut layout.rows);
            }
        }
    }
    layout
}

/// Pushes the rows of line `line`, whose text is `source`, wrapped to
/// `width` cells, onto `rows`.
fn wrap_line(source: &str, line: usize, width: usize, mode: WrapMode, rows: &mut Vec<LayoutRow>) {
    let mut row = RowBuilder::new(0);
    let push = |rows: &mut Vec<LayoutRow>, start: usize, end: usize, used: usize| {
        rows.push(LayoutRow {
            line,
            range: start..end,
            width: saturate(used.min(width)),
        });
    };
    for cluster in clusters(source) {
        let end = cluster.offset + cluster.text.len();
        let is_space = cluster.text.chars().all(char::is_whitespace);
        if mode == WrapMode::Word && is_space {
            row.used += cluster.width;
            row.last_break = Some(BreakPoint {
                offset: end,
                used: row.used,
            });
            continue;
        }
        if row.used + cluster.width <= width || row.start == cluster.offset {
            row.used += cluster.width;
            continue;
        }
        if let Some(point) = row.last_break.take() {
            push(rows, row.start, point.offset, point.used);
            row = RowBuilder {
                last_break: None,
                start: point.offset,
                used: row.used - point.used,
            };
            if row.used + cluster.width <= width || row.start == cluster.offset {
                row.used += cluster.width;
                continue;
            }
        }
        push(rows, row.start, cluster.offset, row.used);
        row = RowBuilder::new(cluster.offset);
        row.used = cluster.width;
    }
    push(rows, row.start, source.len(), row.used);
}

/// `value` as a column count, cut at `u16::MAX`.
fn saturate(value: usize) -> u16 {
    u16::try_from(value).unwrap_or(u16::MAX)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::width;

    fn row_texts(text: &Text, layout: &TextLayout) -> Vec<String> {
        layout
            .rows()
            .iter()
            .map(|row| text.lines[row.line].plain()[row.range.clone()].to_string())
            .collect()
    }

    #[test]
    fn test_row_count_matches_the_rows_drawn_for_cjk_and_emoji() {
        let text = Text::raw("漢字漢字漢 \u{1F600}\u{1F600}x\nab");
        let layout = wrap(&text, 4, WrapMode::Word);
        let rows = row_texts(&text, &layout);
        assert_eq!(
            rows,
            ["漢字", "漢字", "漢 ", "\u{1F600}\u{1F600}", "x", "ab"]
        );
        assert_eq!(layout.row_count(), rows.len());
        for (row, drawn) in layout.rows().iter().zip(&rows) {
            assert!(usize::from(row.width) <= 4);
            assert_eq!(usize::from(row.width), width::width(drawn).min(4));
        }
    }

    #[test]
    fn test_words_break_at_whitespace_which_hangs() {
        let text = Text::raw("the quick  brown fox");
        let layout = wrap(&text, 10, WrapMode::Word);
        assert_eq!(row_texts(&text, &layout), ["the quick  ", "brown fox"]);
        assert_eq!(
            layout.rows()[0].width,
            10,
            "the hanging space is not counted past the width"
        );
    }

    #[test]
    fn test_word_longer_than_the_width_breaks_inside_the_word() {
        let text = Text::raw("ab cdefgh");
        let layout = wrap(&text, 5, WrapMode::Word);
        assert_eq!(row_texts(&text, &layout), ["ab ", "cdefg", "h"]);
    }

    #[test]
    fn test_wide_cluster_that_does_not_fit_moves_to_the_next_row() {
        let text = Text::raw("abc漢");
        let layout = wrap(&text, 4, WrapMode::Character);
        assert_eq!(row_texts(&text, &layout), ["abc", "漢"]);
        assert_eq!(layout.rows()[0].width, 3);
        let after_space = Text::raw(" ab漢");
        let layout = wrap(&after_space, 3, WrapMode::Word);
        assert_eq!(row_texts(&after_space, &layout), [" ", "ab", "漢"]);
    }

    #[test]
    fn test_a_cluster_wider_than_the_width_still_takes_a_row() {
        let text = Text::raw("漢字");
        let layout = wrap(&text, 1, WrapMode::Character);
        assert_eq!(row_texts(&text, &layout), ["漢", "字"]);
    }

    #[test]
    fn test_offset_to_cell_and_back_round_trips_on_every_cluster_boundary() {
        let text = Text::raw("one 漢字 two\u{1F468}\u{200D}\u{1F469} e\u{301}nd words\n\nlast");
        for width in 1..12 {
            let layout = wrap(&text, width, WrapMode::Word);
            for (line, source) in text.lines.iter().map(Line::plain).enumerate() {
                let boundaries = clusters(&source).map(|c| c.offset).chain([source.len()]);
                for offset in boundaries {
                    let position = layout.position_of(&text, line, offset).unwrap();
                    let back = layout.offset_at(&text, position).unwrap();
                    assert_eq!(back, LineOffset { line, offset }, "width {width}");
                }
            }
        }
    }

    #[test]
    fn test_offset_at_a_wide_cluster_right_half_is_its_start() {
        let text = Text::raw("a漢b");
        let layout = wrap(&text, 9, WrapMode::Word);
        let offset = layout.offset_at(&text, RowCol { col: 2, row: 0 }).unwrap();
        assert_eq!(offset.offset, 1);
    }

    #[test]
    fn test_zero_width_yields_no_rows_and_does_not_loop() {
        let text = Text::raw("some text\nmore");
        for mode in [WrapMode::Character, WrapMode::None, WrapMode::Word] {
            assert_eq!(wrap(&text, 0, mode).row_count(), 0);
        }
    }

    #[test]
    fn test_no_wrap_keeps_one_row_per_line() {
        let text = Text::raw("a long line\nb");
        let layout = wrap(&text, 3, WrapMode::None);
        assert_eq!(layout.row_count(), 2);
        assert_eq!(layout.rows()[0].width, 3);
        assert_eq!(layout.line_rows(1), 1..2);
    }
}
