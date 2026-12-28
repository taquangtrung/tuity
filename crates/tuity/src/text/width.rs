//! Text measured in terminal cells, one grapheme cluster at a time.
//!
//! A cluster is what a reader sees as one character: a letter with its
//! combining marks, an emoji ZWJ sequence, a flag. It takes zero, one, or
//! two cells, and nothing here ever splits one: truncating stops before a
//! cluster that would stick out.

use std::borrow::Cow;
use std::iter;

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

// ========================================================================
// Constants
// ========================================================================

/// What ends text cut short by [`ellipsize`]: one cell wide.
pub const ELLIPSIS: char = '\u{2026}';

/// The most cells one cluster takes.
const MAX_CLUSTER_WIDTH: usize = 2;

// ========================================================================
// Data Structures
// ========================================================================

/// One grapheme cluster of a string.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Cluster<'a> {
    /// Where the cluster starts in the string, in bytes.
    pub offset: usize,
    /// The cluster's text.
    pub text: &'a str,
    /// How many cells it takes.
    pub width: usize,
}

// ========================================================================
// Functions
// ========================================================================

/// How many cells the grapheme cluster `cluster` takes: two for a wide
/// character or an emoji sequence, none for a control character or a lone
/// combining mark, one otherwise.
pub fn cluster_width(cluster: &str) -> usize {
    match cluster.chars().next() {
        None => 0,
        Some(first) if first.is_control() => 0,
        Some(_) => cluster.width().min(MAX_CLUSTER_WIDTH),
    }
}

/// How many cells `text` takes, the sum of its clusters' widths.
pub fn width(text: &str) -> usize {
    match is_printable_ascii(text) {
        true => text.len(),
        false => text.graphemes(true).map(cluster_width).sum(),
    }
}

/// Each grapheme cluster of `text` with its byte offset and width.
pub fn clusters(text: &str) -> impl Iterator<Item = Cluster<'_>> {
    text.grapheme_indices(true).map(|(offset, text)| Cluster {
        offset,
        text,
        width: cluster_width(text),
    })
}

/// The longest start of `text` that fits in `cells` cells, never splitting
/// a cluster: one that would stick out is left off whole, with everything
/// after it.
pub fn truncate(text: &str, cells: usize) -> &str {
    if is_printable_ascii(text) {
        return &text[..cells.min(text.len())];
    }
    let mut used = 0;
    for cluster in clusters(text) {
        used += cluster.width;
        if used > cells {
            return &text[..cluster.offset];
        }
    }
    text
}

/// `text` made exactly `cells` cells wide: truncated as [`truncate`] does
/// when longer, then padded with spaces, which also fill the gap a wide
/// cluster left at the end.
pub fn fit(text: &str, cells: usize) -> Cow<'_, str> {
    let kept = truncate(text, cells);
    let used = width(kept);
    if used == cells {
        return Cow::Borrowed(kept);
    }
    let mut fitted = String::with_capacity(kept.len() + cells - used);
    fitted.push_str(kept);
    fitted.extend(iter::repeat_n(' ', cells - used));
    Cow::Owned(fitted)
}

/// `text` cut to fit `cells` cells, ending in an [`ELLIPSIS`] when it was
/// longer; returned as is when it fits.
pub fn ellipsize(text: &str, cells: usize) -> Cow<'_, str> {
    if width(text) <= cells {
        return Cow::Borrowed(text);
    }
    if cells == 0 {
        return Cow::Borrowed("");
    }
    let mut cut = truncate(text, cells - 1).to_owned();
    cut.push(ELLIPSIS);
    Cow::Owned(cut)
}

/// Whether each byte of `text` is a character of one cell, so that it needs
/// no splitting into clusters.
fn is_printable_ascii(text: &str) -> bool {
    text.bytes().all(|byte| matches!(byte, b' '..=b'~'))
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn test_zwj_emoji_sequence_is_one_cluster_two_cells() {
        let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
        assert_eq!(clusters(family).count(), 1);
        assert_eq!(width(family), 2);
        assert_eq!(width("\u{1F1FA}\u{1F1F8}"), 2, "a flag is one wide cluster");
    }

    #[test]
    fn test_truncate_never_splits_a_wide_cluster() {
        assert_eq!(truncate("ab漢", 3), "ab");
        assert_eq!(truncate("ab漢", 4), "ab漢");
        assert_eq!(
            truncate("e\u{301}x", 1),
            "e\u{301}",
            "the mark stays with its letter"
        );
    }

    #[test]
    fn test_combining_mark_adds_no_width() {
        assert_eq!(width("e\u{301}"), 1);
        assert_eq!(width("a\u{7}b"), 2, "controls take no cell");
    }

    #[test]
    fn test_fit_pads_the_gap_a_wide_cluster_leaves() {
        assert_eq!(fit("ab漢", 3), "ab ");
        assert_eq!(fit("ab", 4), "ab  ");
        assert_eq!(fit("abcd", 2), "ab");
    }

    #[test]
    fn test_ellipsize_ends_inside_the_cells() {
        assert_eq!(ellipsize("short", 5), "short");
        assert_eq!(ellipsize("too long", 5), "too \u{2026}");
        assert_eq!(ellipsize("漢字漢字", 4), "漢\u{2026}");
        assert_eq!(ellipsize("abc", 0), "");
    }

    #[test]
    fn test_clusters_report_byte_offsets() {
        let offsets: Vec<usize> = clusters("a漢b").map(|cluster| cluster.offset).collect();
        assert_eq!(offsets, [0, 1, 4]);
    }

    proptest! {
        #[test]
        fn test_plain_text_measures_as_its_clusters_do(
            text in "[ -~]{0,12}[\t\r\n漢\u{301}]?[ -~]{0,4}",
            cells in 0usize..20,
        ) {
            let mut used = 0;
            let fitting = clusters(&text).take_while(|cluster| {
                used += cluster.width;
                used <= cells
            });
            let kept: String = fitting.map(|cluster| cluster.text).collect();
            prop_assert_eq!(truncate(&text, cells), kept);
            prop_assert_eq!(width(&text), clusters(&text).map(|cluster| cluster.width).sum::<usize>());
        }
    }
}
