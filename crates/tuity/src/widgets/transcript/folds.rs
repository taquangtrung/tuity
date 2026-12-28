//! The folded blocks of a transcript: which ones the user opened, and the
//! line that says how much of a block is hidden.

use std::collections::HashSet;

use crate::style::{Role, Theme};
use crate::text::{BlockId, Line, Text};

// ========================================================================
// Constants
// ========================================================================

/// The fewest lines worth hiding: the fold line takes the room of one.
const MIN_HIDDEN: usize = 2;

/// What the fold line of a folded block starts with, before a count.
const FOLDED_MARK: &str = "▸";

/// The fold line of an unfolded block.
const UNFOLDED_LINE: &str = "▾ fewer lines";

// ========================================================================
// Data Structures
// ========================================================================

/// What a fold line stands for.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum FoldState {
    /// Lines of the block are hidden; a click shows them.
    Folded {
        /// How many.
        hidden: usize,
    },
    /// The block shows whole; a click folds it.
    Unfolded,
}

/// Which blocks are unfolded, and which have a fold line.
#[derive(Debug, Default)]
pub(super) struct Folds {
    /// The blocks whose last line, as last built, is the fold line.
    marked: HashSet<BlockId>,
    /// The blocks shown whole.
    unfolded: HashSet<BlockId>,
}

// ========================================================================
// FoldState Implementations
// ========================================================================

impl FoldState {
    /// The line drawn for it unless the source has one of its own.
    pub fn line(self, theme: &Theme) -> Line {
        let label = match self {
            Self::Folded { hidden } => format!("{FOLDED_MARK} {hidden} more lines"),
            Self::Unfolded => String::from(UNFOLDED_LINE),
        };
        Line::styled(label, theme.style(Role::Dim))
    }
}

// ========================================================================
// Folds Implementations
// ========================================================================

impl Folds {
    /// Whether block `id` has a fold line, as last built.
    pub(super) fn is_marked(&self, id: BlockId) -> bool {
        self.marked.contains(&id)
    }

    /// Whether block `id` is shown whole.
    pub(super) fn is_unfolded(&self, id: BlockId) -> bool {
        self.unfolded.contains(&id)
    }

    /// Shows block `id` whole, or folds it; returns whether that is new.
    pub(super) fn set_unfolded(&mut self, id: BlockId, unfolded: bool) -> bool {
        match unfolded {
            true => self.unfolded.insert(id),
            false => self.unfolded.remove(&id),
        }
    }

    /// Notes whether block `id` was built with a fold line.
    pub(super) fn mark(&mut self, id: BlockId, marked: bool) {
        match marked {
            true => self.marked.insert(id),
            false => self.marked.remove(&id),
        };
    }

    /// Forgets the blocks `keep` answers `false` for.
    pub(super) fn retain(&mut self, keep: impl Fn(BlockId) -> bool) {
        self.marked.retain(|id| keep(*id));
        self.unfolded.retain(|id| keep(*id));
    }

    /// Cuts `text` of block `id` to its first `shown` lines unless it is
    /// unfolded, and adds the line `fold_line` makes; returns whether it
    /// added one.
    pub(super) fn fold(
        &self,
        id: BlockId,
        text: &mut Text,
        shown: usize,
        fold_line: impl FnOnce(FoldState) -> Line,
    ) -> bool {
        let hidden = text.lines.len().saturating_sub(shown);
        if hidden < MIN_HIDDEN {
            return false;
        }
        let state = match self.is_unfolded(id) {
            true => FoldState::Unfolded,
            false => {
                text.lines.truncate(shown);
                FoldState::Folded { hidden }
            }
        };
        let mut line = fold_line(state);
        line.is_decoration = true;
        text.lines.push(line);
        true
    }
}
