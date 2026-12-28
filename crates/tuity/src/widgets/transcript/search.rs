//! What a transcript searches its text for. A query in lowercase ignores
//! case; one with a capital letter matches case exactly.

use std::collections::HashMap;
use std::ops::Range;

use crate::text::{BlockId, LineOffset, Version};

use super::selection::TextPosition;
use super::source::TranscriptSource;
use super::{BlockHit, Target, Transcript};

// ========================================================================
// Data Structures
// ========================================================================

/// The blocks a search read whole and found nothing in, so that the next one
/// passes over them while they stay as they were.
#[derive(Clone, Debug, Default)]
pub(super) struct Misses {
    /// Each block's version, and the width it was built at.
    blocks: HashMap<BlockId, (Version, u16)>,
}

/// A text to find within single lines; never empty.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Query {
    /// The characters to match, lowercased when case is ignored.
    chars: Vec<char>,
    /// Whether case is ignored.
    ignore_case: bool,
    /// The query as it was given.
    text: String,
}

/// Which way a search goes from where it is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum SearchDirection {
    /// Toward the start.
    Backward,
    /// Toward the end.
    Forward,
}

// ========================================================================
// Misses Implementations
// ========================================================================

impl Misses {
    /// Notes that block `id`, built at `version` and `width`, has no match.
    pub(super) fn insert(&mut self, id: BlockId, version: Version, width: u16) {
        self.blocks.insert(id, (version, width));
    }

    /// Whether block `id` is known to have no match at `version` and `width`.
    pub(super) fn contains(&self, id: BlockId, version: Version, width: u16) -> bool {
        self.blocks.get(&id) == Some(&(version, width))
    }

    /// Forgets every block, as for another query.
    pub(super) fn clear(&mut self) {
        self.blocks.clear();
    }
}

// ========================================================================
// Query Implementations
// ========================================================================

impl Query {
    /// A query for `text`, or `None` when it is empty.
    pub(super) fn new(text: &str) -> Option<Self> {
        (!text.is_empty()).then(|| Self {
            chars: text.chars().collect(),
            ignore_case: !text.chars().any(char::is_uppercase),
            text: text.to_owned(),
        })
    }

    /// The query as it was given.
    pub(super) fn text(&self) -> &str {
        &self.text
    }

    /// Whether every line with a match of this query has one of `other`, as
    /// when this one is `other` with more typed at its end.
    pub(super) fn narrows(&self, other: &Self) -> bool {
        self.ignore_case == other.ignore_case && self.text.starts_with(&other.text)
    }

    /// The bytes of each match in `line`, first to last, none overlapping.
    pub(super) fn matches_in(&self, line: &str) -> Vec<Range<usize>> {
        match line.is_ascii() {
            true => self.matches_in_ascii(line),
            false => self.matches_in_any(line),
        }
    }

    /// [`Query::matches_in`] for a `line` of ASCII alone, compared by bytes.
    fn matches_in_ascii(&self, line: &str) -> Vec<Range<usize>> {
        let (line, wanted) = (line.as_bytes(), self.text.as_bytes());
        let mut matches = Vec::new();
        let mut start = 0;
        while let Some(part) = line.get(start..start + wanted.len()) {
            let is_match = match self.ignore_case {
                true => part.eq_ignore_ascii_case(wanted),
                false => part == wanted,
            };
            if is_match {
                matches.push(start..start + wanted.len());
            }
            start += if is_match { wanted.len() } else { 1 };
        }
        matches
    }

    /// [`Query::matches_in`] for any `line`.
    fn matches_in_any(&self, line: &str) -> Vec<Range<usize>> {
        let mut matches = Vec::new();
        let mut free_from = 0;
        for (start, _) in line.char_indices() {
            if start < free_from {
                continue;
            }
            if let Some(end) = self.match_end(line, start) {
                matches.push(start..end);
                free_from = end;
            }
        }
        matches
    }

    /// Where the match starting at byte `start` of `line` ends, if one does.
    /// Compared character by character, since lowercasing may change a
    /// line's length and with it every byte offset. A match may end within
    /// what one character lowercases to, so a longer query never matches
    /// where the start of it does not.
    fn match_end(&self, line: &str, start: usize) -> Option<usize> {
        let mut wanted = self.chars.iter().copied().peekable();
        for (offset, c) in line[start..].char_indices() {
            let lowered = self.ignore_case.then(|| c.to_lowercase());
            let exact = (!self.ignore_case).then_some(c);
            for folded in lowered.into_iter().flatten().chain(exact) {
                if wanted.peek().is_none() {
                    break;
                }
                wanted.next_if_eq(&folded)?;
            }
            if wanted.peek().is_none() {
                return Some(start + offset + c.len_utf8());
            }
        }
        None
    }
}

// ========================================================================
// Transcript Implementations
// ========================================================================

impl Transcript {
    /// Goes to the nearest match toward `direction`, wrapping around, and
    /// has the next draw show it.
    pub(super) fn find(
        &mut self,
        source: &impl TranscriptSource,
        direction: SearchDirection,
    ) -> Option<BlockHit> {
        let query = self.query.clone()?;
        if self.blocks.width() == 0 || source.is_empty() {
            return None;
        }
        self.resync(source);
        let len = source.len();
        let from = self.search_start(direction, len - 1);
        // The first block is searched past `from` only, and once more whole
        // after every other, for the matches on the near side of it.
        let position = (0..=len).find_map(|distance| {
            let index = match direction {
                SearchDirection::Backward => (from.index + len - distance) % len,
                SearchDirection::Forward => (from.index + distance) % len,
            };
            let (id, version) = (source.id(index), source.version(index));
            let width = self.blocks.width();
            if self.misses.contains(id, version, width) {
                return None;
            }
            let text = self.blocks.whole_text(source, index);
            let mut plain = String::new();
            let mut starts = text
                .lines
                .iter()
                .enumerate()
                .flat_map(|(line, content)| {
                    plain.clear();
                    plain.extend(content.spans.iter().map(|span| span.content.as_ref()));
                    let matches = query.matches_in(&plain);
                    matches.into_iter().map(move |range| LineOffset {
                        line,
                        offset: range.start,
                    })
                })
                .peekable();
            if starts.peek().is_none() {
                self.misses.insert(id, version, width);
                return None;
            }
            let offset = match direction {
                SearchDirection::Backward => starts
                    .take_while(|start| distance > 0 || *start < from.offset)
                    .last(),
                SearchDirection::Forward => {
                    starts.find(|start| distance > 0 || *start >= from.offset)
                }
            };
            offset.map(|offset| TextPosition { index, offset })
        })?;
        let hit = BlockHit {
            block: self.blocks.id(position.index)?,
            index: self.committed + position.index,
            offset: position.offset,
            on_text: true,
        };
        let shown = source.fold_lines(position.index);
        if shown.is_some_and(|shown| position.offset.line >= shown) {
            self.set_unfolded(hit.block, true);
        }
        self.found = Some(position);
        self.target = Some(Target::Match(hit));
        Some(hit)
    }

    /// Where a search toward `direction` starts: at the match it is at, or
    /// at the far edge of the rows drawn last, held to block `last`. Matches
    /// at or after it are ahead going forward, those before it going back.
    fn search_start(&self, direction: SearchDirection, last: usize) -> TextPosition {
        let end = LineOffset {
            line: usize::MAX,
            offset: usize::MAX,
        };
        if let Some(found) = self.found {
            let offset = match direction {
                SearchDirection::Backward => found.offset,
                SearchDirection::Forward => LineOffset {
                    offset: found.offset.offset + 1,
                    ..found.offset
                },
            };
            return TextPosition { offset, ..found };
        }
        let (edge, fallback) = match direction {
            SearchDirection::Backward => (
                self.visible.last(),
                TextPosition {
                    index: last,
                    offset: end,
                },
            ),
            SearchDirection::Forward => (self.visible.first(), TextPosition::default()),
        };
        let Some(edge) = edge.filter(|edge| edge.index <= last) else {
            return fallback;
        };
        let drawn = edge.row.and_then(|row| {
            let block = self.blocks.built_at(edge.index)?;
            block.layout.rows().get(row)
        });
        let offset = drawn.map_or(end, |row| LineOffset {
            line: row.line,
            offset: match direction {
                SearchDirection::Backward => row.range.end,
                SearchDirection::Forward => row.range.start,
            },
        });
        TextPosition {
            index: edge.index,
            offset,
        }
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn found<'a>(query: &str, line: &'a str) -> Vec<&'a str> {
        let query = Query::new(query).expect("a query");
        let ranges = query.matches_in(line);
        ranges.into_iter().map(|range| &line[range]).collect()
    }

    #[test]
    fn test_lowercase_query_ignores_case_and_a_capital_makes_it_exact() {
        assert_eq!(found("err", "Err err ERR"), ["Err", "err", "ERR"]);
        assert_eq!(found("Err", "Err err ERR"), ["Err"]);
    }

    #[test]
    fn test_matches_do_not_overlap_and_a_partial_one_at_the_end_is_none() {
        assert_eq!(found("aa", "aaaaa"), ["aa", "aa"]);
        assert_eq!(found("abc", "xxab"), [""; 0]);
    }

    #[test]
    fn test_offsets_hold_after_characters_whose_lowercase_is_longer() {
        assert_eq!(found("é", "İİ É é"), ["É", "é"]);
    }

    #[test]
    fn test_only_a_query_with_more_typed_in_the_same_case_narrows() {
        let query = |text: &str| Query::new(text).expect("a query");
        assert!(query("error").narrows(&query("err")));
        assert!(!query("err").narrows(&query("error")));
        assert!(!query("errX").narrows(&query("err")), "case counts now");
        assert!(!query("an err").narrows(&query("err")));
    }

    proptest! {
        #[test]
        fn test_ascii_lines_match_as_any_line_does(line in "[aAbB ]{0,12}", text in "[aAb]{1,3}") {
            let query = Query::new(&text).expect("a query");
            prop_assert_eq!(query.matches_in_ascii(&line), query.matches_in_any(&line));
        }

        #[test]
        fn test_a_line_a_narrower_query_matches_matches_the_wider(
            line in "[iİI\u{307}ßa]{0,8}",
            text in "[iİI\u{307}ßa]{1,4}",
            end in any::<prop::sample::Index>(),
        ) {
            let chars: Vec<char> = text.chars().collect();
            let wider: String = chars[..=end.index(chars.len())].iter().collect();
            let query = Query::new(&text).expect("a query");
            let wider = Query::new(&wider).expect("a query");
            if query.narrows(&wider) && !query.matches_in(&line).is_empty() {
                prop_assert!(!wider.matches_in(&line).is_empty());
            }
        }
    }
}
