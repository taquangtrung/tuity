//! Styled text: a [`Span`] is a run of text in one [`Style`], a [`Line`]
//! is spans side by side, and a [`Text`] is lines stacked.
//!
//! A line holds no newline: [`Text::from_spans`] and [`Text::raw`] start a
//! new line at each one, so a newline inside a span is never dropped or
//! drawn as a glyph.
//!
//! A span may be a hyperlink ([`Span::link`]): the frame draws it in the
//! theme's [`Role::Link`](crate::style::Role::Link) style under the span's
//! own, and a terminal that supports OSC 8 makes it clickable.

use std::borrow::Cow;
use std::sync::Arc;

use super::width::width;
use crate::style::Style;

// ========================================================================
// Constants
// ========================================================================

/// What separates lines in flattened text.
const NEWLINE: char = '\n';

// ========================================================================
// Data Structures
// ========================================================================

/// Lines of styled text, top to bottom.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq)]
pub struct Text {
    /// The lines, top first.
    pub lines: Vec<Line>,
}

/// One line of styled text, with no newline in it.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub struct Line {
    /// The style of the cells after its text, to the right edge of each row
    /// it wraps to, or `None` to leave them as they are. Never copied.
    pub fill: Option<Style>,
    /// Whether it is only decoration, as the rule above a code block: a
    /// copy leaves the whole line out.
    pub is_decoration: bool,
    /// What is drawn before each row it wraps to, never copied.
    pub prefix: Option<Arc<Prefix>>,
    /// The spans, left first.
    pub spans: Vec<Span>,
    /// The style under every span, patched by each span's own.
    pub style: Style,
}

/// What a line is drawn behind, as a gutter, a quote's bar, or an indent:
/// no part of its text, so copying, searching, and byte offsets pass it by.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq)]
pub struct Prefix {
    /// Before the line's first row.
    pub first: Vec<Span>,
    /// Before each row after it.
    pub rest: Vec<Span>,
}

/// A run of text in one style, optionally a hyperlink.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub struct Span {
    /// The text.
    pub content: Cow<'static, str>,
    /// The URL the text links to, shared so a clone stays cheap.
    pub link: Option<Arc<str>>,
    /// How it is drawn, laid over its line's style.
    pub style: Style,
}

// ========================================================================
// Line Implementations
// ========================================================================

impl Line {
    /// The line of `spans`, with no style of its own.
    pub fn new(spans: Vec<Span>) -> Self {
        Self {
            fill: None,
            is_decoration: false,
            prefix: None,
            spans,
            style: Style::new(),
        }
    }

    /// One unstyled span. `content` must not hold a newline; use
    /// [`Text::raw`] for text that may.
    pub fn raw(content: impl Into<Cow<'static, str>>) -> Self {
        Self::new(vec![Span::raw(content)])
    }

    /// One span in `style`.
    pub fn styled(content: impl Into<Cow<'static, str>>, style: Style) -> Self {
        Self::new(vec![Span::styled(content, style)])
    }

    /// This line with `style` under every span.
    #[must_use]
    pub fn with_style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    /// This line with the rest of each row it takes painted in `style`; with
    /// the same style under its text, it is a band from edge to edge.
    #[must_use]
    pub fn with_fill(mut self, style: Style) -> Self {
        self.fill = Some(style);
        self
    }

    /// A line that is drawn but never copied, not even as an empty line.
    pub fn decoration(spans: Vec<Span>) -> Self {
        Self {
            is_decoration: true,
            ..Self::default().with_prefix(Prefix::new(spans, Vec::new()))
        }
    }

    /// This line behind `prefix`, which each of its rows wraps beside.
    #[must_use]
    pub fn with_prefix(mut self, prefix: impl Into<Arc<Prefix>>) -> Self {
        self.prefix = Some(prefix.into());
        self
    }

    /// This line with `outer` ahead of the prefix it has, as for an indent
    /// before a gutter.
    #[must_use]
    pub fn with_outer_prefix(self, outer: Prefix) -> Self {
        let inner = self.prefix.clone().map(Arc::unwrap_or_clone);
        let Prefix { first, rest } = inner.unwrap_or_default();
        let joined = |outer: Vec<Span>, inner| outer.into_iter().chain(inner).collect();
        self.with_prefix(Prefix::new(
            joined(outer.first, first),
            joined(outer.rest, rest),
        ))
    }

    /// The width in cells on one row, its prefix included.
    pub fn width(&self) -> usize {
        let spans = self.prefix_spans(true).iter().chain(&self.spans);
        spans.map(Span::width).sum()
    }

    /// What is drawn before its first row, or before each later one.
    pub(crate) fn prefix_spans(&self, is_first: bool) -> &[Span] {
        match &self.prefix {
            Some(prefix) if is_first => &prefix.first,
            Some(prefix) => &prefix.rest,
            None => &[],
        }
    }

    /// Adds `span` at the right.
    pub fn push(&mut self, span: Span) {
        self.spans.push(span);
    }

    /// The unstyled text, without its prefix.
    pub fn plain(&self) -> String {
        self.spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect()
    }
}

// ========================================================================
// Prefix Implementations
// ========================================================================

impl Prefix {
    /// `first` before a line's first row and `rest` before the others.
    pub fn new(first: Vec<Span>, rest: Vec<Span>) -> Self {
        Self { first, rest }
    }

    /// `spans` before every row.
    pub fn repeated(spans: Vec<Span>) -> Self {
        Self::new(spans.clone(), spans)
    }
}

// ========================================================================
// Span Implementations
// ========================================================================

impl Span {
    /// Unstyled text.
    pub fn raw(content: impl Into<Cow<'static, str>>) -> Self {
        Self::styled(content, Style::new())
    }

    /// Text in `style`.
    pub fn styled(content: impl Into<Cow<'static, str>>, style: Style) -> Self {
        Self {
            content: content.into(),
            link: None,
            style,
        }
    }

    /// Unstyled text linking to `url`; it draws in the theme's link style.
    pub fn link(content: impl Into<Cow<'static, str>>, url: impl Into<Arc<str>>) -> Self {
        Self::raw(content).with_link(url)
    }

    /// This span linking to `url`.
    #[must_use]
    pub fn with_link(mut self, url: impl Into<Arc<str>>) -> Self {
        self.link = Some(url.into());
        self
    }

    /// The width in cells.
    pub fn width(&self) -> usize {
        width(&self.content)
    }
}

// ========================================================================
// Text Implementations
// ========================================================================

impl Text {
    /// The text of `lines`.
    pub fn new(lines: Vec<Line>) -> Self {
        Self { lines }
    }

    /// Unstyled text, one line per line of `content`.
    pub fn raw(content: impl Into<Cow<'static, str>>) -> Self {
        Self::from_spans([Span::raw(content)])
    }

    /// The spans laid out left to right, starting a new line at each
    /// newline inside them. Empty input is one empty line.
    pub fn from_spans(spans: impl IntoIterator<Item = Span>) -> Self {
        let mut lines = vec![Line::default()];
        for span in spans {
            if !span.content.contains(NEWLINE) {
                push_span(&mut lines, span);
                continue;
            }
            for (index, part) in span.content.split(NEWLINE).enumerate() {
                if index > 0 {
                    lines.push(Line::default());
                }
                if !part.is_empty() {
                    let piece = Span {
                        content: Cow::Owned(part.to_owned()),
                        link: span.link.clone(),
                        style: span.style,
                    };
                    push_span(&mut lines, piece);
                }
            }
        }
        Self { lines }
    }

    /// The number of lines.
    pub fn height(&self) -> usize {
        self.lines.len()
    }

    /// The widest line's width in cells.
    pub fn width(&self) -> usize {
        self.lines.iter().map(Line::width).max().unwrap_or(0)
    }

    /// Adds `line` at the bottom.
    pub fn push_line(&mut self, line: Line) {
        self.lines.push(line);
    }

    /// The unstyled text, lines joined by newlines, without decoration.
    pub fn plain(&self) -> String {
        let lines = self.lines.iter().filter(|line| !line.is_decoration);
        let lines: Vec<String> = lines.map(Line::plain).collect();
        lines.join("\n")
    }
}

impl From<Line> for Text {
    fn from(line: Line) -> Self {
        Self { lines: vec![line] }
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Adds `span` to the last of `lines`, which is never empty.
fn push_span(lines: &mut [Line], span: Span) {
    if let Some(line) = lines.last_mut() {
        line.spans.push(span);
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::Attributes;

    #[test]
    fn test_newline_inside_a_span_starts_a_new_line() {
        let bold = Style::new().with(Attributes::BOLD);
        let text = Text::from_spans([Span::raw("x "), Span::styled("a\nb", bold)]);
        assert_eq!(text.height(), 2);
        assert_eq!(text.lines[0].plain(), "x a");
        assert_eq!(text.lines[1].spans, [Span::styled("b", bold)]);
    }

    #[test]
    fn test_trailing_and_repeated_newlines_keep_their_empty_lines() {
        let text = Text::raw("a\n\nb\n");
        assert_eq!(text.height(), 4);
        assert_eq!(text.plain(), "a\n\nb\n");
    }

    #[test]
    fn test_linked_span_keeps_its_link_and_style_across_a_newline() {
        let bold = Style::new().with(Attributes::BOLD);
        let span = Span::styled("a\nb", bold).with_link("https://a.example");
        let text = Text::from_spans([span]);
        let second = &text.lines[1].spans[0];
        assert_eq!(second.content, "b");
        assert_eq!(second.style, bold);
        assert_eq!(second.link.as_deref(), Some("https://a.example"));
        assert_eq!(Span::link("x", "u").link.as_deref(), Some("u"));
    }
}
