//! [`MarkdownOptions`]: how Markdown reads and looks, where apps differ.

use std::borrow::Cow;
#[cfg(feature = "syntax-core")]
use std::sync::Arc;

#[cfg(feature = "syntax-core")]
use crate::text::syntax::SyntaxHighlighter;

// ========================================================================
// Data Structures
// ========================================================================

/// How [`render_markdown_with`](super::render_markdown_with) renders, and a
/// [`MarkdownLog`](crate::widgets::MarkdownLog) its replies.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct MarkdownOptions {
    /// The label of framed code whose fence names no language, if any.
    pub code_label: Option<Cow<'static, str>>,
    /// Whether dashes right under a line of text are a rule, rather than what
    /// makes the text a heading.
    pub dashes_are_rules: bool,
    /// Whether code blocks are framed: their language in a rule above, a
    /// bar before each row, and [`Role::CodeBlock`](crate::style::Role::CodeBlock) behind the code to the
    /// right edge. A copy holds the code alone. A fence naming a `diff`
    /// shows as [`render_diff`](crate::text::render_diff) renders it.
    pub framed_code: bool,
    /// Whether headings leave out their `#` marks, for a theme that tells
    /// the levels apart by style.
    pub hides_heading_marks: bool,
    /// Highlights code blocks whose fence names a language, if set.
    #[cfg(feature = "syntax-core")]
    pub highlighter: Option<Arc<SyntaxHighlighter>>,
    /// Whether a block indented by four columns is text, shown line by line
    /// with its indent, rather than code; only fences make code then.
    pub ignores_indented_code: bool,
    /// Whether a line break in a paragraph is kept, as chat apps show it,
    /// rather than read as a space, as CommonMark does.
    pub keeps_line_breaks: bool,
    /// Whether each number of an ordered list shows as the source has it,
    /// rather than counted on from the first.
    pub keeps_source_numbers: bool,
    /// Whether blocks are apart by a blank line only where the source has
    /// one, rather than always.
    pub keeps_source_spacing: bool,
    /// Whether TeX math between `$` or `$$`, `\(` and `\)`, or `\[` and `\]`
    /// is shown in plain characters, as `x²`, rather than as written. A `$` beside a word or a number on its
    /// outer side is a price or a variable, not math.
    pub renders_math: bool,
    /// Whether a link's address follows its text, for terminals that cannot
    /// open a linked span. A link whose text is its address shows it once.
    pub shows_link_targets: bool,
    /// Whether the corners of code frames are square rather than round.
    pub square_corners: bool,
}

// ========================================================================
// MarkdownOptions Implementations
// ========================================================================

impl MarkdownOptions {
    /// Options for what a chat model writes, line by line as it means it:
    /// line breaks, blank lines, and list numbers are kept, dashes under a
    /// line are a rule, only fences make code, code is framed, and math is
    /// shown in plain characters.
    pub fn chat() -> Self {
        Self::default()
            .with_dashes_as_rules()
            .with_framed_code()
            .with_line_breaks()
            .with_math()
            .with_source_numbers()
            .with_source_spacing()
            .without_indented_code()
    }

    /// These options with framed code whose fence names no language
    /// labelled `label`.
    #[must_use]
    pub fn with_code_label(mut self, label: impl Into<Cow<'static, str>>) -> Self {
        self.code_label = Some(label.into());
        self
    }

    /// These options with indented blocks read as text, not as code.
    #[must_use]
    pub fn without_indented_code(mut self) -> Self {
        self.ignores_indented_code = true;
        self
    }

    /// These options with the `#` marks of headings left out.
    #[must_use]
    pub fn without_heading_marks(mut self) -> Self {
        self.hides_heading_marks = true;
        self
    }

    /// These options with `---` under a line of text read as a rule.
    #[must_use]
    pub fn with_dashes_as_rules(mut self) -> Self {
        self.dashes_are_rules = true;
        self
    }

    /// These options with code blocks framed.
    #[must_use]
    pub fn with_framed_code(mut self) -> Self {
        self.framed_code = true;
        self
    }

    /// These options with code highlighted by `highlighter`, shared since
    /// one holds every grammar.
    #[cfg(feature = "syntax-core")]
    #[must_use]
    pub fn with_highlighter(mut self, highlighter: Arc<SyntaxHighlighter>) -> Self {
        self.highlighter = Some(highlighter);
        self
    }

    /// These options with the line breaks in paragraphs kept.
    #[must_use]
    pub fn with_line_breaks(mut self) -> Self {
        self.keeps_line_breaks = true;
        self
    }

    /// These options with TeX math shown in plain characters.
    #[must_use]
    pub fn with_math(mut self) -> Self {
        self.renders_math = true;
        self
    }

    /// These options with list numbers shown as the source has them.
    #[must_use]
    pub fn with_source_numbers(mut self) -> Self {
        self.keeps_source_numbers = true;
        self
    }

    /// These options with a blank line between blocks only where the source
    /// has one.
    #[must_use]
    pub fn with_source_spacing(mut self) -> Self {
        self.keeps_source_spacing = true;
        self
    }

    /// These options with square corners on code frames.
    #[must_use]
    pub fn with_square_corners(mut self) -> Self {
        self.square_corners = true;
        self
    }

    /// These options with each link's address shown after its text.
    #[must_use]
    pub fn with_link_targets(mut self) -> Self {
        self.shows_link_targets = true;
        self
    }
}
