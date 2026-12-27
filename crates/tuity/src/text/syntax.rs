//! Code highlighted by its language, with TextMate grammars, those bundled
//! with `syntactic` or an app's own, for Markdown code blocks.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Mutex, PoisonError};

use thiserror::Error;

use syntactic::{Highlighter, Languages, Registry, Token, TokenizedText, Tokenizer};

use super::sanitize::{SanitizeOptions, sanitize_from};
use super::styled::Span;
use crate::style::{Role, Style, Theme};

// ========================================================================
// Constants
// ========================================================================

/// The styles code is highlighted in: each highlight name, the custom role
/// a theme overrides it with, and the role drawn when the theme does not,
/// if any.
/// A name styles its dotted children too, as `keyword` does
/// `keyword.control`; a token no name matches stays in the code's style.
const SYNTAX_STYLES: [SyntaxStyle; 15] = [
    SyntaxStyle::new("comment", "syntax.comment", Some(Role::Dim)),
    SyntaxStyle::new("constant", "syntax.constant", Some(Role::Warning)),
    SyntaxStyle::new("diff.minus", "syntax.diff.minus", Some(Role::Error)),
    SyntaxStyle::new("diff.plus", "syntax.diff.plus", Some(Role::Success)),
    SyntaxStyle::new("escape", "syntax.escape", Some(Role::Warning)),
    SyntaxStyle::new("function", "syntax.function", Some(Role::Info)),
    SyntaxStyle::new("keyword", "syntax.keyword", Some(Role::Accent)),
    SyntaxStyle::new("markup.heading", "syntax.markup.heading", Some(Role::Title)),
    SyntaxStyle::new("markup.link", "syntax.markup.link", Some(Role::Link)),
    SyntaxStyle::new("number", "syntax.number", Some(Role::Warning)),
    SyntaxStyle::new("operator", "syntax.operator", None),
    SyntaxStyle::new("punctuation", "syntax.punctuation", None),
    SyntaxStyle::new("string", "syntax.string", Some(Role::Success)),
    SyntaxStyle::new("tag", "syntax.tag", Some(Role::Info)),
    SyntaxStyle::new("type", "syntax.type", Some(Role::Title)),
];

/// The highlighted blocks kept for reuse: enough for every code block on
/// a screen, so a redraw or a resize finds them all.
const KEPT_BLOCKS: usize = 16;

// ========================================================================
// Data Structures
// ========================================================================

/// Highlights code by its language: a fence's language names it by id,
/// alias, or file extension (`rust`, `Rust`, `rs`). It holds its grammars
/// and a tokenizer per grammar used, so make one and share it.
///
/// It keeps the blocks it highlighted last, line by line: a block that grew
/// by appending, as streamed code does, tokenizes only its lines from the
/// first that changed, so a streamed token costs about the same in a long
/// block as in a short one.
pub struct SyntaxHighlighter {
    /// Resolves tokens' scopes to an index into [`SYNTAX_STYLES`].
    highlighter: Highlighter,
    /// The languages, to find a grammar's scope from a fence's language.
    languages: Languages,
    /// The grammars.
    registry: Registry,
    /// The tokenizers and blocks kept between calls.
    kept: Mutex<Kept>,
}

/// A grammar that could not be read.
#[derive(Debug, Error)]
#[error("grammar {index} could not be read")]
#[non_exhaustive]
pub struct GrammarError {
    /// Its place among those given, from 0.
    pub index: usize,
    /// What is wrong with it.
    source: syntactic::Error,
}

/// What highlighting keeps between calls, behind one lock.
#[derive(Default)]
struct Kept {
    /// The blocks highlighted last, least recently used first.
    blocks: Vec<HighlightedBlock>,
    /// A tokenizer per grammar scope used, `None` where it failed to
    /// compile, kept since compiled patterns are reused.
    tokenizers: HashMap<String, Option<Tokenizer>>,
}

/// A block highlighted recently, and what it was highlighted with.
struct HighlightedBlock {
    /// The style of code no highlight name matches.
    base: Style,
    /// The grammar scope.
    scope: String,
    /// Each line's spans, top first.
    spans: Vec<Vec<Span>>,
    /// The style of each of [`SYNTAX_STYLES`].
    styles: Vec<Style>,
    /// The lines with their tokens, re-tokenized only where they changed.
    text: TokenizedText,
}

/// How one highlight name is styled.
struct SyntaxStyle {
    /// The role drawn when the theme does not set [`SyntaxStyle::role`], or
    /// `None` for the code's own style.
    fallback: Option<Role>,
    /// The highlight name.
    name: &'static str,
    /// The custom role a theme sets the name's style with.
    role: &'static str,
}

// ========================================================================
// SyntaxHighlighter Implementations
// ========================================================================

impl SyntaxHighlighter {
    /// A highlighter with every bundled grammar, each read and compiled
    /// the first time a block of its language is highlighted, so make one
    /// per app and share it.
    #[cfg(feature = "syntax")]
    pub fn new() -> Self {
        Self::with_registry(Registry::bundled())
    }

    /// A highlighter with only `grammars`, each the text of a TextMate
    /// grammar in JSON (a `.tmLanguage.json`). A fence's language finds one
    /// by its usual scope, as `rust` does `source.rust`; code in a language
    /// with no grammar here draws plain.
    ///
    /// # Errors
    ///
    /// When a grammar is not valid JSON, or names no scope.
    pub fn with_grammars(
        grammars: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> Result<Self, GrammarError> {
        let mut registry = Registry::new();
        for (index, grammar) in grammars.into_iter().enumerate() {
            registry
                .add_json(grammar.as_ref())
                .map_err(|source| GrammarError { index, source })?;
        }
        Ok(Self::with_registry(registry))
    }

    /// A highlighter with the grammars of `registry`.
    fn with_registry(registry: Registry) -> Self {
        let names: Vec<&str> = SYNTAX_STYLES.iter().map(|style| style.name).collect();
        Self {
            highlighter: Highlighter::new(&names),
            languages: Languages::builtin(),
            registry,
            kept: Mutex::new(Kept::default()),
        }
    }

    /// The spans of each line of `code` written in `language`, in `base`
    /// laid under `theme`'s syntax styles, tabs and control characters
    /// sanitized; `None` when no grammar knows `language`.
    pub(crate) fn highlight(
        &self,
        language: &str,
        code: &[&str],
        base: Style,
        theme: &Theme,
    ) -> Option<Vec<Vec<Span>>> {
        let scope = self.scope(language)?;
        let styles: Vec<Style> = SYNTAX_STYLES
            .iter()
            .map(|style| base.patch(style.style(theme)))
            .collect();
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let Kept { blocks, tokenizers } = &mut *kept;
        let tokenizer = tokenizers
            .entry(scope.clone())
            .or_insert_with(|| self.registry.grammar(&scope).ok().map(Tokenizer::new))
            .as_mut()?;
        let mut block = take_block(blocks, scope, base, styles, code);
        let changed = block.text.update(tokenizer, code.iter().copied());
        block.spans.truncate(changed);
        for index in changed..block.text.len() {
            let (line, tokens) = (block.text.text(index), block.text.tokens(index));
            let spans = self.line_spans(line, tokens, base, &block.styles);
            block.spans.push(spans);
        }
        let spans = block.spans.clone();
        blocks.push(block);
        if blocks.len() > KEPT_BLOCKS {
            blocks.remove(0);
        }
        Some(spans)
    }

    /// The spans of `line` cut at its `tokens`, each in its highlight
    /// name's style of `styles`, else in `base`, sanitized.
    fn line_spans(&self, line: &str, tokens: &[Token], base: Style, styles: &[Style]) -> Vec<Span> {
        let options = SanitizeOptions::default();
        let mut column = 0;
        tokens
            .iter()
            .map(|token| {
                let (clean, end) = sanitize_from(&line[token.start..token.end], column, options);
                column = end;
                let style = self
                    .highlighter
                    .highlight(&token.scopes)
                    .map_or(base, |index| styles[index]);
                Span::styled(clean.into_owned(), style)
            })
            .collect()
    }

    /// Forgets the blocks kept, so the next call highlights from scratch.
    #[cfg(all(test, feature = "syntax"))]
    fn forget_blocks(&self) {
        self.kept
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .blocks
            .clear();
    }

    /// The grammar scope of `language`: a language with it as id or alias,
    /// else one with it as a file extension.
    fn scope(&self, language: &str) -> Option<String> {
        self.languages.find(language)?.scope.clone()
    }
}

#[cfg(feature = "syntax")]
impl Default for SyntaxHighlighter {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for SyntaxHighlighter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SyntaxHighlighter").finish_non_exhaustive()
    }
}

// ========================================================================
// SyntaxStyle Implementations
// ========================================================================

impl SyntaxStyle {
    /// The highlight `name`, set by the custom `role`, else in `fallback`.
    const fn new(name: &'static str, role: &'static str, fallback: Option<Role>) -> Self {
        Self {
            fallback,
            name,
            role,
        }
    }

    /// The style `theme` lays over the code's own for the name.
    fn style(&self, theme: &Theme) -> Style {
        let fallback = || self.fallback.map(|role| theme.style(role));
        theme
            .custom_style(self.role)
            .or_else(fallback)
            .unwrap_or_default()
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The kept block of `blocks` sharing the most leading lines with `code`,
/// taken out, when one was highlighted with the same `scope`, `base`, and
/// `styles`; otherwise a new, empty block.
fn take_block(
    blocks: &mut Vec<HighlightedBlock>,
    scope: String,
    base: Style,
    styles: Vec<Style>,
    code: &[&str],
) -> HighlightedBlock {
    let best = blocks
        .iter()
        .enumerate()
        .filter(|(_, block)| block.scope == scope && block.base == base && block.styles == styles)
        .map(|(index, block)| (matching_lines(block, code), index))
        .filter(|(matching, _)| *matching > 0)
        .max();
    match best {
        Some((_, index)) => blocks.remove(index),
        None => HighlightedBlock {
            base,
            scope,
            spans: Vec::new(),
            styles,
            text: TokenizedText::new(),
        },
    }
}

/// The leading lines of `block` the same as those of `code`.
fn matching_lines(block: &HighlightedBlock, code: &[&str]) -> usize {
    let kept = (0..block.text.len()).map(|index| block.text.text(index));
    kept.zip(code)
        .take_while(|(kept, line)| kept == *line)
        .count()
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "syntax"))]
mod tests {
    use std::sync::LazyLock;

    use proptest::prelude::*;

    use super::*;
    use crate::style::Color;
    use crate::text::render_markdown_highlighted;

    /// One highlighter for every test, so each grammar is compiled once.
    static HIGHLIGHTER: LazyLock<SyntaxHighlighter> = LazyLock::new(SyntaxHighlighter::new);

    /// The style of the span `content` in `markdown` rendered with `theme`.
    fn style_of(markdown: &str, content: &str, theme: &Theme) -> Style {
        let text = render_markdown_highlighted(markdown, 80, theme, &HIGHLIGHTER);
        let spans = text.lines.into_iter().flat_map(|line| line.spans);
        spans
            .into_iter()
            .find(|span| span.content == content)
            .unwrap_or_else(|| panic!("no span {content:?}"))
            .style
    }

    #[test]
    fn test_rust_fence_styles_keywords_strings_and_comments_by_role() {
        let theme = Theme::dark();
        let source = "```rust\nfn main() { let s = \"hi\"; } // done\n```";
        assert_eq!(style_of(source, "fn", &theme), theme.style(Role::Accent));
        assert_eq!(style_of(source, "hi", &theme), theme.style(Role::Success));
        assert_eq!(style_of(source, " done", &theme), theme.style(Role::Dim));
    }

    #[test]
    fn test_fence_language_resolves_by_alias_and_extension() {
        let theme = Theme::dark();
        let keyword = theme.style(Role::Accent);
        assert_eq!(style_of("```Rust\nfn f() {}\n```", "fn", &theme), keyword);
        assert_eq!(style_of("```rs\nfn f() {}\n```", "fn", &theme), keyword);
        assert_eq!(
            style_of("```py\ndef f(): pass\n```", "def", &theme),
            keyword
        );
    }

    #[test]
    fn test_unknown_language_and_bare_fence_keep_the_code_style() {
        let theme = Theme::dark();
        let code = theme.style(Role::Info);
        assert_eq!(style_of("```nosuchlang\nfn f\n```", "fn f", &theme), code);
        assert_eq!(style_of("```\nfn f\n```", "fn f", &theme), code);
    }

    #[test]
    fn test_custom_syntax_role_overrides_the_fallback() {
        let pink = Style::new().fg(Color::Indexed(13));
        let theme = Theme::dark().with_style(Role::Custom("syntax.keyword"), pink);
        assert_eq!(style_of("```rust\nfn f() {}\n```", "fn", &theme), pink);
    }

    #[test]
    fn test_only_the_grammars_given_highlight() {
        let grammar = r#"{"scopeName": "source.rust",
            "patterns": [{"match": "\\bfn\\b", "name": "keyword.other.rust"}]}"#;
        let highlighter = SyntaxHighlighter::with_grammars([grammar]).expect("a grammar");
        let theme = Theme::dark();
        let base = Style::new();
        let spans = highlighter.highlight("rs", &["fn f"], base, &theme);
        let spans = spans.expect("the grammar given");
        assert_eq!(spans[0][0], Span::styled("fn", theme.style(Role::Accent)));
        assert_eq!(
            highlighter.highlight("python", &["def"], base, &theme),
            None
        );
        let error = SyntaxHighlighter::with_grammars([grammar, "{}"]).expect_err("no scope");
        assert_eq!(error.index, 1);
    }

    #[test]
    fn test_operators_and_brackets_are_plain_until_the_theme_sets_them() {
        let source = "```rust\nlet x = f(1);\n```";
        let plain = Theme::dark();
        assert_eq!(style_of(source, "=", &plain), plain.style(Role::Text));
        assert_eq!(style_of(source, "(", &plain), plain.style(Role::Text));
        let color = |index| Style::new().fg(Color::Indexed(index));
        let theme = plain
            .with_style(Role::Custom("syntax.operator"), color(1))
            .with_style(Role::Custom("syntax.punctuation"), color(2));
        assert_eq!(style_of(source, "=", &theme), color(1));
        assert_eq!(style_of(source, "(", &theme), color(2));
    }

    #[test]
    fn test_state_carries_a_block_comment_across_lines() {
        let theme = Theme::dark();
        let source = "```rust\n/* open\nstill comment */ fn f() {}\n```";
        assert_eq!(
            style_of(source, "still comment ", &theme),
            theme.style(Role::Dim)
        );
        assert_eq!(style_of(source, "fn", &theme), theme.style(Role::Accent));
    }

    /// Pieces of Rust a streamed block is built from: comments and strings
    /// that run across lines, so a line's start state matters.
    const RUST_PIECES: [&str; 8] = [
        "fn f() {\n",
        "    let s = \"a\n b\";\n",
        "/* open\n",
        "still */ 42\n",
        "}\n",
        "// note\n",
        "let r = r#\"raw\n\"#;\n",
        "\tx += 1;\n",
    ];

    /// The highlighted lines of `code` in Rust, through the shared cache.
    fn highlight_rust(code: &str) -> Vec<Vec<Span>> {
        let lines: Vec<&str> = code.split('\n').collect();
        HIGHLIGHTER
            .highlight("rust", &lines, Style::new(), &Theme::dark())
            .expect("a Rust grammar")
    }

    proptest! {
        #[test]
        fn test_block_highlighted_as_it_streams_matches_one_highlighted_at_once(
            picks in prop::collection::vec(0..RUST_PIECES.len(), 1..10),
            cuts in prop::collection::vec(any::<prop::sample::Index>(), 0..6),
        ) {
            let code: String = picks.iter().map(|pick| RUST_PIECES[*pick]).collect();
            let mut ends: Vec<usize> = cuts.iter().map(|cut| cut.index(code.len() + 1)).collect();
            ends.sort_unstable();
            ends.push(code.len());
            let mut streamed = Vec::new();
            for end in ends.into_iter().filter(|end| code.is_char_boundary(*end)) {
                streamed = highlight_rust(&code[..end]);
                highlight_rust("fn other() {}\nlet y = 2;");
            }
            HIGHLIGHTER.forget_blocks();
            prop_assert_eq!(streamed, highlight_rust(&code));
        }
    }

    #[test]
    fn test_kept_block_is_not_reused_under_another_theme() {
        let source = "```rust\nfn f() {}\n```";
        let dark = Theme::dark();
        assert_eq!(style_of(source, "fn", &dark), dark.style(Role::Accent));
        let pink = Style::new().fg(Color::Indexed(13));
        let themed = Theme::dark().with_style(Role::Custom("syntax.keyword"), pink);
        assert_eq!(style_of(source, "fn", &themed), pink);
    }

    #[test]
    fn test_tabs_expand_to_tab_stops_across_tokens() {
        let text = render_markdown_highlighted(
            "```rust\nlet\tx = 1;\n```",
            80,
            &Theme::dark(),
            &HIGHLIGHTER,
        );
        assert_eq!(text.plain(), "let x = 1;");
    }
}
