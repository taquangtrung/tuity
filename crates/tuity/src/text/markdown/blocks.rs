//! [`MarkdownBlocks`]: a Markdown source split into its top-level blocks,
//! read again as it grows only from where it may have changed.

use std::ops::Range;

use pulldown_cmark::{Event, Parser};

use super::EXTENSIONS;
use crate::text::Version;

// ========================================================================
// Constants
// ========================================================================

/// The blocks at the end of a growing source that more text may still
/// change: the last, and the one before it, which may take the last in.
const UNSETTLED_BLOCKS: usize = 2;

/// Where a block's start sits in its version, above its end; exact for
/// sources under 4 GiB.
const RANGE_START_SHIFT: u32 = 32;

/// What marks each line of a block quote.
pub(super) const QUOTE_MARK: char = '>';

// ========================================================================
// Data Structures
// ========================================================================

/// A Markdown source split into its top-level blocks: paragraphs, headings,
/// lists, quotes, code, tables, and rules. The blocks partition the source,
/// each running to where the next starts, so each can be rendered on its
/// own with [`render_markdown`](super::render_markdown) and shown as its own transcript block.
///
/// Update it as the source grows: each update reads again only from the
/// start of the second-to-last block. The last block may still grow, and
/// the one before it may still take the last one's first lines in, as a
/// table takes a row; a block with two after it can no longer change. A
/// link whose reference definition sits in another block stays unresolved.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MarkdownBlocks {
    /// The bytes of the source read so far.
    read: usize,
    /// The byte where each block starts, the first at 0.
    starts: Vec<usize>,
}

// ========================================================================
// MarkdownBlocks Implementations
// ========================================================================

impl MarkdownBlocks {
    /// No blocks, before any source is read.
    pub fn new() -> Self {
        Self::default()
    }

    /// Reads `source`, which extends the source last read by appending to
    /// it; a shorter source is read from its start. An edit inside text
    /// already read needs [`MarkdownBlocks::clear`] first.
    pub fn update(&mut self, source: &str) {
        if source.len() < self.read {
            self.clear();
        }
        let keep = self.settled();
        let from = self.starts.get(keep).copied().unwrap_or(0);
        self.starts.truncate(keep);
        let found = top_level_starts(&source[from..]);
        self.starts
            .extend(found.into_iter().map(|start| from + start));
        self.read = source.len();
    }

    /// Forgets the source read, so the next update reads from its start.
    pub fn clear(&mut self) {
        self.read = 0;
        self.starts.clear();
    }

    /// The number of blocks.
    pub fn len(&self) -> usize {
        self.starts.len()
    }

    /// Whether the source read has no blocks.
    pub fn is_empty(&self) -> bool {
        self.starts.is_empty()
    }

    /// The number of leading blocks more source can no longer change.
    pub fn settled(&self) -> usize {
        self.starts.len().saturating_sub(UNSETTLED_BLOCKS)
    }

    /// The bytes of `source` block `index` covers; `source` is the one
    /// last read.
    pub fn range(&self, index: usize) -> Range<usize> {
        let end = self.starts.get(index + 1).copied().unwrap_or(self.read);
        self.starts[index]..end
    }

    /// Whether `source`, the one last read, has a blank line between block
    /// `index` and the next; `None` for the last block.
    pub(crate) fn has_blank_after(&self, source: &str, index: usize) -> Option<bool> {
        let next = self.starts.get(index + 1)?;
        Some(follows_blank_line(source, *next))
    }

    /// A version for block `index` to give the transcript: it changes
    /// whenever the block's range does, which, as the source only grows,
    /// is whenever the block's text does.
    pub fn version(&self, index: usize) -> Version {
        let range = self.range(index);
        Version(((range.start as u64) << RANGE_START_SHIFT) ^ range.end as u64)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The byte where each top-level block of `source` starts, at the start of
/// its line; the first is 0 whenever there is a block.
fn top_level_starts(source: &str) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut depth = 0usize;
    for (event, range) in Parser::new_ext(source, EXTENSIONS).into_offset_iter() {
        let opens = match event {
            Event::Start(_) => {
                depth += 1;
                depth == 1
            }
            Event::End(_) => {
                depth = depth.saturating_sub(1);
                false
            }
            Event::Rule => depth == 0,
            Event::Text(_)
            | Event::Code(_)
            | Event::InlineMath(_)
            | Event::DisplayMath(_)
            | Event::Html(_)
            | Event::InlineHtml(_)
            | Event::FootnoteReference(_)
            | Event::SoftBreak
            | Event::HardBreak
            | Event::TaskListMarker(_) => false,
        };
        if opens {
            let start = if starts.is_empty() {
                0
            } else {
                line_start(source, range.start)
            };
            starts.push(start);
        }
    }
    starts
}

/// Whether the line above the one byte `offset` of `source` is on is blank,
/// quote markers aside; the first line has none above it.
pub(crate) fn follows_blank_line(source: &str, offset: usize) -> bool {
    let above = source[..line_start(source, offset)].strip_suffix('\n');
    above.is_some_and(|above| {
        let line = &above[line_start(above, above.len())..];
        line.chars().all(|c| c.is_whitespace() || c == QUOTE_MARK)
    })
}

/// The start of the line byte `offset` of `source` is on.
fn line_start(source: &str, offset: usize) -> usize {
    source[..offset]
        .rfind('\n')
        .map_or(0, |newline| newline + 1)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::style::Theme;
    use crate::text::{Line, render_markdown};

    /// The plain rows of `source` rendered at `width` in the dark theme.
    fn rows(source: &str, width: u16) -> Vec<String> {
        let text = render_markdown(source, width, &Theme::dark());
        text.lines.iter().map(Line::plain).collect()
    }

    /// The blocks `source` read at once.
    fn blocks_of(source: &str) -> Vec<&str> {
        let mut blocks = MarkdownBlocks::new();
        blocks.update(source);
        (0..blocks.len())
            .map(|index| &source[blocks.range(index)])
            .collect()
    }

    #[test]
    fn test_blocks_partition_the_source_at_top_level_block_starts() {
        let source = "# T\n\npara\nmore\n\n- a\n\n  b\n- c\n\n---\n```\nx\n\ny\n```\n";
        assert_eq!(
            blocks_of(source),
            [
                "# T\n\n",
                "para\nmore\n\n",
                "- a\n\n  b\n- c\n\n",
                "---\n",
                "```\nx\n\ny\n```\n"
            ]
        );
    }

    #[test]
    fn test_blocks_are_empty_for_blank_source_and_restart_when_it_shrinks() {
        assert!(blocks_of("  \n\n").is_empty());
        let mut blocks = MarkdownBlocks::new();
        blocks.update("one\n\ntwo");
        blocks.update("x");
        assert_eq!((blocks.len(), blocks.range(0)), (1, 0..1));
    }

    #[test]
    fn test_block_version_changes_when_a_same_length_block_takes_its_place() {
        let mut blocks = MarkdownBlocks::new();
        let first = "| a |\n|---|\n|";
        blocks.update(first);
        assert_eq!(&first[blocks.range(1)], "|");
        let before = blocks.version(1);
        let grown = format!("{first} 1 |\n\nx");
        blocks.update(&grown);
        assert_eq!(&grown[blocks.range(1)], "x");
        assert_ne!(blocks.version(1), before);
    }

    /// Well-formed top-level blocks a generated source is built from.
    const SNIPPETS: [&str; 10] = [
        "# Title *em*",
        "para with *em* and `code`\nand a second line",
        "- a\n- b\n  - c",
        "1. one\n2. two",
        "> quote\n> more",
        "```rust\nlet x = 1;\n\nlet y = 2;\n```",
        "---",
        "| a | b |\n|---|:-:|\n| 1 | 2 |",
        "    indented code",
        "- [x] task",
    ];

    /// A source of the snippets picked by `picks`, a blank line apart.
    fn source_of(picks: &[usize]) -> String {
        let parts: Vec<&str> = picks
            .iter()
            .map(|pick| SNIPPETS[pick % SNIPPETS.len()])
            .collect();
        parts.join("\n\n")
    }

    proptest! {
        #[test]
        fn test_blocks_read_in_chunks_match_blocks_read_at_once(
            picks in prop::collection::vec(any::<usize>(), 0..12),
            cuts in prop::collection::vec(any::<prop::sample::Index>(), 0..8),
        ) {
            let source = source_of(&picks);
            let mut ends: Vec<usize> = cuts.iter().map(|cut| cut.index(source.len() + 1)).collect();
            ends.sort_unstable();
            ends.push(source.len());
            let mut blocks = MarkdownBlocks::new();
            for end in ends {
                blocks.update(&source[..end]);
            }
            let mut fresh = MarkdownBlocks::new();
            fresh.update(&source);
            prop_assert_eq!(blocks, fresh);
        }

        #[test]
        fn test_blocks_read_in_chunks_match_for_any_text(
            source in "[-> *`#|:~\\[\\]()=a-z0-9 \n]{0,200}",
            cuts in prop::collection::vec(any::<prop::sample::Index>(), 0..8),
        ) {
            let mut ends: Vec<usize> = cuts.iter().map(|cut| cut.index(source.len() + 1)).collect();
            ends.sort_unstable();
            ends.push(source.len());
            let mut blocks = MarkdownBlocks::new();
            for end in ends {
                blocks.update(&source[..end]);
            }
            let mut fresh = MarkdownBlocks::new();
            fresh.update(&source);
            prop_assert_eq!(blocks, fresh);
        }

        #[test]
        fn test_blocks_rendered_apart_match_the_source_rendered_whole(
            picks in prop::collection::vec(any::<usize>(), 1..12),
            width in 8u16..60,
        ) {
            let source = source_of(&picks);
            let parts: Vec<Vec<String>> = blocks_of(&source)
                .into_iter()
                .map(|block| rows(block, width))
                .collect();
            prop_assert_eq!(parts.join(&String::new()), rows(&source, width));
        }
    }
}
