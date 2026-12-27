//! TeX math made ready for a Markdown parser, byte for byte: marks it reads
//! as escaped brackets, `\(` and `\[`, written `$$`, and the lines of math on
//! its own joined, so that none starts a list or a heading.

use std::borrow::Cow;
use std::ops::Range;

use pulldown_cmark::{Event, Options, Parser, Tag};

use super::EXTENSIONS;

// ========================================================================
// Constants
// ========================================================================

/// What starts math in a line of text, and what starts math on its own.
pub(super) const INLINE_MARK: &str = r"\(";
pub(super) const DISPLAY_MARK: &str = r"\[";

/// The mark written for each, as long as they are.
pub(super) const DOLLARS: &str = "$$";

/// The characters one of which `\[` to `\]` holds when it is math and not
/// brackets escaped to be shown, as `\[1\]`.
const MATH_CHARS: [char; 7] = ['\\', '^', '_', '=', '<', '>', '+'];

// ========================================================================
// Data Structures
// ========================================================================

/// A mark and the mark that closes it, by the byte each starts at.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Pair {
    /// The closing mark.
    close: usize,
    /// The opening mark.
    open: usize,
}

/// A source with the lines of its math joined.
pub(super) struct JoinedMath<'a> {
    /// The byte math starts at that has no end yet, in the last paragraph,
    /// where more source may bring one.
    pub(super) open: Option<usize>,
    /// The source, each newline within math a space.
    pub(super) source: Cow<'a, str>,
}

// ========================================================================
// JoinedMath Implementations
// ========================================================================

impl<'a> JoinedMath<'a> {
    /// `source` with the lines of each math on its own joined: math from a
    /// `$$` or `\[` that starts a line to its closing mark, with no blank
    /// line between, outside code.
    pub(super) fn new(source: &'a str) -> Self {
        let (ranges, open) = display_ranges(source);
        let mut ranges: Vec<Range<usize>> = ranges
            .into_iter()
            .filter(|range| source[range.clone()].contains('\n'))
            .collect();
        if !ranges.is_empty() {
            let code = verbatim_ranges(source, EXTENSIONS);
            ranges.retain(|range| !code.iter().any(|code| code.contains(&range.start)));
        }
        if ranges.is_empty() {
            return Self {
                open,
                source: Cow::Borrowed(source),
            };
        }
        let mut joined = String::with_capacity(source.len());
        let mut from = 0;
        for range in ranges {
            joined.push_str(&source[from..range.start]);
            joined.push_str(&source[range.clone()].replace('\n', " "));
            from = range.end;
        }
        joined.push_str(&source[from..]);
        Self {
            open,
            source: Cow::Owned(joined),
        }
    }
}

// ========================================================================
// Functions
// ========================================================================

/// `source` with the marks of its TeX math written `$$`, each byte in its
/// place, for a parser of `extensions` that reads those; code and what is
/// not math stay as written.
pub(super) fn with_dollars(source: &str, extensions: Options) -> Cow<'_, str> {
    if !source.contains(INLINE_MARK) && !source.contains(DISPLAY_MARK) {
        return Cow::Borrowed(source);
    }
    let mut pairs = mark_pairs(source, &verbatim_ranges(source, extensions));
    // A pair the parser does not take for math, as one across two cells of a
    // table, would show its dollars. Leaving those as written may change what
    // it makes of the others, so they are read once more.
    for _ in 0..2 {
        let written = write_dollars(source, &pairs);
        let math: Vec<Range<usize>> = Parser::new_ext(&written, extensions)
            .into_offset_iter()
            .filter(|(event, _)| matches!(event, Event::DisplayMath(_)))
            .map(|(_, range)| range)
            .collect();
        let count = pairs.len();
        pairs.retain(|pair| math.contains(&(pair.open..pair.close + DOLLARS.len())));
        if pairs.len() == count {
            return Cow::Owned(written);
        }
    }
    Cow::Borrowed(source)
}

/// The bytes of each math of `source` whose opening mark starts a line, its
/// marks included, and where one starts that has no end yet.
fn display_ranges(source: &str) -> (Vec<Range<usize>>, Option<usize>) {
    let mut ranges = Vec::new();
    let mut open: Option<usize> = None;
    let mut at = 0;
    while let Some(found) = source[at..].find(['\\', '$', '\n']) {
        let mark = at + found;
        let rest = &source[mark..];
        let line = &source[source[..mark].rfind('\n').map_or(0, |newline| newline + 1)..mark];
        at = mark + 1;
        if let Some(after) = rest.strip_prefix('\n') {
            let next = after.split('\n').next().unwrap_or_default();
            // A blank line ends the paragraph, and with it math left open. A
            // last line with nothing on it yet may still get text.
            if next.trim().is_empty() && at + next.len() < source.len() {
                open = None;
            }
        } else if rest.starts_with(DOLLARS) || rest.starts_with(DISPLAY_MARK) {
            at = mark + DOLLARS.len();
            match open {
                Some(start)
                    if rest.starts_with(DOLLARS) && source[start..].starts_with(DOLLARS) =>
                {
                    ranges.push(start..at);
                    open = None;
                }
                None if line.trim().is_empty() => open = Some(mark),
                Some(_) | None => {}
            }
        } else if let Some(escaped) = rest.strip_prefix('\\') {
            // What a backslash escapes is no mark, as in `\\[`.
            at += escaped.chars().next().map_or(0, char::len_utf8);
            if let Some(start) = open.filter(|_| rest.starts_with(r"\]"))
                && is_math(source, start, mark)
            {
                ranges.push(start..at);
                open = None;
            }
        }
    }
    (ranges, open)
}

/// The bytes of `source` that are code, HTML, or math already.
fn verbatim_ranges(source: &str, extensions: Options) -> Vec<Range<usize>> {
    let events = Parser::new_ext(source, extensions).into_offset_iter();
    let is_verbatim = |event: &Event<'_>| {
        matches!(
            event,
            Event::Code(_)
                | Event::DisplayMath(_)
                | Event::Html(_)
                | Event::InlineHtml(_)
                | Event::InlineMath(_)
                | Event::Start(Tag::CodeBlock(_))
        )
    };
    events
        .filter(|(event, _)| is_verbatim(event))
        .map(|(_, range)| range)
        .collect()
}

/// The marks of `source` around what reads as math, outside the ranges
/// `verbatim`, in order.
fn mark_pairs(source: &str, verbatim: &[Range<usize>]) -> Vec<Pair> {
    let mut pairs = Vec::new();
    let mut verbatim = verbatim.iter().peekable();
    let mut open: Option<usize> = None;
    let mut at = 0;
    while let Some(slash) = source[at..].find('\\').map(|found| at + found) {
        while verbatim.next_if(|range| range.end <= slash).is_some() {}
        if let Some(range) = verbatim.peek().filter(|range| range.start <= slash) {
            at = range.end;
            continue;
        }
        let mark = source.get(slash..slash + DOLLARS.len());
        match (mark, open) {
            (Some(INLINE_MARK | DISPLAY_MARK), _) => open = Some(slash),
            (Some(r"\)" | r"\]"), Some(start)) if is_math(source, start, slash) => {
                pairs.push(Pair {
                    close: slash,
                    open: start,
                });
                open = None;
            }
            _ => {}
        }
        // What a backslash escapes starts no mark, as in `\\[`.
        let escaped = source[slash + 1..].chars().next();
        at = slash + 1 + escaped.map_or(0, char::len_utf8);
    }
    pairs
}

/// Whether what lies between the marks at bytes `open` and `close` of
/// `source` is math the closing one ends.
fn is_math(source: &str, open: usize, close: usize) -> bool {
    let is_display = source[open..].starts_with(DISPLAY_MARK);
    let inside = &source[open + DISPLAY_MARK.len()..close];
    is_display == source[close..].starts_with(r"\]")
        && !inside.trim().is_empty()
        && (!is_display || inside.contains(MATH_CHARS))
}

/// `source` with the marks of `pairs` written `$$`.
fn write_dollars(source: &str, pairs: &[Pair]) -> String {
    let mut written = String::with_capacity(source.len());
    let mut from = 0;
    for mark in pairs.iter().flat_map(|pair| [pair.open, pair.close]) {
        written.push_str(&source[from..mark]);
        written.push_str(DOLLARS);
        from = mark + DOLLARS.len();
    }
    written.push_str(&source[from..]);
    written
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn dollars(source: &str) -> String {
        with_dollars(source, EXTENSIONS.union(Options::ENABLE_MATH)).into_owned()
    }

    #[test]
    fn test_marks_of_math_become_dollars_and_all_else_stays() {
        assert_eq!(
            dollars(r"so \( x \) and \[ y = 1 \]"),
            "so $$ x $$ and $$ y = 1 $$"
        );
        for written in [
            r"`\(x\)` and \\(x\\)",
            "```\n\\[ x = 1 \\]\n```",
            r"\[1\], \[x\] and \[a link\](b)",
            "\\( x\n\ny \\)",
            r"$a \(b\) c$",
            r"\(x \] \)y",
            "|a|b|\n|-|-|\n|\\(x|y\\)|",
        ] {
            let expected = match written {
                r"\(x \] \)y" => "$$x \\] $$y",
                _ => written,
            };
            assert_eq!(dollars(written), expected);
        }
    }

    #[test]
    fn test_only_lines_of_display_math_are_joined() {
        let joined = |source: &str| JoinedMath::new(source).source.into_owned();
        assert_eq!(joined("a\n$$\nx\n- y\n$$\nb"), "a\n$$ x - y $$\nb");
        assert_eq!(
            joined("- a\n  \\[\n  x =\n  + y\n  \\]"),
            "- a\n  \\[   x =   + y   \\]"
        );
        for written in [
            "$$\nx\n\n- y\n$$",
            "```\n$$\n- x\n$$\n```",
            "costs $$\n- x $$",
            "\\[note\n- x\\]",
            "$$ x $$\n- y\n- z $$",
        ] {
            assert_eq!(joined(written), written);
        }
    }

    proptest! {
        #[test]
        fn test_only_marks_change_and_in_place(
            source in r"(\\\(|\\\)|\\\[|\\\]|[$`|x=é \n\\]){0,30}",
        ) {
            let written = dollars(&source);
            prop_assert_eq!(written.len(), source.len());
            for (index, (old, new)) in source.bytes().zip(written.bytes()).enumerate() {
                prop_assert!(old == new || new == b'$', "byte {} of {:?}", index, source);
            }
        }
    }
}
