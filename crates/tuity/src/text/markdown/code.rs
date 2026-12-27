//! [`CodeBlock`]: a Markdown code block, highlighted, framed, or plain.

use std::sync::Arc;

use pulldown_cmark::CodeBlockKind;

use super::options::MarkdownOptions;
use super::parts::{CODE_ROLE, FRAME_PART, RULE, RULE_ROLE, part_style};
use crate::style::{Role, Theme};
#[cfg(feature = "syntax-core")]
use crate::text::render_diff_highlighted;
use crate::text::sanitize::{SanitizeOptions, sanitize, sanitize_from};
#[cfg(feature = "syntax-core")]
use crate::text::syntax::SyntaxHighlighter;
use crate::text::width::{truncate, width};
use crate::text::{DiffOptions, Line, Prefix, Span, Text, render_diff};

// ========================================================================
// Constants
// ========================================================================

/// The corners a code frame's top and bottom rules start with.
const FRAME_TOP: char = '╭';
const FRAME_BOTTOM: char = '╰';

/// The same corners, square.
const SQUARE_TOP: char = '┌';
const SQUARE_BOTTOM: char = '└';

/// The columns a frame's top rule needs besides its label: the corner, a
/// piece of rule on each side, and a blank on each side.
const FRAME_LABEL_MARGIN: usize = 5;

/// The languages a fence names a diff by.
const DIFF_LANGUAGES: [&str; 2] = ["diff", "patch"];

/// The role under a highlighted code block's syntax styles.
#[cfg(feature = "syntax-core")]
const HIGHLIGHTED_CODE_ROLE: Role = Role::Text;

/// The role of the language label above a fenced code block.
const LABEL_ROLE: Role = Role::Dim;

// ========================================================================
// Data Structures
// ========================================================================

/// How code blocks are drawn.
pub(super) struct CodeLook<'t> {
    /// Highlights a block whose fence names a language, if set.
    #[cfg(feature = "syntax-core")]
    pub(super) highlighter: Option<&'t SyntaxHighlighter>,
    /// The label and corners of a frame.
    pub(super) options: &'t MarkdownOptions,
    /// The theme the styles come from.
    pub(super) theme: &'t Theme,
}

/// A code block being read.
pub(super) struct CodeBlock {
    /// Whether it is indented text to show as text.
    is_text: bool,
    /// The language its fence names, if any.
    language: Option<String>,
    /// Its text so far.
    text: String,
}

// ========================================================================
// CodeBlock Implementations
// ========================================================================

impl CodeBlock {
    /// An empty block of `kind`, read as `options` ask.
    pub(super) fn new(kind: &CodeBlockKind<'_>, options: &MarkdownOptions) -> Self {
        Self {
            is_text: options.ignores_indented_code && matches!(kind, CodeBlockKind::Indented),
            language: match kind {
                CodeBlockKind::Fenced(info) => info.split_whitespace().next().map(sanitize_label),
                CodeBlockKind::Indented => None,
            },
            text: String::new(),
        }
    }

    /// Adds `text` to the end of the block.
    pub(super) fn push(&mut self, text: &str) {
        self.text.push_str(text);
    }

    /// The text as written.
    pub(super) fn text(&self) -> &str {
        &self.text
    }

    /// Whether it is indented text to show as text.
    pub(super) fn is_text(&self) -> bool {
        self.is_text
    }

    /// The language its fence names, if any, as a line above the code.
    pub(super) fn label_line(&self, theme: &Theme) -> Option<Line> {
        let language = self.language.clone()?;
        let label = Span::styled(language, theme.style(LABEL_ROLE));
        Some(Line::decoration(vec![label]))
    }

    /// The spans of each of its lines: highlighted when its fence names a
    /// language the highlighter knows, else in the code style.
    pub(super) fn lines(&self, look: &CodeLook<'_>) -> Vec<Vec<Span>> {
        let lines: Vec<&str> = self.code().split('\n').collect();
        #[cfg(feature = "syntax-core")]
        if let Some(spans) = self.highlighted(&lines, look) {
            return spans;
        }
        let style = look.theme.style(CODE_ROLE);
        let options = SanitizeOptions::default();
        lines
            .iter()
            .map(|line| {
                let shown = sanitize_from(line, 0, options).0.into_owned();
                vec![Span::styled(shown, style)]
            })
            .collect()
    }

    /// Its lines as a frame holds them, on the code band to the right edge;
    /// one whose fence names a diff as a diff.
    pub(super) fn framed_lines(&self, look: &CodeLook<'_>) -> Vec<Line> {
        let language = self.language.as_deref();
        let lines = match language.is_some_and(|name| DIFF_LANGUAGES.contains(&name)) {
            true => self.diff(look).lines,
            false => self.lines(look).into_iter().map(Line::new).collect(),
        };
        let band = look.theme.style(Role::CodeBlock);
        let on_band = |line: Line| {
            let under = band.patch(line.style);
            let styled = |spans: Vec<Span>| -> Vec<Span> {
                let styled = spans.into_iter().map(|mut span| {
                    span.style = under.patch(span.style);
                    span
                });
                styled.collect()
            };
            let mut framed = Line::new(styled(line.spans));
            framed.prefix = line.prefix.map(|prefix| {
                let Prefix { first, rest } = Arc::unwrap_or_clone(prefix);
                Arc::new(Prefix::new(styled(first), styled(rest)))
            });
            framed.with_fill(band.patch(line.fill.unwrap_or_default()))
        };
        lines.into_iter().map(on_band).collect()
    }

    /// The rule above its frame across `room` columns, its language in it,
    /// or else the label the options give.
    pub(super) fn frame_top(&self, room: usize, look: &CodeLook<'_>) -> Line {
        let corner = match look.options.square_corners {
            true => SQUARE_TOP,
            false => FRAME_TOP,
        };
        let label = self
            .language
            .as_deref()
            .or(look.options.code_label.as_deref());
        frame_rule(corner, label, room, look.theme)
    }

    /// The rule below a frame across `room` columns.
    pub(super) fn frame_bottom(room: usize, look: &CodeLook<'_>) -> Line {
        let corner = match look.options.square_corners {
            true => SQUARE_BOTTOM,
            false => FRAME_BOTTOM,
        };
        frame_rule(corner, None, room, look.theme)
    }

    /// The code as a diff, its files highlighted when there is a
    /// highlighter.
    fn diff(&self, look: &CodeLook<'_>) -> Text {
        let options = DiffOptions::default();
        #[cfg(feature = "syntax-core")]
        if let Some(highlighter) = look.highlighter {
            return render_diff_highlighted(self.code(), None, look.theme, options, highlighter);
        }
        render_diff(self.code(), look.theme, options)
    }

    /// The code, without the newline that ends it.
    fn code(&self) -> &str {
        self.text.strip_suffix('\n').unwrap_or(&self.text)
    }

    /// The highlighted spans of each of `lines`, or `None` without a
    /// highlighter or a language it knows.
    #[cfg(feature = "syntax-core")]
    fn highlighted(&self, lines: &[&str], look: &CodeLook<'_>) -> Option<Vec<Vec<Span>>> {
        let language = self.language.as_deref()?;
        let base = look.theme.style(HIGHLIGHTED_CODE_ROLE);
        look.highlighter?
            .highlight(language, lines, base, look.theme)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The rule above or below a frame, from its `corner` across `room` columns,
/// with `label` in it when one fits.
fn frame_rule(corner: char, label: Option<&str>, room: usize, theme: &Theme) -> Line {
    let rule = part_style(theme, FRAME_PART, RULE_ROLE);
    let run = |cells: usize| RULE.to_string().repeat(cells);
    let label = truncate(
        label.unwrap_or_default(),
        room.saturating_sub(FRAME_LABEL_MARGIN),
    );
    let spans = match label.is_empty() {
        true => vec![Span::styled(format!("{corner}{}", run(room - 1)), rule)],
        false => {
            let rest = room - FRAME_LABEL_MARGIN + 1 - width(label);
            vec![
                Span::styled(format!("{corner}{RULE} "), rule),
                Span::styled(label.to_owned(), theme.style(LABEL_ROLE)),
                Span::styled(format!(" {}", run(rest)), rule),
            ]
        }
    };
    Line::decoration(spans)
}

/// A fence's language as a label: its control characters dropped.
fn sanitize_label(language: &str) -> String {
    sanitize(language, SanitizeOptions::default()).into_owned()
}
