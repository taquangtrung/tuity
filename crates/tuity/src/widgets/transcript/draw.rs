//! Drawing a transcript: the rows in view, the marks of a search and a
//! selection over them, and the blocks committed to scrollback.

use crate::geometry::Rect;
use crate::style::{Role, Theme};
use crate::text::LineOffset;
use crate::text::width::width;

use super::selection::TextPosition;
use super::source::{Tail, TranscriptSource};
use super::{Transcript, VisibleRow};
use crate::ui::Frame;

// ========================================================================
// Transcript Implementations
// ========================================================================

impl Transcript {
    /// Draws the visible rows of `source` into `area`. On a screen with
    /// scrollback it first commits the leading final blocks there, then
    /// measures every block still shown, so [`Widget::measure`] is exact.
    pub(super) fn draw_source(
        &mut self,
        source: &impl TranscriptSource,
        frame: &mut Frame<'_>,
        area: Rect,
        theme: &Theme,
    ) {
        self.blocks.set_theme(theme);
        self.area = area;
        frame.focus().register(self.id, area);
        if frame.has_scrollback() {
            self.commit_finished(source, frame, area.width);
        }
        let source = &self.tail(source);
        self.fit(source, area.size());
        if frame.has_scrollback() {
            for index in 0..source.len() {
                self.measure_block(source, index);
            }
        }
        if let Some(target) = self.target.take() {
            self.settle(source, target, area.height);
        }
        self.layout(source, area.height);
        self.visible.clear();
        let Some((mut index, mut row)) = self.blocks.rows().find(self.scroll.offset()) else {
            return;
        };
        let mut y = area.y;
        while y < area.bottom() && index < source.len() {
            let rows = self.measure_block(source, index);
            while row < rows && y < area.bottom() {
                self.draw_row(
                    source,
                    frame,
                    Rect::new(area.x, y, area.width, 1),
                    index,
                    row,
                );
                y += 1;
                row += 1;
            }
            index += 1;
            row = 0;
        }
        self.scroll
            .set_extent(self.blocks.rows().total(), area.height);
    }

    /// Commits the leading final blocks of `source` not yet committed to
    /// `frame`'s scrollback, wrapped to `width`.
    fn commit_finished(
        &mut self,
        source: &impl TranscriptSource,
        frame: &mut Frame<'_>,
        width: u16,
    ) {
        while self.committed < source.len() && source.is_final(self.committed) {
            let index = self.committed;
            let block = self.blocks.build(source, index, width);
            frame.commit(block, source.gap(index));
            self.committed += 1;
        }
    }

    /// The blocks of `source` not committed to scrollback.
    pub(super) fn tail<'a, S: TranscriptSource>(&self, source: &'a S) -> Tail<'a, S> {
        Tail {
            source,
            start: self.committed,
        }
    }

    /// Draws visual row `row` of block `index` into the one-row `area`.
    fn draw_row(
        &mut self,
        source: &impl TranscriptSource,
        frame: &mut Frame<'_>,
        area: Rect,
        index: usize,
        row: usize,
    ) {
        let Some(block) = self.blocks.built(source.id(index)) else {
            return;
        };
        let layout_rows = block.layout.row_count();
        let visual = (row < layout_rows).then_some(row);
        self.visible.push(VisibleRow { index, row: visual });
        let Some(row) = visual else {
            return;
        };
        frame.draw_layout_row(area, block, row);
        let selection = self.selection().copied();
        if selection.is_none() && self.query.is_none() {
            return;
        }
        let layout_row = &block.layout.rows()[row];
        let line = layout_row.line;
        if self.blocks.is_fold_line(index, line) {
            return;
        }
        let plain = block.text.lines[line].plain();
        let mut marks = Vec::new();
        for range in self.query.iter().flat_map(|query| query.matches_in(&plain)) {
            let start = LineOffset {
                line,
                offset: range.start,
            };
            let is_current = self.found
                == Some(TextPosition {
                    index,
                    offset: start,
                });
            marks.push((range.clone(), Role::Accent));
            if is_current {
                marks.push((range, Role::Selection));
            }
        }
        let covered = selection.and_then(|selection| selection.covered(index, line, &plain));
        marks.extend(covered.map(|range| (range, Role::Selection)));
        for (range, role) in marks {
            let from = range.start.max(layout_row.range.start);
            let to = range.end.min(layout_row.range.end);
            if from >= to {
                continue;
            }
            let cells = |text: &str| u16::try_from(width(text)).unwrap_or(u16::MAX);
            let start_col = cells(&plain[layout_row.range.start..from]);
            let end_col = cells(&plain[layout_row.range.start..to]);
            let x = area.x.saturating_add(layout_row.prefix + start_col);
            frame.patch_style(
                Rect::new(x, area.y, end_col - start_col, 1),
                self.blocks.theme().style(role),
            );
        }
    }
}
