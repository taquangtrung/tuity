//! Making text safe to put in cells: a tab expands to spaces up to the
//! next tab stop, a carriage return before a newline is dropped, and any
//! other control character becomes a visible [`CONTROL_PLACEHOLDER`], so
//! nothing drawn can move the terminal's cursor or be lost silently.
//! Newlines are kept: they are what [`Text`](super::Text) splits lines at.

use std::borrow::Cow;
use std::iter;

use super::width::{cluster_width, width};

// ========================================================================
// Constants
// ========================================================================

/// The columns between tab stops unless [`SanitizeOptions`] says otherwise.
pub const DEFAULT_TAB_STOP: usize = 4;

/// What a control character other than a tab or newline is drawn as.
pub const CONTROL_PLACEHOLDER: char = '\u{FFFD}';

// ========================================================================
// Data Structures
// ========================================================================

/// How [`sanitize`] treats text.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub struct SanitizeOptions {
    /// The columns between tab stops; 0 is taken as 1.
    pub tab_stop: usize,
}

// ========================================================================
// SanitizeOptions Implementations
// ========================================================================

impl Default for SanitizeOptions {
    fn default() -> Self {
        Self {
            tab_stop: DEFAULT_TAB_STOP,
        }
    }
}

// ========================================================================
// Functions
// ========================================================================

/// `text` with tabs expanded and control characters replaced, as the
/// module describes; borrowed unchanged when it holds neither.
pub fn sanitize(text: &str, options: SanitizeOptions) -> Cow<'_, str> {
    sanitize_from(text, 0, options).0
}

/// [`sanitize`] for text that starts at `column` of its line, so its tabs
/// stop where the line's do; also returns the column it ends at.
pub(crate) fn sanitize_from(
    text: &str,
    column: usize,
    options: SanitizeOptions,
) -> (Cow<'_, str>, usize) {
    if !text.chars().any(|c| c.is_control() && c != '\n') {
        return (Cow::Borrowed(text), end_column(text, column));
    }
    let tab_stop = options.tab_stop.max(1);
    let mut out = String::with_capacity(text.len());
    let mut column = column;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\n' => {
                out.push(c);
                column = 0;
            }
            '\t' => {
                let spaces = tab_stop - column % tab_stop;
                out.extend(iter::repeat_n(' ', spaces));
                column += spaces;
            }
            '\r' if chars.peek() == Some(&'\n') => {}
            c if c.is_control() => {
                out.push(CONTROL_PLACEHOLDER);
                column += 1;
            }
            c => {
                out.push(c);
                column += cluster_width(c.encode_utf8(&mut [0; 4]));
            }
        }
    }
    (Cow::Owned(out), column)
}

/// The column `text`, free of tabs, ends at when it starts at `column`.
fn end_column(text: &str, column: usize) -> usize {
    match text.rsplit_once('\n') {
        Some((_, last)) => width(last),
        None => column + width(text),
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(text: &str) -> Cow<'_, str> {
        sanitize(text, SanitizeOptions::default())
    }

    #[test]
    fn test_tab_expands_to_the_next_stop_not_a_fixed_count() {
        assert_eq!(clean("ab\tc"), "ab  c");
        assert_eq!(clean("abcd\te"), "abcd    e");
        assert_eq!(clean("漢\tx"), "漢  x", "a wide cluster counts two columns");
        assert_eq!(clean("a\n\tb"), "a\n    b", "a newline resets the column");
    }

    #[test]
    fn test_tabs_continue_from_the_given_column() {
        let (text, end) = sanitize_from("\tx", 3, SanitizeOptions::default());
        assert_eq!(text, " x");
        assert_eq!(end, 5);
    }

    #[test]
    fn test_other_control_characters_become_the_placeholder() {
        assert_eq!(clean("a\u{7}b\u{1b}"), "a\u{FFFD}b\u{FFFD}");
        assert_eq!(clean("a\r\nb"), "a\nb", "CRLF keeps only the newline");
        assert_eq!(clean("a\rb"), "a\u{FFFD}b");
    }

    #[test]
    fn test_clean_text_is_borrowed() {
        assert!(matches!(clean("plain 漢字\nline"), Cow::Borrowed(_)));
    }
}
