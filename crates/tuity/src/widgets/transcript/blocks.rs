//! [`KnownBlocks`]: the blocks a transcript has seen, by index: their ids,
//! their heights, estimated until built, and their wrapped text.

use std::borrow::Cow;
use std::collections::HashMap;
use std::mem;

use crate::style::Theme;
use crate::text::{BlockId, CachedBlock, LayoutCache, Text};

use super::folds::Folds;
use super::rows::RowIndex;
use super::selection::TextPosition;
use super::source::TranscriptSource;

// ========================================================================
// Constants
// ========================================================================

/// The rows a block never built is assumed to take before any block was.
const FIRST_ESTIMATE: usize = 1;

/// The known blocks each sync checks for replacement in turn, besides the
/// last and those held: a block replaced off screen is found, and its cached
/// layout dropped, within the transcript's length over this many frames, at
/// a constant cost per frame.
pub(super) const SWEEP_BLOCKS: usize = 8;

// ========================================================================
// Data Structures
// ========================================================================

/// The blocks of a source as last seen.
#[derive(Debug)]
pub(super) struct KnownBlocks {
    /// The wrapped blocks.
    cache: LayoutCache,
    /// Which blocks are folded.
    folds: Folds,
    /// Each block's id, by index.
    ids: Vec<BlockId>,
    /// The width each block's height was measured at, by index.
    measured: Vec<Option<u16>>,
    /// The sum and count of heights measured at this width, without their
    /// gaps, for estimates.
    measured_stats: (usize, usize),
    /// Each block's rows, gap included.
    rows: RowIndex,
    /// The block the next sync's sweep for replacements starts at.
    sweep: usize,
    /// The theme blocks were last built with.
    theme: Theme,
    /// The width blocks are wrapped to.
    width: u16,
}

/// Where blocks went when a source was read afresh.
#[derive(Debug)]
pub(super) struct MovedBlocks {
    /// Each remaining block's new index.
    indices: HashMap<BlockId, usize>,
    /// Each block's id before, by its old index.
    old_ids: Vec<BlockId>,
}

// ========================================================================
// KnownBlocks Implementations
// ========================================================================

impl KnownBlocks {
    // --------------------------------------------------------------------
    // Reading
    // --------------------------------------------------------------------

    /// No blocks, before a source is read.
    pub(super) fn new() -> Self {
        Self {
            cache: LayoutCache::new(),
            folds: Folds::default(),
            ids: Vec::new(),
            measured: Vec::new(),
            measured_stats: (0, 0),
            rows: RowIndex::default(),
            sweep: 0,
            theme: Theme::dark(),
            width: 0,
        }
    }

    /// Each block's rows, gap included.
    pub(super) fn rows(&self) -> &RowIndex {
        &self.rows
    }

    /// The theme blocks were last built with.
    pub(super) fn theme(&self) -> &Theme {
        &self.theme
    }

    /// The width blocks are wrapped to, 0 before the first draw.
    pub(super) fn width(&self) -> u16 {
        self.width
    }

    /// The id of block `index`.
    pub(super) fn id(&self, index: usize) -> Option<BlockId> {
        self.ids.get(index).copied()
    }

    /// The index of block `id`.
    pub(super) fn index_of(&self, id: BlockId) -> Option<usize> {
        self.ids.iter().position(|known| *known == id)
    }

    /// Block `id` as last built.
    pub(super) fn built(&self, id: BlockId) -> Option<&CachedBlock> {
        self.cache.get(id)
    }

    /// Block `index` as last built.
    pub(super) fn built_at(&self, index: usize) -> Option<&CachedBlock> {
        self.cache.get(self.id(index)?)
    }

    /// Block `index`'s text as last built, or built afresh. The cache is
    /// read by the source's id, so a block replaced off screen since the
    /// last sync is never read as the block it replaced.
    pub(super) fn drawn_text(&self, source: &impl TranscriptSource, index: usize) -> Text {
        let cached = (index < source.len())
            .then(|| self.cache.get(source.id(index)))
            .flatten();
        match cached {
            Some(block) => block.text.clone(),
            None => self.build_text(source, index),
        }
    }

    /// Block `index`'s text as the source has it now, where the text last
    /// built may be an older version's.
    pub(super) fn current_text(
        &self,
        source: &impl TranscriptSource,
        index: usize,
    ) -> Cow<'_, Text> {
        let (id, version) = (source.id(index), source.version(index));
        match self.cache.get_current(id, version, self.width) {
            Some(block) => Cow::Borrowed(&block.text),
            None => Cow::Owned(self.build_text(source, index)),
        }
    }

    /// Block `index`'s text as the source has it now, with what a fold hides
    /// and without the fold line.
    pub(super) fn whole_text(&self, source: &impl TranscriptSource, index: usize) -> Cow<'_, Text> {
        match source.fold_lines(index) {
            Some(_) => Cow::Owned(source.build(index, self.width, &self.theme)),
            None => self.current_text(source, index),
        }
    }

    /// Block `index`'s text built afresh, folded unless it was unfolded.
    fn build_text(&self, source: &impl TranscriptSource, index: usize) -> Text {
        let mut text = source.build(index, self.width, &self.theme);
        if let Some(shown) = source.fold_lines(index) {
            self.folds.fold(source.id(index), &mut text, shown, |fold| {
                source.fold_line(index, fold, &self.theme)
            });
        }
        text
    }

    /// Whether block `index` has a fold line, as last built.
    pub(super) fn has_fold_line(&self, index: usize) -> bool {
        self.id(index).is_some_and(|id| self.folds.is_marked(id))
    }

    /// Whether line `line` of block `index` is its fold line, as last built.
    pub(super) fn is_fold_line(&self, index: usize, line: usize) -> bool {
        self.has_fold_line(index)
            && self
                .built_at(index)
                .is_some_and(|block| line + 1 == block.text.lines.len())
    }

    /// Whether block `id` is shown whole though its source folds it.
    pub(super) fn is_unfolded(&self, id: BlockId) -> bool {
        self.folds.is_unfolded(id)
    }

    /// Shows block `id` whole from its next build on, or folds it; returns
    /// whether that is new.
    pub(super) fn set_unfolded(&mut self, id: BlockId, unfolded: bool) -> bool {
        let changed = self.folds.set_unfolded(id, unfolded);
        if changed {
            self.cache.retain(|known| known != id);
        }
        changed
    }

    /// Whether block `index` of `source` is no longer the block known
    /// there; an index past either end is not.
    pub(super) fn is_replaced(&self, source: &impl TranscriptSource, index: usize) -> bool {
        index < source.len() && self.id(index).is_some_and(|id| id != source.id(index))
    }

    /// The rows a block never built is assumed to take, without its gap.
    fn estimate(&self) -> usize {
        let (sum, count) = self.measured_stats;
        match count {
            0 => FIRST_ESTIMATE,
            count => (sum / count).max(1),
        }
    }

    // --------------------------------------------------------------------
    // Following the source
    // --------------------------------------------------------------------

    /// Adds the new blocks of `source` with an estimated height, unless a
    /// known block was removed or replaced: then it changes nothing and
    /// answers `false`, and [`KnownBlocks::resync`] is due. Only the last
    /// known block, those `held`, and a few more in turn are checked, so an
    /// idle frame stays O(1) in the transcript's length; any other block is
    /// checked when it is built or its turn in the sweep comes.
    pub(super) fn extend(
        &mut self,
        source: &impl TranscriptSource,
        held: impl Iterator<Item = usize>,
    ) -> bool {
        let len = source.len();
        let known = len.min(self.ids.len());
        let start = self.sweep;
        let swept = (0..SWEEP_BLOCKS.min(known)).map(|step| (start + step) % known);
        self.sweep = (start + SWEEP_BLOCKS).checked_rem(known).unwrap_or(0);
        let replaced = len < self.ids.len()
            || held
                .chain(known.checked_sub(1))
                .chain(swept)
                .any(|index| self.is_replaced(source, index));
        if replaced {
            return false;
        }
        for index in self.ids.len()..len {
            self.ids.push(source.id(index));
            self.measured.push(None);
            self.rows
                .push(self.estimate() + usize::from(source.gap(index)));
        }
        true
    }

    /// Rebuilds the known blocks from `source`, keeping the heights of
    /// blocks that remain, and drops the cache of blocks that went.
    pub(super) fn resync(&mut self, source: &impl TranscriptSource) -> MovedBlocks {
        let known: HashMap<BlockId, (usize, Option<u16>)> = self
            .ids
            .iter()
            .enumerate()
            .map(|(index, id)| (*id, (self.rows.get(index), self.measured[index])))
            .collect();
        let estimate = self.estimate();
        let old_ids = mem::take(&mut self.ids);
        self.ids = (0..source.len()).map(|index| source.id(index)).collect();
        let (heights, measured): (Vec<usize>, Vec<Option<u16>>) = self
            .ids
            .iter()
            .enumerate()
            .map(|(index, id)| {
                known
                    .get(id)
                    .copied()
                    .unwrap_or((estimate + usize::from(source.gap(index)), None))
            })
            .unzip();
        self.rows = RowIndex::from_values(heights);
        self.measured = measured;
        let indices: HashMap<BlockId, usize> = self
            .ids
            .iter()
            .enumerate()
            .map(|(index, id)| (*id, index))
            .collect();
        self.cache.retain(|id| indices.contains_key(&id));
        self.folds.retain(|id| indices.contains_key(&id));
        MovedBlocks { indices, old_ids }
    }

    // --------------------------------------------------------------------
    // Building
    // --------------------------------------------------------------------

    /// Builds blocks with `theme` from now on; a theme other than the last
    /// one drops every cached block, since each was built with the old one.
    pub(super) fn set_theme(&mut self, theme: &Theme) {
        if self.theme != *theme {
            self.cache.retain(|_| false);
            self.theme.clone_from(theme);
        }
    }

    /// Re-estimates every height for a new `width`, scaled from the old.
    pub(super) fn set_width(&mut self, width: u16) {
        let old = usize::from(self.width.max(1));
        let new = usize::from(width.max(1));
        let scaled = |rows: usize| (rows * old).div_ceil(new).max(1);
        let heights: Vec<usize> = (0..self.rows.len())
            .map(|index| scaled(self.rows.get(index)))
            .collect();
        // The old average stands in as one block's height until enough are
        // measured at the new width.
        if self.measured_stats.1 > 0 {
            self.measured_stats = (scaled(self.estimate()), 1);
        }
        self.rows = RowIndex::from_values(heights);
        self.measured
            .iter_mut()
            .for_each(|measured| *measured = None);
        self.width = width;
    }

    /// Builds block `index` with the theme and width set if its version or
    /// either changed, corrects its height, and returns its rows, gap
    /// included.
    pub(super) fn measure(&mut self, source: &impl TranscriptSource, index: usize) -> usize {
        let width = self.width;
        let content_rows = self.build(source, index, width).layout.row_count();
        let rows = content_rows + usize::from(source.gap(index));
        if self.measured[index] != Some(width) {
            self.measured[index] = Some(width);
            self.measured_stats.0 += content_rows;
            self.measured_stats.1 += 1;
        }
        self.rows.set(index, rows);
        rows
    }

    /// Block `index` of `source` wrapped to `width`, from the cache or
    /// built.
    pub(super) fn build(
        &mut self,
        source: &impl TranscriptSource,
        index: usize,
        width: u16,
    ) -> &CachedBlock {
        let (id, theme, folds) = (source.id(index), &self.theme, &mut self.folds);
        self.cache
            .get_or_build(id, source.version(index), width, |width| {
                let mut text = source.build(index, width, theme);
                let marked = source.fold_lines(index).is_some_and(|shown| {
                    folds.fold(id, &mut text, shown, |fold| {
                        source.fold_line(index, fold, theme)
                    })
                });
                folds.mark(id, marked);
                text
            })
    }
}

// ========================================================================
// MovedBlocks Implementations
// ========================================================================

impl MovedBlocks {
    /// Where `position` is now, or `None` when its block went.
    pub(super) fn follow(&self, position: TextPosition) -> Option<TextPosition> {
        let id = self.old_ids.get(position.index)?;
        let index = *self.indices.get(id)?;
        Some(TextPosition { index, ..position })
    }
}
