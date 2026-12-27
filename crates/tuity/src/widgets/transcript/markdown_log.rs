//! [`MarkdownLog`]: streamed Markdown replies, ready to lend a transcript,
//! each top-level block of each reply shown as its own transcript block.

#[cfg(feature = "syntax-core")]
use std::sync::Arc;

use crate::style::Theme;
#[cfg(feature = "syntax-core")]
use crate::text::SyntaxHighlighter;
use crate::text::{BlockId, MarkdownBlocks, MarkdownOptions, Text, Version, render_markdown_with};

use super::source::TranscriptSource;

// ========================================================================
// Constants
// ========================================================================

/// The bits of a block id that hold the block's index in its reply.
const BLOCK_BITS: u32 = 32;

/// The blank rows after a block, as between blocks of one render.
const BLOCK_GAP: u16 = 1;

// ========================================================================
// Data Structures
// ========================================================================

/// Markdown replies, the last one possibly still streaming, as a
/// [`TranscriptSource`]: each top-level block of a reply (a paragraph, a
/// list, a code block) is one transcript block, so a streamed piece
/// rebuilds only the blocks it may change, and finding a block takes
/// O(log replies), however long the log.
#[derive(Clone, Debug, Default)]
pub struct MarkdownLog {
    /// How each block is rendered.
    options: MarkdownOptions,
    /// The replies, oldest first.
    replies: Vec<Reply>,
    /// Whether the last reply may still grow.
    streaming: bool,
}

/// One reply and its top-level blocks.
#[derive(Clone, Debug, Default)]
struct Reply {
    /// The reply's blocks, updated as it grows.
    blocks: MarkdownBlocks,
    /// The transcript index of the reply's first block.
    first: usize,
    /// The Markdown received so far.
    text: String,
}

// ========================================================================
// MarkdownLog Implementations
// ========================================================================

impl MarkdownLog {
    /// An empty log.
    pub fn new() -> Self {
        Self::default()
    }

    /// This log with every reply rendered as `options` ask.
    #[must_use]
    pub fn with_options(mut self, options: MarkdownOptions) -> Self {
        self.options = options;
        self
    }

    /// This log with code blocks highlighted by `highlighter`, shared since
    /// one holds every grammar.
    #[cfg(feature = "syntax-core")]
    #[must_use]
    pub fn with_highlighter(mut self, highlighter: Arc<SyntaxHighlighter>) -> Self {
        self.options.highlighter = Some(highlighter);
        self
    }

    /// This log with code blocks framed, as
    /// [`MarkdownOptions::framed_code`] describes.
    #[must_use]
    pub fn with_framed_code(mut self) -> Self {
        self.options.framed_code = true;
        self
    }

    /// This log with the line breaks in paragraphs kept, as
    /// [`MarkdownOptions::keeps_line_breaks`] describes.
    #[must_use]
    pub fn with_line_breaks(mut self) -> Self {
        self.options.keeps_line_breaks = true;
        self
    }

    /// Starts a new, empty reply, which [`MarkdownLog::append`] then grows;
    /// the reply before it is complete.
    pub fn push_reply(&mut self) {
        let first = self.len();
        self.replies.push(Reply {
            first,
            ..Reply::default()
        });
        self.streaming = true;
    }

    /// Adds `piece` to the end of the last reply, starting one if there is
    /// none.
    pub fn append(&mut self, piece: &str) {
        if self.replies.is_empty() {
            self.push_reply();
        }
        if let Some(reply) = self.replies.last_mut() {
            reply.text.push_str(piece);
            reply.blocks.update(&reply.text);
        }
    }

    /// Marks the last reply complete, so all its blocks are final.
    pub fn finish(&mut self) {
        self.streaming = false;
    }

    /// The number of replies.
    pub fn reply_count(&self) -> usize {
        self.replies.len()
    }

    /// The Markdown of reply `index`.
    pub fn reply(&self, index: usize) -> &str {
        &self.replies[index].text
    }

    /// The reply transcript block `index` belongs to, as for a click.
    pub fn reply_of(&self, index: usize) -> usize {
        self.locate(index).0
    }

    /// The reply transcript block `index` belongs to, and its index there.
    fn locate(&self, index: usize) -> (usize, usize) {
        let reply = self.replies.partition_point(|reply| reply.first <= index);
        let reply = reply.checked_sub(1).expect("a block index within the log");
        (reply, index - self.replies[reply].first)
    }

    /// The Markdown transcript block `index` shows.
    fn markdown(&self, index: usize) -> &str {
        let (reply, block) = self.locate(index);
        let reply = &self.replies[reply];
        &reply.text[reply.blocks.range(block)]
    }
}

impl TranscriptSource for MarkdownLog {
    fn len(&self) -> usize {
        self.replies
            .last()
            .map_or(0, |reply| reply.first + reply.blocks.len())
    }

    fn id(&self, index: usize) -> BlockId {
        let (reply, block) = self.locate(index);
        BlockId(((reply as u64) << BLOCK_BITS) | block as u64)
    }

    fn version(&self, index: usize) -> Version {
        let (reply, block) = self.locate(index);
        self.replies[reply].blocks.version(block)
    }

    fn build(&self, index: usize, width: u16, theme: &Theme) -> Text {
        render_markdown_with(self.markdown(index), width, theme, &self.options)
    }

    fn gap(&self, index: usize) -> u16 {
        let (reply, block) = self.locate(index);
        let reply = &self.replies[reply];
        let is_joined = self.options.keeps_source_spacing
            && reply.blocks.has_blank_after(&reply.text, block) == Some(false);
        match is_joined {
            true => 0,
            false => BLOCK_GAP,
        }
    }

    fn is_final(&self, index: usize) -> bool {
        let (reply, block) = self.locate(index);
        let last = reply + 1 == self.replies.len();
        !last || !self.streaming || block < self.replies[reply].blocks.settled()
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// The plain text of every transcript block of `log`, in order.
    fn blocks(log: &MarkdownLog) -> Vec<String> {
        let theme = Theme::dark();
        (0..log.len())
            .map(|index| log.build(index, 80, &theme).plain())
            .collect()
    }

    #[test]
    fn test_blocks_of_every_reply_are_found_in_order_past_empty_replies() {
        let mut log = MarkdownLog::new();
        log.append("# One\n\nfirst");
        log.push_reply();
        log.push_reply();
        log.append("second\n\n- a\n- b");
        assert_eq!(blocks(&log), ["# One", "first", "second", "• a\n• b"]);
        assert_eq!(
            (0..log.len())
                .map(|index| log.reply_of(index))
                .collect::<Vec<_>>(),
            [0, 0, 2, 2]
        );
    }

    #[test]
    fn test_ids_are_unique_and_stay_put_as_the_last_reply_grows() {
        let mut log = MarkdownLog::new();
        log.append("a\n\nb");
        log.push_reply();
        log.append("c");
        let before: Vec<BlockId> = (0..log.len()).map(|index| log.id(index)).collect();
        log.append("\n\nd\n\ne");
        let after: Vec<BlockId> = (0..log.len()).map(|index| log.id(index)).collect();
        assert_eq!(after[..before.len()], before);
        let mut unique = after.clone();
        unique.dedup();
        assert_eq!(unique.len(), after.len());
    }

    #[test]
    fn test_source_spacing_joins_blocks_the_source_does_but_never_replies() {
        let options = MarkdownOptions::default().with_source_spacing();
        let mut log = MarkdownLog::new().with_options(options);
        log.append("Run:\n```\nmake\n```\n\nthen");
        log.push_reply();
        log.append("next");
        let gaps: Vec<u16> = (0..log.len()).map(|index| log.gap(index)).collect();
        assert_eq!(gaps, [0, 1, 1, 1]);
    }

    #[test]
    fn test_only_settled_blocks_of_a_streaming_reply_are_final() {
        let mut log = MarkdownLog::new();
        log.append("old");
        log.push_reply();
        log.append("a\n\nb\n\nc");
        let finals: Vec<bool> = (0..log.len()).map(|index| log.is_final(index)).collect();
        assert_eq!(finals, [true, true, false, false]);
        log.finish();
        assert!((0..log.len()).all(|index| log.is_final(index)));
    }

    #[test]
    fn test_version_changes_only_for_blocks_a_piece_changes() {
        let mut log = MarkdownLog::new();
        log.append("a\n\nb\n\nc");
        let before: Vec<Version> = (0..log.len()).map(|index| log.version(index)).collect();
        log.append("d");
        let after: Vec<Version> = (0..log.len()).map(|index| log.version(index)).collect();
        assert_eq!(after[..2], before[..2]);
        assert_ne!(after[2], before[2]);
    }
}
