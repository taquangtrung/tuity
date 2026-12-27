//! What a transcript searches its text for. A query in lowercase ignores
//! case; one with a capital letter matches case exactly.

use std::ops::Range;

// ========================================================================
// Data Structures
// ========================================================================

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

    /// The bytes of each match in `line`, first to last, none overlapping.
    pub(super) fn matches_in(&self, line: &str) -> Vec<Range<usize>> {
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
    /// line's length and with it every byte offset.
    fn match_end(&self, line: &str, start: usize) -> Option<usize> {
        let mut wanted = self.chars.iter().copied().peekable();
        for (offset, c) in line[start..].char_indices() {
            let lowered = self.ignore_case.then(|| c.to_lowercase());
            let exact = (!self.ignore_case).then_some(c);
            for folded in lowered.into_iter().flatten().chain(exact) {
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
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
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
}
