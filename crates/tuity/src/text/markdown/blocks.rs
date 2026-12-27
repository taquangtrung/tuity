//! [`MarkdownBlocks`]: a Markdown source split into its top-level blocks,
//! read again as it grows only from where it may have changed.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;

use pulldown_cmark::{BrokenLink, CowStr, Event, LinkType, Parser, Tag};

use super::EXTENSIONS;
use super::options::MarkdownOptions;
use super::render::render_block;
use super::tex_marks::JoinedMath;
use crate::style::Theme;
use crate::text::{Text, Version};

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
/// each running to where the next starts, so each can be rendered on its own
/// with [`MarkdownBlocks::render`] and shown as its own transcript block.
///
/// Update it as the source grows: each update reads again only from the
/// start of the second-to-last block. The last block may still grow, and
/// the one before it may still take the last one's first lines in, as a
/// table takes a row; the text of a block with two after it can no longer
/// change. A link such as `[docs][1]` finds its address in any block, and
/// the version of its block changes when the address arrives.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MarkdownBlocks {
    /// The addresses the source defines, in order.
    definitions: Vec<Definition>,
    /// The byte display math starts at that has no end yet, which may still
    /// make one block of those after it.
    open_math: Option<usize>,
    /// The bytes of the source read so far.
    read: usize,
    /// The links that take their address from a definition, in order.
    references: Vec<Reference>,
    /// The byte where each block starts, the first at 0.
    starts: Vec<usize>,
}

/// The address a source defines for a label, as `[1]: https://a.example`.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Definition {
    /// The label, normalized.
    label: String,
    /// The byte it starts at.
    start: usize,
    /// The address.
    target: String,
}

/// A link that names a label for its address, defined or not.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Reference {
    /// Whether it is written as a link, as `[docs][1]` or `[docs][]`, where
    /// `[docs]` alone may just be brackets.
    is_explicit: bool,
    /// The label, normalized.
    label: String,
    /// The byte it starts at.
    start: usize,
}

/// What a source holds: where its blocks start, and its links by label.
struct Outline {
    /// The addresses it defines, in order.
    definitions: Vec<Definition>,
    /// The byte display math starts at that has no end yet.
    open_math: Option<usize>,
    /// The links that name a label, in order.
    references: Vec<Reference>,
    /// The byte where each top-level block starts, the first at 0.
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
        let keep = self.kept();
        let from = self.starts.get(keep).copied().unwrap_or(0);
        self.starts.truncate(keep);
        self.definitions.retain(|known| known.start < from);
        self.references.retain(|known| known.start < from);
        let found = Outline::read(&source[from..], from);
        for definition in found.definitions {
            if self.defined(&definition.label).is_none() {
                self.definitions.push(definition);
            }
        }
        self.references.extend(found.references);
        self.starts.extend(found.starts);
        self.open_math = found.open_math;
        self.read = source.len();
    }

    /// Forgets the source read, so the next update reads from its start.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The number of blocks.
    pub fn len(&self) -> usize {
        self.starts.len()
    }

    /// Whether the source read has no blocks.
    pub fn is_empty(&self) -> bool {
        self.starts.is_empty()
    }

    /// The number of leading blocks more source can no longer change. A
    /// block with a link such as `[docs][1]` waits for its address, and those
    /// after it wait with it; plain brackets, as `[docs]`, wait for none.
    pub fn settled(&self) -> usize {
        let kept = self.kept();
        let mut waiting = self
            .references
            .iter()
            .filter(|reference| reference.is_explicit && self.defined(&reference.label).is_none());
        waiting
            .next()
            .map_or(kept, |reference| kept.min(self.block_at(reference.start)))
    }

    /// The number of leading blocks whose text more source can no longer
    /// change.
    fn kept(&self) -> usize {
        let kept = self.starts.len().saturating_sub(UNSETTLED_BLOCKS);
        self.open_math
            .map_or(kept, |start| kept.min(self.block_at(start)))
    }

    /// The block byte `offset` of the source is in.
    fn block_at(&self, offset: usize) -> usize {
        let after = self.starts.partition_point(|start| *start <= offset);
        after.saturating_sub(1)
    }

    /// Block `index` of `source`, the one last read, rendered as
    /// [`render_markdown_with`](super::render_markdown_with) does, its links
    /// taking their addresses from every block.
    pub fn render(
        &self,
        source: &str,
        index: usize,
        width: u16,
        theme: &Theme,
        options: &MarkdownOptions,
    ) -> Text {
        render_block(&source[self.range(index)], width, theme, options, self)
    }

    /// The address of `label`, as a link names it, if the source defines it.
    pub(super) fn target(&self, label: &str) -> Option<&str> {
        match self.definitions.is_empty() {
            true => None,
            false => self.defined(&normalized(label)),
        }
    }

    /// The address of `label`, normalized: that of its first definition.
    fn defined(&self, label: &str) -> Option<&str> {
        let mut known = self.definitions.iter();
        known
            .find(|known| known.label == label)
            .map(|known| known.target.as_str())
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
    /// is whenever the block's text does, and when an address one of its
    /// links names arrives.
    pub fn version(&self, index: usize) -> Version {
        let range = self.range(index);
        let version = ((range.start as u64) << RANGE_START_SHIFT) ^ range.end as u64;
        if self.definitions.is_empty() {
            return Version(version);
        }
        let first = self
            .references
            .partition_point(|known| known.start < range.start);
        let links = self.references[first..].iter();
        let mut hasher = DefaultHasher::new();
        let mut is_linked = false;
        for link in links.take_while(|link| link.start < range.end) {
            if let Some(target) = self.defined(&link.label) {
                (&link.label, target).hash(&mut hasher);
                is_linked = true;
            }
        }
        match is_linked {
            true => Version(version ^ hasher.finish()),
            false => Version(version),
        }
    }
}

// ========================================================================
// Outline Implementations
// ========================================================================

impl Outline {
    /// The outline of `source`, which starts at byte `offset` of a longer
    /// one, where its places are counted from.
    fn read(source: &str, offset: usize) -> Self {
        let JoinedMath { open, source } = JoinedMath::new(source);
        let source = source.as_ref();
        let mut undefined = Vec::new();
        let note = |link: BrokenLink<'_>| -> Option<(CowStr<'_>, CowStr<'_>)> {
            let start = offset + link.span.start;
            undefined.extend(Reference::new(link.link_type, &link.reference, start));
            None
        };
        let parser = Parser::new_with_broken_link_callback(source, EXTENSIONS, Some(note));
        let defined = parser.reference_definitions().iter();
        let mut definitions: Vec<Definition> = defined
            .map(|(label, definition)| Definition {
                label: normalized(label),
                start: offset + definition.span.start,
                target: definition.dest.to_string(),
            })
            .collect();
        definitions.sort_by_key(|definition| definition.start);
        let (starts, mut references) = read_events(source, offset, parser.into_offset_iter());
        references.append(&mut undefined);
        references.sort_by_key(|reference| reference.start);
        Self {
            definitions,
            open_math: open.map(|start| offset + start),
            references,
            starts,
        }
    }
}

// ========================================================================
// Reference Implementations
// ========================================================================

impl Reference {
    /// The link of `kind` naming `label` at byte `start`, or `None` for a
    /// link that holds its own address.
    fn new(kind: LinkType, label: &str, start: usize) -> Option<Self> {
        let is_explicit = match kind {
            LinkType::Reference
            | LinkType::ReferenceUnknown
            | LinkType::Collapsed
            | LinkType::CollapsedUnknown => true,
            LinkType::Shortcut | LinkType::ShortcutUnknown => false,
            LinkType::Autolink | LinkType::Email | LinkType::Inline | LinkType::WikiLink { .. } => {
                return None;
            }
        };
        Some(Self {
            is_explicit,
            label: normalized(label),
            start,
        })
    }
}

// ========================================================================
// Functions
// ========================================================================

/// `label` as two that are the same are written: in one case, its blanks one
/// space each.
fn normalized(label: &str) -> String {
    let words: Vec<&str> = label.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

/// The byte where each top-level block of `source` starts, at the start of
/// its line, the first at 0 whenever there is a block, and the links that
/// take a definition of its own, from its `events`; both counted from
/// `offset`.
fn read_events<'a>(
    source: &str,
    offset: usize,
    events: impl Iterator<Item = (Event<'a>, Range<usize>)>,
) -> (Vec<usize>, Vec<Reference>) {
    let mut starts = Vec::new();
    let mut references = Vec::new();
    let mut depth = 0usize;
    for (event, range) in events {
        let opens = match event {
            Event::Start(tag) => {
                if let Tag::Link { link_type, id, .. } | Tag::Image { link_type, id, .. } = tag {
                    references.extend(Reference::new(link_type, &id, offset + range.start));
                }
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
            starts.push(offset + start);
        }
    }
    (starts, references)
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
    use crate::text::{Line, render_markdown_with};

    /// The plain rows of `text`, each with the addresses it links to.
    fn rows(text: &Text) -> Vec<String> {
        let row = |line: &Line| {
            let links = line.spans.iter().filter_map(|span| span.link.as_deref());
            links.fold(line.plain(), |row, link| row + " -> " + link)
        };
        text.lines.iter().map(row).collect()
    }

    /// The rows of each block of `source`, read up to each of `ends` in turn.
    fn rows_apart(source: &str, ends: &[usize], width: u16) -> Vec<Vec<String>> {
        let mut blocks = MarkdownBlocks::new();
        for end in ends {
            blocks.update(&source[..*end]);
        }
        let options = MarkdownOptions::default().with_math();
        let render = |index| blocks.render(source, index, width, &Theme::dark(), &options);
        (0..blocks.len())
            .map(|index| rows(&render(index)))
            .collect()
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

    #[test]
    fn test_link_takes_an_address_that_arrives_later_and_waits_for_it() {
        let mut blocks = MarkdownBlocks::new();
        let mut source = String::from("see [docs][Site  A], a[0]\n\nb\n\nc\n\nd");
        blocks.update(&source);
        assert_eq!(blocks.settled(), 0, "the first block waits");
        let before: Vec<Version> = (0..4).map(|index| blocks.version(index)).collect();
        source.push_str("\n\n[site a]: https://a.example\n\ne");
        blocks.update(&source);
        assert_eq!(blocks.settled(), 3, "brackets alone wait for nothing");
        let after: Vec<Version> = (0..4).map(|index| blocks.version(index)).collect();
        assert_ne!(after[0], before[0]);
        assert_eq!(after[1..3], before[1..3], "only the block with the link");
        let options = MarkdownOptions::default();
        let text = blocks.render(&source, 0, 40, &Theme::dark(), &options);
        assert_eq!(rows(&text), ["see docs, a[0] -> https://a.example"]);
    }

    /// Well-formed top-level blocks a generated source is built from.
    const SNIPPETS: [&str; 15] = [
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
        "see [docs][1], ![a *b*][] and [Site]",
        "[1]: https://a.example\n[A *b*]: https://b.example",
        "[site]: https://c.example 'title'",
        "so\n$$\na\n- b\n# c\n+ d\n1. e\n$$\nthen",
        "$$\n- unclosed\n# math\n---\nx",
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
            for end in &ends {
                blocks.update(&source[..*end]);
            }
            let mut fresh = MarkdownBlocks::new();
            fresh.update(&source);
            prop_assert_eq!(&blocks.starts, &fresh.starts);
            prop_assert_eq!(&blocks.definitions, &fresh.definitions);
            prop_assert_eq!(
                rows_apart(&source, &ends, 40),
                rows_apart(&source, &[source.len()], 40)
            );
        }

        #[test]
        fn test_blocks_read_in_chunks_match_for_any_text(
            source in r"([-> *`#|:~\[\]()=a-z0-9 \n]|\n\$\$|\n\\\[|\\\]){0,200}",
            cuts in prop::collection::vec(any::<prop::sample::Index>(), 0..8),
        ) {
            let mut ends: Vec<usize> = cuts.iter().map(|cut| cut.index(source.len() + 1)).collect();
            ends.sort_unstable();
            ends.push(source.len());
            let mut blocks = MarkdownBlocks::new();
            for end in &ends {
                blocks.update(&source[..*end]);
            }
            let mut fresh = MarkdownBlocks::new();
            fresh.update(&source);
            prop_assert_eq!(&blocks.starts, &fresh.starts);
            prop_assert_eq!(&blocks.definitions, &fresh.definitions);
            prop_assert_eq!(
                rows_apart(&source, &ends, 40),
                rows_apart(&source, &[source.len()], 40)
            );
        }

        #[test]
        fn test_blocks_rendered_apart_match_the_source_rendered_whole(
            picks in prop::collection::vec(any::<usize>(), 1..12),
            width in 8u16..60,
        ) {
            // A block first, since definitions alone make none.
            let source = format!("start\n\n{}", source_of(&picks));
            let parts = rows_apart(&source, &[source.len()], width);
            let options = MarkdownOptions::default().with_math();
            let whole = render_markdown_with(&source, width, &Theme::dark(), &options);
            prop_assert_eq!(parts.join(&String::new()), rows(&whole));
        }
    }
}
