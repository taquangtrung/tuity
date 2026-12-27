//! Code highlighted by its language, with TextMate grammars, those bundled
//! with `syntactic` or an app's own.

use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::{fmt, iter};

use thiserror::Error;

use syntactic::{
    HIGHLIGHT_NAMES, Highlighter, Languages, Registry, Token, TokenizedText, Tokenizer,
};

use super::sanitize::{SanitizeOptions, sanitize_from};
use super::styled::{Line, Span, Text};
use crate::style::{Attributes, Role, Style, Theme};

// ========================================================================
// Constants
// ========================================================================

/// What a custom role that styles a highlight name starts with.
const ROLE_PREFIX: &str = "syntax.";

/// The style of each highlight name a theme sets no style for. A name takes
/// its longest dotted prefix here, as `keyword.control` does `keyword`; one
/// with none, as `variable`, is drawn as the code around it.
const DEFAULT_STYLES: [(&str, DefaultStyle); 21] = [
    ("comment", DefaultStyle::Role(Role::Dim)),
    ("constant", DefaultStyle::Role(Role::Warning)),
    ("diff.delta", DefaultStyle::Role(Role::Warning)),
    ("diff.minus", DefaultStyle::Role(Role::Error)),
    ("diff.plus", DefaultStyle::Role(Role::Success)),
    ("escape", DefaultStyle::Role(Role::Info)),
    ("function", DefaultStyle::Role(Role::Info)),
    ("keyword", DefaultStyle::Role(Role::Accent)),
    ("markup.bold", DefaultStyle::Attributes(Attributes::BOLD)),
    ("markup.heading", DefaultStyle::Role(Role::Title)),
    (
        "markup.italic",
        DefaultStyle::Attributes(Attributes::ITALIC),
    ),
    ("markup.link", DefaultStyle::Role(Role::Link)),
    ("markup.list", DefaultStyle::Role(Role::Accent)),
    ("markup.quote", DefaultStyle::Role(Role::Dim)),
    ("markup.raw", DefaultStyle::Role(Role::Info)),
    (
        "markup.strikethrough",
        DefaultStyle::Attributes(Attributes::STRIKE),
    ),
    ("number", DefaultStyle::Role(Role::Warning)),
    ("string", DefaultStyle::Role(Role::Success)),
    ("tag", DefaultStyle::Role(Role::Info)),
    ("type", DefaultStyle::Role(Role::Title)),
    (
        "variable.parameter",
        DefaultStyle::Attributes(Attributes::ITALIC),
    ),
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
    /// Resolves tokens' scopes to an index into [`HIGHLIGHT_NAMES`].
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

/// The bytes of each piece of a line, and its style.
pub(crate) type StyledRanges = Vec<(Range<usize>, Style)>;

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
    /// The spans of its leading lines, as many as were asked for.
    spans: Vec<Vec<Span>>,
    /// The styled bytes of its leading lines, `None` for one not asked for.
    styled: Vec<Option<StyledRanges>>,
    /// The style of each of [`HIGHLIGHT_NAMES`].
    styles: Vec<Style>,
    /// The lines with their tokens, re-tokenized only where they changed.
    text: TokenizedText,
}

/// Which kept block a text may take over, changing it, rather than be read
/// from its start.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Reuse {
    /// One with any line the same: the text is edited in place.
    Edited,
    /// One it has most of the leading lines of: the text only grows. Two
    /// texts alike, as the sides of a diff, are then each kept.
    Grown,
}

/// How a highlight name is drawn when the theme sets no style for it.
#[derive(Clone, Copy)]
enum DefaultStyle {
    /// In the code's own colours, with attributes added.
    Attributes(Attributes),
    /// As a role.
    Role(Role),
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
        Self {
            highlighter: Highlighter::new(HIGHLIGHT_NAMES),
            languages: Languages::builtin(),
            registry,
            kept: Mutex::new(Kept::default()),
        }
    }

    /// `code`, written in `language` (an id, alias, or file extension), in
    /// `theme`'s styles, a line of text per line of code; plain when no
    /// grammar knows the language. Tabs are expanded and control characters
    /// made visible.
    pub fn render(&self, code: &str, language: &str, theme: &Theme) -> Text {
        let code = code.strip_suffix('\n').unwrap_or(code);
        let lines: Vec<&str> = code.split('\n').collect();
        let spans = self
            .highlight(language, &lines, Style::new(), theme)
            .unwrap_or_else(|| {
                let options = SanitizeOptions::default();
                let clean = |line: &&str| sanitize_from(line, 0, options).0.into_owned();
                let plain = lines.iter().map(|line| vec![Span::raw(clean(line))]);
                plain.collect()
            });
        let text = theme.style(Role::Text);
        let lines = spans.into_iter().map(|spans| {
            let spans = spans.into_iter().filter(|span| !span.content.is_empty());
            Line::new(spans.collect()).with_style(text)
        });
        Text::new(lines.collect())
    }

    /// The language of the file at `path`, told from its name, as
    /// [`SyntaxHighlighter::render`] takes it; `None` for a file of no
    /// language known.
    pub fn language_of(&self, path: impl AsRef<Path>) -> Option<&str> {
        let language = self.languages.detect(path, "")?;
        Some(language.id.as_str())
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
        self.with_block(language, code, Reuse::Grown, base, theme, |block| {
            for index in block.spans.len()..block.text.len() {
                let (line, tokens) = (block.text.text(index), block.text.tokens(index));
                let spans = self.line_spans(line, tokens, base, &block.styles);
                block.spans.push(spans);
            }
            block.spans.clone()
        })
    }

    /// The bytes of each piece of the lines `wanted` of `code`, written in
    /// `language`, and its style to lay over the text's own; `None` when no
    /// grammar knows `language`.
    pub(crate) fn styled_ranges(
        &self,
        language: &str,
        code: &[&str],
        reuse: Reuse,
        wanted: Range<usize>,
        theme: &Theme,
    ) -> Option<Vec<StyledRanges>> {
        self.with_block(language, code, reuse, Style::new(), theme, |block| {
            let wanted = wanted.start..wanted.end.min(block.text.len());
            let HighlightedBlock {
                styled,
                styles,
                text,
                ..
            } = block;
            styled.resize(styled.len().max(wanted.end), None);
            let lines = wanted.map(|index| {
                let line = styled[index].get_or_insert_with(|| {
                    let mut pieces = StyledRanges::new();
                    for token in text.tokens(index) {
                        let style = self.token_style(token, Style::new(), styles);
                        match pieces.last_mut() {
                            Some((bytes, last)) if *last == style => bytes.end = token.end,
                            Some(_) | None => pieces.push((token.start..token.end, style)),
                        }
                    }
                    pieces
                });
                line.clone()
            });
            lines.collect()
        })
    }

    /// What `read` makes of `code` written in `language` and tokenized,
    /// from the block kept that shares most with it; `None` when no grammar
    /// knows `language`.
    fn with_block<T>(
        &self,
        language: &str,
        code: &[&str],
        reuse: Reuse,
        base: Style,
        theme: &Theme,
        read: impl FnOnce(&mut HighlightedBlock) -> T,
    ) -> Option<T> {
        let scope = self.scope(language)?;
        let custom: Vec<(&str, Style)> = theme.custom_styles_under(ROLE_PREFIX).collect();
        let styles: Vec<Style> = HIGHLIGHT_NAMES
            .iter()
            .map(|name| base.patch(name_style(name, &custom, theme)))
            .collect();
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let Kept { blocks, tokenizers } = &mut *kept;
        let tokenizer = tokenizers
            .entry(scope.clone())
            .or_insert_with(|| self.registry.grammar(&scope).ok().map(Tokenizer::new))
            .as_mut()?;
        let mut block = take_block(blocks, scope, base, styles, code, reuse);
        let changed = block.text.update(tokenizer, code.iter().copied());
        block.spans.truncate(changed);
        block.styled.truncate(changed);
        let result = read(&mut block);
        blocks.push(block);
        if blocks.len() > KEPT_BLOCKS {
            blocks.remove(0);
        }
        Some(result)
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
                Span::styled(clean.into_owned(), self.token_style(token, base, styles))
            })
            .collect()
    }

    /// The style of `token`: its highlight name's of `styles`, or `base`.
    fn token_style(&self, token: &Token, base: Style, styles: &[Style]) -> Style {
        let name = self.highlighter.highlight(&token.scopes);
        name.map_or(base, |index| styles[index])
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

// Functions
// ========================================================================

/// The style of the highlight `name`: what the app set for it or its longest
/// prefix, in `custom`, else `theme`'s preset, else the default.
fn name_style(name: &str, custom: &[(&str, Style)], theme: &Theme) -> Style {
    let prefixes = || {
        iter::successors(Some(name), |name| {
            name.rsplit_once('.').map(|(prefix, _)| prefix)
        })
    };
    let set = |name: &str| {
        let (_, style) = custom.iter().find(|(known, _)| *known == name)?;
        Some(*style)
    };
    let default = |name: &str| {
        let (_, style) = DEFAULT_STYLES.iter().find(|(known, _)| *known == name)?;
        Some(match style {
            DefaultStyle::Attributes(attributes) => Style::new().with(*attributes),
            DefaultStyle::Role(role) => theme.style(*role),
        })
    };
    prefixes()
        .find_map(set)
        .or_else(|| prefixes().find_map(|name| theme.preset_syntax_style(name)))
        .or_else(|| prefixes().find_map(default))
        .unwrap_or_default()
}

/// The kept block of `blocks` sharing the most leading lines with `code`, or
/// else the most lines in the same place, taken out, when `reuse` allows one
/// highlighted with the same `scope`, `base`, and `styles`; otherwise a new,
/// empty block.
fn take_block(
    blocks: &mut Vec<HighlightedBlock>,
    scope: String,
    base: Style,
    styles: Vec<Style>,
    code: &[&str],
    reuse: Reuse,
) -> HighlightedBlock {
    let best_by = |count: fn(&HighlightedBlock, &[&str]) -> usize| {
        let alike = blocks.iter().enumerate().filter(|(_, block)| {
            block.scope == scope && block.base == base && block.styles == styles
        });
        alike
            .map(|(index, block)| (count(block, code), index))
            .filter(|(matching, _)| *matching > 0)
            .max()
    };
    let leading = best_by(leading_lines);
    let best = match reuse {
        Reuse::Edited => leading.or_else(|| best_by(lines_in_place)),
        Reuse::Grown => {
            leading.filter(|(matching, index)| 2 * matching >= blocks[*index].text.len())
        }
    };
    match best {
        Some((_, index)) => blocks.remove(index),
        None => HighlightedBlock {
            base,
            scope,
            spans: Vec::new(),
            styled: Vec::new(),
            styles,
            text: TokenizedText::new(),
        },
    }
}

/// The leading lines of `block` the same as those of `code`.
fn leading_lines(block: &HighlightedBlock, code: &[&str]) -> usize {
    let kept = (0..block.text.len()).map(|index| block.text.text(index));
    kept.zip(code)
        .take_while(|(kept, line)| kept == *line)
        .count()
}

/// The lines of `block` the same as those of `code` in the same place.
fn lines_in_place(block: &HighlightedBlock, code: &[&str]) -> usize {
    let kept = (0..block.text.len()).map(|index| block.text.text(index));
    kept.zip(code).filter(|(kept, line)| kept == *line).count()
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
    fn test_a_name_takes_the_nearest_style_the_app_set_before_any_default() {
        let color = |index| Style::new().fg(Color::Indexed(index));
        let source = "```rust\nfn f(x: u8) { let y = 1; if x {} }\n```";
        let theme = Theme::dark()
            .with_style(Role::Custom("syntax.keyword"), color(1))
            .with_style(Role::Custom("syntax.keyword.control"), color(2))
            .with_style(Role::Custom("syntax.variable"), color(3));
        assert_eq!(style_of(source, "fn", &theme), color(1));
        assert_eq!(style_of(source, "if", &theme), color(2));
        assert_eq!(style_of(source, "y", &theme), color(3));
    }

    #[test]
    fn test_numbers_constants_escapes_and_properties_differ() {
        let theme = Theme::dark();
        let source = "```js\nlet a = { key: true, n: 7, s: \"\\n\" };\n```";
        let styles = ["key", "true", "7", "\\n"].map(|part| style_of(source, part, &theme));
        for (index, style) in styles.iter().enumerate() {
            assert!(!styles[..index].contains(style), "{styles:?}");
        }
    }

    #[test]
    fn test_presets_colour_functions_apart_from_keywords() {
        for theme in [Theme::dark(), Theme::light()] {
            let source = "```rust\nfn go() {}\n```";
            let color = |part| style_of(source, part, &theme).fg;
            assert_ne!(color("go"), color("fn"));
        }
    }

    #[test]
    fn test_a_python_member_does_not_look_like_a_number() {
        let theme = Theme::dark();
        let source = "```python\nx = i.cost * 2\n```";
        assert_ne!(
            style_of(source, "cost", &theme),
            style_of(source, "2", &theme)
        );
    }

    #[test]
    fn test_markdown_source_shows_its_emphasis_quotes_and_lists() {
        let theme = Theme::dark();
        let text = HIGHLIGHTER.render("**b** *i*\n> q\n- item", "markdown", &theme);
        let style = |content: &str| {
            let mut spans = text.lines.iter().flat_map(|line| &line.spans);
            let span = spans.find(|span| span.content.contains(content));
            span.unwrap_or_else(|| panic!("no {content} in {text:?}"))
                .style
        };
        assert_eq!(style("b"), Style::new().with(Attributes::BOLD));
        assert_eq!(style("i"), Style::new().with(Attributes::ITALIC));
        assert_eq!(style("q"), theme.style(Role::Dim));
        assert_eq!(style("-"), theme.style(Role::Accent));
    }

    #[test]
    fn test_styled_lines_match_fresh_ones_after_edits_anywhere() {
        let theme = Theme::dark();
        let highlighter = SyntaxHighlighter::new();
        let edits: [&[&str]; 5] = [
            &["let a = 1;", "let b = 2;", "let c = 3;"],
            &["/* let a = 1;", "let b = 2;", "let c = 3;"],
            &["/* let a = 1;", "let b = 2; */", "let c = 3;"],
            &["let a = 1;", "let b = 2;"],
            &["", "let a = 1;", "let b = 2;", "let c = 3;"],
        ];
        for code in edits {
            let kept =
                highlighter.styled_ranges("rust", code, Reuse::Edited, 1..code.len(), &theme);
            let fresh = SyntaxHighlighter::new();
            let fresh = fresh.styled_ranges("rust", code, Reuse::Edited, 1..code.len(), &theme);
            assert_eq!(kept, fresh, "{code:?}");
        }
    }

    #[test]
    fn test_texts_alike_are_kept_apart_and_a_growing_one_in_place() {
        let theme = Theme::dark();
        let highlighter = SyntaxHighlighter::new();
        let kept = |code: &[&str], reuse| {
            highlighter.styled_ranges("rust", code, reuse, 0..code.len(), &theme);
            highlighter.kept.lock().expect("a lock").blocks.len()
        };
        let (old, new) = (["a", "b", "c", "d"], ["a", "B", "c", "d"]);
        assert_eq!(kept(&old, Reuse::Grown), 1);
        assert_eq!(kept(&new, Reuse::Grown), 2, "the other side of a diff");
        assert_eq!(kept(&old, Reuse::Grown), 2);
        assert_eq!(kept(&["a", "b", "c", "d", "e"], Reuse::Grown), 2);
        assert_eq!(kept(&["x", "B", "c", "d"], Reuse::Edited), 2);
    }

    #[test]
    fn test_render_keeps_every_line_and_draws_an_unknown_language_plain() {
        let theme = Theme::dark();
        let text = HIGHLIGHTER.render("fn f() {\n\n\tx\n}\n", "rs", &theme);
        assert_eq!(text.plain(), "fn f() {\n\n    x\n}");
        assert_eq!(text.lines[0].spans[0].style, theme.style(Role::Accent));
        let plain = HIGHLIGHTER.render("fn f", "nosuchlang", &theme);
        assert_eq!(plain.lines[0].spans, [Span::raw("fn f")]);
    }

    #[test]
    fn test_a_file_s_language_is_told_from_its_name() {
        assert_eq!(HIGHLIGHTER.language_of("src/main.rs"), Some("rust"));
        assert_eq!(HIGHLIGHTER.language_of("a/Makefile"), Some("makefile"));
        assert_eq!(HIGHLIGHTER.language_of("notes.nosuch"), None);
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
