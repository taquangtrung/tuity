//! [`Table`]: a Markdown table, its columns fitted to the room it has.

use std::ops::Range;

use pulldown_cmark::Alignment;

use super::parts::{HEADING_ROLE, RULE, RULE_ROLE, spans_width, trim_end};
use crate::style::Theme;
use crate::text::width::width;
use crate::text::{Line, Span, Text, WrapMode, wrap};

// ========================================================================
// Constants
// ========================================================================

/// What separates two table cells in a row.
const CELL_SEPARATOR: &str = " │ ";

/// Where two cells' rules meet under a table's header.
const RULE_JOIN: &str = "─┼─";

// ========================================================================
// Data Structures
// ========================================================================

/// A table being read: its cells, kept until the end sizes the columns.
pub(super) struct Table {
    /// How each column's cells sit in it.
    alignments: Vec<Alignment>,
    /// The rows in the table's head.
    head_rows: usize,
    /// Each row's cells, each cell its spans.
    rows: Vec<Vec<Vec<Span>>>,
}

// ========================================================================
// Table Implementations
// ========================================================================

impl Table {
    /// An empty table whose columns sit as `alignments` say.
    pub(super) fn new(alignments: Vec<Alignment>) -> Self {
        Self {
            alignments,
            head_rows: 0,
            rows: Vec::new(),
        }
    }

    /// Starts a row.
    pub(super) fn start_row(&mut self) {
        self.rows.push(Vec::new());
    }

    /// Ends the head: the rows so far are its rows.
    pub(super) fn end_head(&mut self) {
        self.head_rows = self.rows.len();
    }

    /// Adds `cell` to the last row, on one line.
    pub(super) fn push_cell(&mut self, mut cell: Vec<Span>) {
        for span in &mut cell {
            span.content = span.content.replace('\n', " ").into();
        }
        if let Some(row) = self.rows.last_mut() {
            row.push(cell);
        }
    }

    /// The spans of each line the table takes in `room` columns. Columns
    /// are as wide as their widest cell where that fits, else the widest are
    /// narrowed and their cells wrapped.
    pub(super) fn lines(&self, room: usize, theme: &Theme) -> Vec<Vec<Span>> {
        let columns = self.rows.iter().map(Vec::len).max().unwrap_or(0);
        let natural: Vec<usize> = (0..columns)
            .map(|column| {
                let cells = self.rows.iter().filter_map(|row| row.get(column));
                cells.map(|cell| spans_width(cell)).max().unwrap_or(0)
            })
            .collect();
        let separators = width(CELL_SEPARATOR) * columns.saturating_sub(1);
        let widths = fit_columns(&natural, room.saturating_sub(separators));
        let mut lines = Vec::new();
        for (index, row) in self.rows.iter().enumerate() {
            let head = index < self.head_rows;
            let cells: Vec<Vec<Vec<Span>>> = row
                .iter()
                .zip(&widths)
                .map(|(cell, width)| wrap_cell(cell, *width))
                .collect();
            let height = cells.iter().map(Vec::len).max().unwrap_or(1);
            for line in 0..height {
                let pieces: Vec<&[Span]> = cells
                    .iter()
                    .map(|cell| cell.get(line).map_or(&[][..], Vec::as_slice))
                    .collect();
                lines.push(self.row_spans(&pieces, &widths, head, theme));
            }
            if head && index + 1 == self.head_rows {
                let parts: Vec<String> =
                    widths.iter().map(|w| RULE.to_string().repeat(*w)).collect();
                let rule = Span::styled(parts.join(RULE_JOIN), theme.style(RULE_ROLE));
                lines.push(vec![rule]);
            }
        }
        lines
    }

    /// The spans of one line of a row: each cell's piece padded to its
    /// column's width as its alignment asks, `head` cells in the heading
    /// style.
    fn row_spans(&self, row: &[&[Span]], widths: &[usize], head: bool, theme: &Theme) -> Vec<Span> {
        let rule = theme.style(RULE_ROLE);
        let heading = theme.style(HEADING_ROLE);
        let mut spans = Vec::new();
        for (column, column_width) in widths.iter().enumerate() {
            if column > 0 {
                spans.push(Span::styled(CELL_SEPARATOR, rule));
            }
            let cell = row.get(column).copied().unwrap_or_default();
            let slack = column_width.saturating_sub(spans_width(cell));
            let alignment = self.alignments.get(column).copied();
            let (before, after) = match alignment.unwrap_or(Alignment::None) {
                Alignment::None | Alignment::Left => (0, slack),
                Alignment::Center => (slack / 2, slack - slack / 2),
                Alignment::Right => (slack, 0),
            };
            if before > 0 {
                spans.push(Span::raw(" ".repeat(before)));
            }
            for span in cell {
                let mut span = span.clone();
                if head {
                    span.style = heading.patch(span.style);
                }
                spans.push(span);
            }
            if after > 0 {
                spans.push(Span::raw(" ".repeat(after)));
            }
        }
        spans
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The width of each column of a table whose cells need `natural`, together
/// at most `room`: the widest columns share what the narrower ones leave.
/// Each keeps one cell at least, however little room there is.
fn fit_columns(natural: &[usize], room: usize) -> Vec<usize> {
    let mut room = room.max(natural.len());
    if natural.iter().sum::<usize>() <= room {
        return natural.to_vec();
    }
    let mut order: Vec<usize> = (0..natural.len()).collect();
    order.sort_by_key(|column| natural[*column]);
    let mut widths = natural.to_vec();
    for (index, column) in order.iter().enumerate() {
        let share = room / (order.len() - index);
        widths[*column] = natural[*column].min(share);
        room -= widths[*column];
    }
    widths
}

/// The lines `cell` takes in a column of `width` cells.
fn wrap_cell(cell: &[Span], width: usize) -> Vec<Vec<Span>> {
    if spans_width(cell) <= width {
        return vec![cell.to_vec()];
    }
    let text = Text::from(Line::new(cell.to_vec()));
    let width = u16::try_from(width).unwrap_or(u16::MAX);
    wrap(&text, width, WrapMode::Word)
        .rows()
        .iter()
        .map(|row| {
            let mut spans = spans_in(cell, &row.range);
            trim_end(&mut spans);
            spans
        })
        .collect()
}

/// The part of `spans` within the bytes `range` of their text joined.
fn spans_in(spans: &[Span], range: &Range<usize>) -> Vec<Span> {
    let mut start = 0;
    let mut parts = Vec::new();
    for span in spans {
        let end = start + span.content.len();
        let (from, to) = (range.start.max(start), range.end.min(end));
        if from < to {
            let mut part = span.clone();
            part.content = span.content[from - start..to - start].to_owned().into();
            parts.push(part);
        }
        start = end;
    }
    parts
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_narrowed_columns_take_all_the_room() {
        assert_eq!(fit_columns(&[2, 30, 40], 20), [2, 9, 9]);
        assert_eq!(fit_columns(&[2, 30, 40], 21), [2, 9, 10]);
        assert_eq!(fit_columns(&[2, 3], 20), [2, 3]);
        assert_eq!(fit_columns(&[5, 5], 0), [1, 1]);
    }
}
