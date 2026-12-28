//! Laying a transcript out: which blocks are built, how tall they are, and
//! where the view scrolls to.

use crate::geometry::Size;

use super::source::TranscriptSource;
use super::{Target, Transcript};

// ========================================================================
// Constants
// ========================================================================

/// The passes the layout makes at most to settle corrected heights.
const MAX_LAYOUT_PASSES: usize = 3;

// ========================================================================
// Transcript Implementations
// ========================================================================

impl Transcript {
    /// Brings the known blocks in line with `source`, checking those the
    /// selection and a press in progress hold.
    fn sync(&mut self, source: &impl TranscriptSource) {
        if !self.blocks.extend(source, self.selection.held_blocks()) {
            self.resync(source);
        }
    }

    /// Reads the blocks of `source` afresh. The match the search is at, the
    /// selection, and a press in progress follow their blocks to their new
    /// indices, and go only when a block they hold went.
    pub(super) fn resync(&mut self, source: &impl TranscriptSource) {
        let moved = self.blocks.resync(source);
        self.found = self.found.and_then(|found| moved.follow(found));
        self.selection.follow(&moved);
    }

    /// Builds and measures block `index`, and returns its rows. A block
    /// found replaced in place resyncs the known blocks first, so hit tests
    /// and selections never resolve against the block it replaced.
    pub(super) fn measure_block(&mut self, source: &impl TranscriptSource, index: usize) -> usize {
        if self.blocks.is_replaced(source, index) {
            self.resync(source);
        }
        self.blocks.measure(source, index)
    }

    /// Brings the known blocks in line with `source` at `viewport`'s width;
    /// a new width re-estimates every height and keeps the top block in view.
    pub(super) fn fit(&mut self, source: &impl TranscriptSource, viewport: Size) {
        if viewport.width != self.blocks.width() {
            let anchor = self.blocks.rows().find(self.scroll.offset());
            self.blocks.set_width(viewport.width);
            self.sync(source);
            if let Some((index, _)) = anchor.filter(|_| !self.scroll.is_stuck_to_bottom()) {
                let offset = self.blocks.rows().prefix(index);
                self.scroll
                    .relayout(self.blocks.rows().total(), viewport.height, |_| offset);
            }
        }
        self.sync(source);
    }

    /// Lays the viewport out: builds the blocks that will show and sets the
    /// scroll offset, keeping the top block in view when not at the bottom.
    pub(super) fn layout(&mut self, source: &impl TranscriptSource, viewport: u16) {
        let anchor = match self.scroll.is_stuck_to_bottom() {
            true => None,
            false => self.blocks.rows().find(self.scroll.offset()),
        };
        let len = source.len();
        for _ in 0..MAX_LAYOUT_PASSES {
            let before = self.blocks.rows().total();
            match anchor {
                None => {
                    let mut filled = 0;
                    let mut index = len;
                    while index > 0 && filled < usize::from(viewport) {
                        index -= 1;
                        filled += self.measure_block(source, index);
                    }
                    self.scroll.set_extent(self.blocks.rows().total(), viewport);
                }
                Some((index, row)) => {
                    let rows = self.measure_block(source, index);
                    let offset = self.blocks.rows().prefix(index) + row.min(rows.saturating_sub(1));
                    self.scroll.set_extent(self.blocks.rows().total(), viewport);
                    self.scroll.scroll_to(offset);
                }
            }
            if self.blocks.rows().total() == before {
                break;
            }
        }
    }

    /// Scrolls a view of `viewport` rows to `target`, building the blocks
    /// around it so no estimate skews where it lands.
    pub(super) fn settle(&mut self, source: &impl TranscriptSource, target: Target, viewport: u16) {
        self.resync(source);
        let (id, offset) = match target {
            Target::Block(id) | Target::Reveal(id) => (id, None),
            Target::Match(hit) => (hit.block, Some(hit.offset)),
        };
        let Some(index) = self.blocks.index_of(id) else {
            return;
        };
        self.layout(source, viewport);
        let top = self.blocks.rows().find(self.scroll.offset());
        let height = usize::from(viewport);
        self.measure_block(source, index);
        self.measure_run(source, index + 1..source.len(), height);
        self.measure_run(source, (0..index).rev(), height);
        let row_in_block = offset
            .and_then(|at| {
                let block = self.blocks.built(id)?;
                block.layout.position_of(&block.text, at.line, at.offset)
            })
            .map_or(0, |position| position.row);
        let row = self.blocks.rows().prefix(index) + row_in_block;
        let shown = top.map_or(0, |(index, row)| self.blocks.rows().prefix(index) + row);
        let clear = height.saturating_sub(usize::from(self.covered)).max(1);
        let offset = match target {
            Target::Block(_) => row,
            Target::Match(_) if (shown..shown + clear).contains(&row) => shown,
            Target::Match(_) => row.saturating_sub(clear / 2),
            Target::Reveal(_) => {
                let rows = self
                    .blocks
                    .built(id)
                    .map_or(0, |block| block.layout.row_count());
                // The least that shows its end, but never past its start.
                let with_end = (row + rows).saturating_sub(clear).min(row);
                shown.clamp(with_end, row)
            }
        };
        self.scroll.set_extent(self.blocks.rows().total(), viewport);
        self.scroll.scroll_to(offset);
    }

    /// Builds the blocks of `indices` in turn until they fill `rows` rows.
    fn measure_run(
        &mut self,
        source: &impl TranscriptSource,
        indices: impl Iterator<Item = usize>,
        rows: usize,
    ) {
        let mut filled = 0;
        for index in indices {
            if filled >= rows {
                return;
            }
            filled += self.measure_block(source, index);
        }
    }
}
