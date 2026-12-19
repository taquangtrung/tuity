//! [`TranscriptSource`]: what an app lends a transcript for one call.

use tuirs_core::text::{BlockId, Text, Version};

use crate::app::Theme;

// ========================================================================
// Traits
// ========================================================================

/// The blocks a transcript shows, owned by the app and lent per call.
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

    /// Whether there are no blocks.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
