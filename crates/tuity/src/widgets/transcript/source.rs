//! [`TranscriptSource`]: what an app lends a transcript for one call.

use crate::style::Theme;
use crate::text::{BlockId, Line, Text, Version};

use super::folds::FoldState;

// ========================================================================
// Data Structures
// ========================================================================

/// The blocks of a source from `start` on: what a transcript still shows
/// after committing the blocks before `start` to scrollback.
#[derive(Debug)]
pub(super) struct Tail<'a, S> {
    /// The whole source.
    pub(super) source: &'a S,
    /// The first block shown.
    pub(super) start: usize,
}

// ========================================================================
// Traits
// ========================================================================

/// The blocks a transcript shows, owned by the app and lent per call.
///
/// A source that wraps another must pass on every method, those with a
/// default too: one left out compiles, and answers the default instead.
pub trait TranscriptSource {
    /// The number of blocks.
    fn len(&self) -> usize;

    /// The stable id of block `index`.
    fn id(&self, index: usize) -> BlockId;

    /// The content version of block `index`: bump it whenever it changes.
    fn version(&self, index: usize) -> Version;

    /// Builds block `index`'s text for `width`; called only when the
    /// block's version or the width changed since it was last built.
    fn build(&self, index: usize, width: u16, theme: &Theme) -> Text;

    /// The blank rows after block `index`.
    fn gap(&self, _index: usize) -> u16 {
        0
    }

    /// Whether block `index` will not change again. On a screen with
    /// scrollback the transcript commits its leading final blocks there,
    /// once, and stops drawing them; they must then stay at the front of
    /// the source. Ignored on a fullscreen screen.
    fn is_final(&self, _index: usize) -> bool {
        false
    }

    /// The lines block `index` shows while folded, or `None` for one never
    /// folded. The block starts folded, under a line saying how many more it
    /// has, which a click unfolds; a block with only one more shows whole.
    fn fold_lines(&self, _index: usize) -> Option<usize> {
        None
    }

    /// The line under block `index` that a click folds or unfolds it by,
    /// never copied. One of its own can start behind the block's gutter or
    /// name a key.
    fn fold_line(&self, _index: usize, fold: FoldState, theme: &Theme) -> Line {
        fold.line(theme)
    }

    /// Whether there are no blocks.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

// ========================================================================
// Tail Implementations
// ========================================================================

impl<S: TranscriptSource> TranscriptSource for Tail<'_, S> {
    fn len(&self) -> usize {
        self.source.len().saturating_sub(self.start)
    }

    fn id(&self, index: usize) -> BlockId {
        self.source.id(self.start + index)
    }

    fn version(&self, index: usize) -> Version {
        self.source.version(self.start + index)
    }

    fn build(&self, index: usize, width: u16, theme: &Theme) -> Text {
        self.source.build(self.start + index, width, theme)
    }

    fn gap(&self, index: usize) -> u16 {
        self.source.gap(self.start + index)
    }

    fn is_final(&self, index: usize) -> bool {
        self.source.is_final(self.start + index)
    }

    fn fold_lines(&self, index: usize) -> Option<usize> {
        self.source.fold_lines(self.start + index)
    }

    fn fold_line(&self, index: usize, fold: FoldState, theme: &Theme) -> Line {
        self.source.fold_line(self.start + index, fold, theme)
    }
}
