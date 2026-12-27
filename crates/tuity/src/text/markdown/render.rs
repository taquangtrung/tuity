//! Markdown rendered into styled [`Text`] for a transcript block, with list
//! and quote rows wrapping under their markers.

use std::borrow::Cow;
use std::mem;
use std::ops::Range;
use std::sync::Arc;

use pulldown_cmark::{BrokenLink, CowStr, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use super::EXTENSIONS;
use super::blocks::{MarkdownBlocks, QUOTE_MARK, follows_blank_line};
use super::code::{CodeBlock, CodeLook};
use super::math::{math_lines, superscript};
use super::options::MarkdownOptions;
use super::parts::{
    CODE_ROLE, FRAME_PART, HEADING_ROLE, RULE, RULE_ROLE, part_style, spans_width, trim_end,
};
use super::table::Table;
use super::tex_marks::{DISPLAY_MARK, INLINE_MARK, JoinedMath, with_dollars};
use crate::style::{Attributes, Role, Style, Theme};
use crate::text::sanitize::{SanitizeOptions, sanitize};
#[cfg(feature = "syntax-core")]
use crate::text::syntax::SyntaxHighlighter;
use crate::text::width::width;
use crate::text::{Line, Prefix, Span, Text};

// ========================================================================
// Constants
// ========================================================================

/// The marker of an unordered list item.
const BULLET: &str = "• ";

/// What follows the number of an ordered list item.
const ORDERED_SUFFIX: &str = ". ";

/// The bar before each row of a block quote or of framed code.
const BAR: &str = "│ ";

/// The character that underlines a level 2 heading and draws a rule, and the
/// fewest of them a rule takes.
const DASH: char = '-';
const MIN_RULE_DASHES: usize = 3;

/// The indent that makes text a code block in CommonMark.
const CODE_INDENT: &str = "    ";

/// The marker of a task list item that is done.
const TASK_DONE: &str = "[x] ";

/// The marker of a task list item that is open.
const TASK_OPEN: &str = "[ ] ";

/// The character a heading's level is shown in, once per level.
const HEADING_MARK: char = '#';

/// The fewest columns a rule takes when its prefixes fill the width.
const MIN_RULE_WIDTH: u16 = 1;

/// The custom role a theme sets inline code apart from code blocks with.
const INLINE_CODE_PART: &str = "markdown.inline_code";

/// The custom role a theme sets math apart from inline code with.
const MATH_PART: &str = "markdown.math";

/// The indent of math on lines of its own, never copied.
const MATH_INDENT: &str = "  ";

/// The role of a numbered footnote's mark, and the custom role a theme sets
/// it apart with.
const FOOTNOTE_ROLE: Role = Role::Accent;
const FOOTNOTE_PART: &str = "markdown.footnote";

/// The custom role a theme styles each heading level with, level 1 first.
const HEADING_PARTS: [&str; 6] = [
    "markdown.heading.1",
    "markdown.heading.2",
    "markdown.heading.3",
    "markdown.heading.4",
    "markdown.heading.5",
    "markdown.heading.6",
];

/// The custom role a theme lays under quoted text with.
const QUOTE_PART: &str = "markdown.quote";

/// The role of list and task markers.
const MARKER_ROLE: Role = Role::Accent;

/// The custom role a theme sets quote bars apart from other rules with.
const QUOTE_BAR_PART: &str = "markdown.quote_bar";

/// The role of a link's address, shown after its text.
const ADDRESS_ROLE: Role = Role::Dim;

/// What the target of a link to an email address starts with.
const MAIL_SCHEME: &str = "mailto:";

/// The role of HTML, shown as written.
const HTML_ROLE: Role = Role::Dim;

/// The custom role a theme sets HTML apart from other dim text with.
const HTML_PART: &str = "markdown.html";

// ========================================================================
// Data Structures
// ========================================================================

/// The state of one render: the blocks open around the current event,
/// the inline run being built, and the lines built so far.
struct Renderer<'t> {
    /// The blocks the source is one of, whose addresses its links may name,
    /// or `None` when it is all there is.
    blocks: Option<&'t MarkdownBlocks>,
    /// The open code block, or `None` outside one.
    code: Option<CodeBlock>,
    /// The open list items and block quotes, outermost first.
    containers: Vec<Container>,
    /// The dashes under the open heading, when it is text above a rule.
    dashes: Option<usize>,
    /// The spans of the paragraph, heading, or cell being built.
    inline: Vec<Span>,
    /// Highlights code blocks whose fence names a language, if set.
    #[cfg(feature = "syntax-core")]
    highlighter: Option<&'t SyntaxHighlighter>,
    /// The lines built so far.
    lines: Vec<Line>,
    /// The open links, innermost last.
    links: Vec<OpenLink>,
    /// The next number of each open list, `None` for an unordered one.
    lists: Vec<Option<u64>>,
    /// How it renders, but for the highlighter, which may come alone.
    options: &'t MarkdownOptions,
    /// A blank line owed before the next block, under the containers
    /// that were open when the last block ended.
    pending_gap: Option<usize>,
    /// The Markdown rendered.
    source: &'t str,
    /// The styles of the open quotes and inline tags, innermost last.
    styles: Vec<Style>,
    /// The open table, or `None` outside one.
    table: Option<Table>,
    /// The theme the styles come from.
    theme: &'t Theme,
    /// The width the block is rendered at.
    width: u16,
}

/// A link whose text is being built.
struct OpenLink {
    /// The index of its first span in the inline run.
    start: usize,
    /// Its address.
    target: Arc<str>,
}

/// A block that puts a prefix before every row inside it.
enum Container {
    /// Framed code, a bar before every row.
    Frame,
    /// A list item, its marker shown once and then its indent.
    Item(Item),
    /// A block quote, a bar before every row.
    Quote,
}

/// An open list item.
struct Item {
    /// The columns its marker takes, which its later rows are indented by.
    indent: usize,
    /// The marker, until its first row takes it.
    marker: Option<String>,
}

// ========================================================================
// Renderer Implementations
// ========================================================================

impl<'t> Renderer<'t> {
    /// A render of `source` at `width` in `theme`'s styles, as `options` ask.
    fn new(source: &'t str, width: u16, theme: &'t Theme, options: &'t MarkdownOptions) -> Self {
        Self {
            blocks: None,
            code: None,
            containers: Vec::new(),
            dashes: None,
            inline: Vec::new(),
            #[cfg(feature = "syntax-core")]
            highlighter: options.highlighter.as_deref(),
            lines: Vec::new(),
            links: Vec::new(),
            lists: Vec::new(),
            options,
            pending_gap: None,
            source,
            styles: Vec::new(),
            table: None,
            theme,
            width,
        }
    }

    // --------------------------------------------------------------------
    // Events
    // --------------------------------------------------------------------

    /// Applies one parser event, read from the bytes `range` of the source.
    fn apply(&mut self, event: Event<'_>, range: &Range<usize>) {
        if starts_block(&event) {
            self.space_block(range.start);
        }
        match event {
            Event::Start(tag) => self.open(tag, range),
            Event::End(tag) => self.close(tag),
            Event::Text(text) => self.push_text(&text),
            Event::DisplayMath(tex) => {
                // `\(` is read as `$$` is, though it marks inline math.
                let is_inline = self.source[range.start..].starts_with(INLINE_MARK);
                self.push_math(&tex, range, !is_inline);
            }
            Event::InlineMath(tex) => self.push_math(&tex, range, false),
            // A break after math on lines of its own is that of the line.
            Event::SoftBreak if self.inline.is_empty() => {}
            Event::Code(code) => {
                let code_style = part_style(self.theme, INLINE_CODE_PART, CODE_ROLE);
                let style = self.style().patch(code_style);
                self.push_span(&code, style);
            }
            Event::Html(html) | Event::InlineHtml(html) => {
                let style = self
                    .style()
                    .patch(part_style(self.theme, HTML_PART, HTML_ROLE));
                self.push_span(&html, style);
            }
            Event::FootnoteReference(label) => {
                let style = match raised_number(&label) {
                    Some(_) => part_style(self.theme, FOOTNOTE_PART, FOOTNOTE_ROLE),
                    None => Style::new(),
                };
                let style = self.style().patch(style);
                self.push_span(&footnote_mark(&label), style);
            }
            Event::SoftBreak => {
                let style = self.style();
                let shown = match self.options.keeps_line_breaks {
                    true => "\n",
                    false => " ",
                };
                self.push_span(shown, style);
            }
            Event::HardBreak => {
                let style = self.style();
                self.push_span("\n", style);
            }
            Event::Rule => self.push_rule(),
            Event::TaskListMarker(done) => {
                let marker = if done { TASK_DONE } else { TASK_OPEN };
                let style = self.theme.style(MARKER_ROLE);
                self.push_span(marker, style);
            }
        }
    }

    /// Opens the block or inline `tag`, read from the bytes `range`.
    fn open(&mut self, tag: Tag<'_>, range: &Range<usize>) {
        match tag {
            Tag::Heading { level, .. } => {
                if self.options.dashes_are_rules {
                    self.dashes = underline_dashes(&self.source[range.clone()]);
                }
                if self.dashes.is_some() {
                    self.styles.push(Style::new());
                    return;
                }
                let depth = heading_depth(level);
                let title = part_style(self.theme, HEADING_PARTS[depth - 1], HEADING_ROLE);
                self.styles.push(title);
                if !self.options.hides_heading_marks {
                    let mark = HEADING_MARK.to_string().repeat(depth);
                    self.push_span(&format!("{mark} "), title);
                }
            }
            Tag::BlockQuote(_) => {
                self.flush_inline();
                self.containers.push(Container::Quote);
                let quoted = self.theme.custom_style(QUOTE_PART);
                self.styles.push(quoted.unwrap_or_default());
            }
            Tag::CodeBlock(kind) => {
                self.flush_inline();
                self.code = Some(CodeBlock::new(&kind, self.options));
            }
            Tag::List(start) => {
                self.flush_inline();
                self.lists.push(start);
            }
            Tag::Item => self.open_item(range),
            Tag::FootnoteDefinition(label) => {
                self.flush_inline();
                self.push_item(format!("{} ", footnote_mark(&label)));
            }
            Tag::Table(alignments) => {
                self.flush_inline();
                self.table = Some(Table::new(alignments));
            }
            Tag::TableHead | Tag::TableRow => {
                if let Some(table) = &mut self.table {
                    table.start_row();
                }
            }
            Tag::Emphasis => self.styles.push(Style::new().with(Attributes::ITALIC)),
            Tag::Strong => self.styles.push(Style::new().with(Attributes::BOLD)),
            Tag::Strikethrough => self.styles.push(Style::new().with(Attributes::STRIKE)),
            Tag::Superscript | Tag::Subscript => self.styles.push(Style::new()),
            Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. } => {
                self.links.push(OpenLink {
                    start: self.inline.len(),
                    target: Arc::from(sanitize(&dest_url, SanitizeOptions::default())),
                });
            }
            Tag::Paragraph
            | Tag::HtmlBlock
            | Tag::TableCell
            | Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::MetadataBlock(_) => {}
        }
    }

    /// Closes the block or inline `tag`.
    fn close(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph | TagEnd::HtmlBlock | TagEnd::DefinitionListTitle => {
                self.end_block();
            }
            TagEnd::Heading(_) => {
                self.styles.pop();
                self.close_heading();
            }
            TagEnd::BlockQuote(_) => {
                self.flush_inline();
                self.styles.pop();
                self.containers.pop();
                self.owe_gap();
            }
            TagEnd::CodeBlock => self.close_code(),
            TagEnd::List(_) => {
                self.lists.pop();
                if self.lists.is_empty() {
                    self.owe_gap();
                }
            }
            TagEnd::Item => self.close_item(),
            TagEnd::FootnoteDefinition => {
                self.close_item();
                self.owe_gap();
            }
            TagEnd::Table => self.close_table(),
            TagEnd::TableHead => {
                if let Some(table) = &mut self.table {
                    table.end_head();
                }
            }
            TagEnd::TableCell => {
                let cell = mem::take(&mut self.inline);
                if let Some(table) = &mut self.table {
                    table.push_cell(cell);
                }
            }
            TagEnd::Emphasis
            | TagEnd::Strong
            | TagEnd::Strikethrough
            | TagEnd::Superscript
            | TagEnd::Subscript => {
                self.styles.pop();
            }
            TagEnd::Link | TagEnd::Image => self.close_link(),
            TagEnd::TableRow
            | TagEnd::DefinitionList
            | TagEnd::DefinitionListDefinition
            | TagEnd::MetadataBlock(_) => {}
        }
    }

    /// Closes a heading, or the text above a rule and the rule; fewer dashes
    /// than a rule takes are shown as written.
    fn close_heading(&mut self) {
        let dashes = self.dashes.take();
        if let Some(count) = dashes.filter(|count| *count < MIN_RULE_DASHES) {
            let style = self.style();
            self.push_span(&format!("\n{}", DASH.to_string().repeat(count)), style);
        }
        self.end_block();
        if dashes.is_some_and(|count| count >= MIN_RULE_DASHES) {
            self.push_rule();
        }
    }

    /// Closes a link, its address after its text when that is asked for and
    /// the text does not already show it.
    fn close_link(&mut self) {
        if self.options.shows_link_targets
            && let Some(OpenLink { start, target }) = self.links.last()
        {
            let spans = self.inline.get(*start..).unwrap_or_default();
            let text: String = spans.iter().map(|span| span.content.as_ref()).collect();
            let address = target.strip_prefix(MAIL_SCHEME).unwrap_or(target);
            if !address.is_empty() && text != address && text != **target {
                let shown = format!(" ({address})");
                let style = self.style().patch(self.theme.style(ADDRESS_ROLE));
                self.push_span(&shown, style);
            }
        }
        self.links.pop();
    }

    /// Opens the list item at the bytes `range`, numbered when its list is
    /// ordered.
    fn open_item(&mut self, range: &Range<usize>) {
        self.flush_inline();
        let marker = match self.lists.last_mut() {
            Some(Some(number)) => {
                let written = match self.options.keeps_source_numbers {
                    true => leading_digits(&self.source[range.clone()]),
                    false => "",
                };
                let marker = match written.is_empty() {
                    true => format!("{number}{ORDERED_SUFFIX}"),
                    false => format!("{written}{ORDERED_SUFFIX}"),
                };
                *number += 1;
                marker
            }
            Some(None) | None => BULLET.to_owned(),
        };
        self.push_item(marker);
    }

    /// Opens a container whose first row starts with `marker`.
    fn push_item(&mut self, marker: String) {
        let indent = width(&marker);
        self.containers.push(Container::Item(Item {
            indent,
            marker: Some(marker),
        }));
    }

    /// Closes a list item, showing its marker alone if nothing took it.
    fn close_item(&mut self) {
        self.flush_inline();
        if matches!(self.containers.last(), Some(Container::Item(item)) if item.marker.is_some()) {
            self.emit(Vec::new());
        }
        self.containers.pop();
    }

    /// Closes a code block: as text when it is indented text to show so,
    /// framed when that is asked for, else the language its fence names, if
    /// any, on a line of its own, then one line per line of its text.
    fn close_code(&mut self) {
        let Some(block) = self.code.take() else {
            return;
        };
        if block.is_text() {
            self.push_indented_text(block.text());
        } else if self.options.framed_code {
            self.push_framed_code(&block);
        } else {
            if let Some(label) = block.label_line(self.theme) {
                self.emit_line(label);
            }
            for spans in block.lines(&self.code_look()) {
                self.emit(spans);
            }
        }
        self.owe_gap();
    }

    /// How this render draws code blocks.
    fn code_look(&self) -> CodeLook<'t> {
        CodeLook {
            #[cfg(feature = "syntax-core")]
            highlighter: self.highlighter,
            options: self.options,
            theme: self.theme,
        }
    }

    /// Adds `block` inside a frame.
    fn push_framed_code(&mut self, block: &CodeBlock) {
        let look = self.code_look();
        let room = usize::from(self.content_width());
        self.emit_line(block.frame_top(room, &look));
        self.containers.push(Container::Frame);
        for line in block.framed_lines(&look) {
            self.emit_line(line);
        }
        self.containers.pop();
        self.emit_line(CodeBlock::frame_bottom(room, &look));
    }

    /// Adds `block`, indented text: each line on its own, under the indent
    /// the source gives it.
    fn push_indented_text(&mut self, block: &str) {
        for line in block.trim_end().split('\n') {
            let text = line.trim_start();
            let style = self.style();
            if !text.is_empty() {
                let extra = &line[..line.len() - text.len()];
                self.push_span(&format!("{CODE_INDENT}{extra}"), style);
            }
            let indent = Span::raw(" ".repeat(spans_width(&self.inline)));
            self.push_line_text(text);
            let line = Line::new(mem::take(&mut self.inline));
            self.emit_line(line.with_prefix(Prefix::new(Vec::new(), vec![indent])));
        }
    }

    /// Adds `text`, one line, to the inline run: its inline markup rendered
    /// when it reads as a paragraph, else as written, as for `- a`.
    fn push_line_text(&mut self, text: &str) {
        let events: Vec<Event<'_>> = parser(text, EXTENSIONS, self.blocks).collect();
        let [
            Event::Start(Tag::Paragraph),
            inline @ ..,
            Event::End(TagEnd::Paragraph),
        ] = &events[..]
        else {
            let style = self.style();
            self.push_span(text, style);
            return;
        };
        for event in inline {
            self.apply(event.clone(), &(0..0));
        }
    }

    /// Closes a table, fitted to the width the prefixes leave.
    fn close_table(&mut self) {
        let Some(table) = self.table.take() else {
            return;
        };
        for spans in table.lines(usize::from(self.content_width()), self.theme) {
            self.emit(spans);
        }
        self.owe_gap();
    }

    // --------------------------------------------------------------------
    // Building lines
    // --------------------------------------------------------------------

    /// The style of the open quotes and inline tags, innermost on top.
    fn style(&self) -> Style {
        self.styles
            .iter()
            .fold(Style::new(), |style, inner| style.patch(*inner))
    }

    /// Adds parser text to the open code block, or to the inline run.
    fn push_text(&mut self, text: &str) {
        match &mut self.code {
            Some(code) => code.push(text),
            None => {
                let style = self.style();
                self.push_span(text, style);
            }
        }
    }

    /// Adds `text` in `style` to the inline run, linked when a link is
    /// open. Control characters are sanitized; newlines are kept, to break
    /// the line.
    fn push_span(&mut self, text: &str, style: Style) {
        let options = SanitizeOptions::default();
        let parts: Vec<String> = text
            .split('\n')
            .map(|part| sanitize(part, options).into_owned())
            .collect();
        let mut span = Span::styled(parts.join("\n"), style);
        span.link = self.links.last().map(|link| Arc::clone(&link.target));
        self.inline.push(span);
    }

    /// Adds the math `tex`, read with its marks from the bytes `range`, to
    /// the inline run or, when `on_own_lines`, below it; as written when the
    /// marks are `$`, those of prices or variables.
    fn push_math(&mut self, tex: &str, range: &Range<usize>, on_own_lines: bool) {
        let marked = &self.source[range.start..];
        let is_marked = marked.starts_with(INLINE_MARK) || marked.starts_with(DISPLAY_MARK);
        if !is_marked && !stands_alone(self.source, range) {
            let style = self.style();
            self.push_span(&self.source[range.clone()], style);
            return;
        }
        let style = part_style(self.theme, MATH_PART, CODE_ROLE);
        let style = self.style().patch(style);
        let lines = math_lines(tex);
        if !on_own_lines || self.table.is_some() {
            self.push_span(&lines.join(" "), style);
            return;
        }
        self.flush_inline();
        for line in lines {
            let shown = sanitize(&line, SanitizeOptions::default()).into_owned();
            let indent = || vec![Span::raw(MATH_INDENT)];
            let line = Line::new(vec![Span::styled(shown, style)]);
            self.emit_line(line.with_prefix(Prefix::new(indent(), indent())));
        }
    }

    /// Adds a thematic break across the width left by the prefixes.
    fn push_rule(&mut self) {
        self.flush_inline();
        let room = usize::from(self.content_width());
        let rule = Span::styled(RULE.to_string().repeat(room), self.theme.style(RULE_ROLE));
        self.emit(vec![rule]);
        self.owe_gap();
    }

    /// Ends a paragraph-like block: its inline run becomes lines, and a
    /// blank line is owed before the next block.
    fn end_block(&mut self) {
        self.flush_inline();
        self.owe_gap();
    }

    /// Owes a blank line before the next block, under the containers open
    /// now, unless the source's own spacing decides.
    fn owe_gap(&mut self) {
        if !self.options.keeps_source_spacing {
            self.pending_gap = Some(self.containers.len());
        }
    }

    /// Owes a blank line before the block starting at byte `start` when the
    /// source has one there and its spacing is kept.
    fn space_block(&mut self, start: usize) {
        if !self.options.keeps_source_spacing {
            return;
        }
        self.flush_inline();
        if self.pending_gap.is_none() && follows_blank_line(self.source, start) {
            self.pending_gap = Some(self.containers.len());
        }
    }

    /// Turns the inline run, if any, into lines, one per hard break; a
    /// trailing newline, as raw HTML ends with, adds no blank line.
    fn flush_inline(&mut self) {
        if self.inline.is_empty() {
            return;
        }
        let mut lines = Text::from_spans(mem::take(&mut self.inline)).lines;
        while lines.len() > 1 && lines.last().is_some_and(|line| line.spans.is_empty()) {
            lines.pop();
        }
        for line in lines {
            self.emit(line.spans);
        }
    }

    /// Adds one line of `spans` under the open containers.
    fn emit(&mut self, spans: Vec<Span>) {
        self.emit_line(Line::new(spans));
    }

    /// Adds `line` under the open containers: their bars and indents go
    /// before its own prefix. A list marker is part of its text, to be
    /// copied with it, unless something not copied stands between them.
    fn emit_line(&mut self, mut line: Line) {
        self.emit_gap();
        let (mut first, marker) = self.take_prefix();
        let rest = self.prefix(self.containers.len());
        match line.prefix.is_some() {
            true => first.extend(marker),
            false => {
                line.spans.splice(0..0, marker);
            }
        }
        self.push_line(line, Prefix::new(first, rest));
    }

    /// Adds the blank line owed, if any, under the containers that were
    /// open when it was owed. The first block owes none.
    fn emit_gap(&mut self) {
        let Some(depth) = self.pending_gap.take() else {
            return;
        };
        if self.lines.is_empty() {
            return;
        }
        let mut prefix = self.prefix(depth);
        trim_end(&mut prefix);
        self.push_line(Line::default(), Prefix::new(prefix, Vec::new()));
    }

    /// What the open containers put before the next line, taking each item's
    /// marker the first time: the part that is never copied, then, on a line
    /// that takes a marker, the marker with the indents beside it.
    fn take_prefix(&mut self) -> (Vec<Span>, Vec<Span>) {
        let mut prefix = self.prefix(self.containers.len());
        let marker_style = self.theme.style(MARKER_ROLE);
        let after_bar = self
            .containers
            .iter()
            .rposition(|container| matches!(container, Container::Frame | Container::Quote))
            .map_or(0, |bar| bar + 1);
        let mut copied_from = prefix.len();
        for (index, container) in self.containers.iter_mut().enumerate() {
            if let Container::Item(item) = container
                && let Some(marker) = item.marker.take()
            {
                prefix[index] = Span::styled(marker, marker_style);
                copied_from = after_bar;
            }
        }
        let marker = prefix.split_off(copied_from);
        (prefix, marker)
    }

    /// The prefixes of the outermost `depth` containers for a row that
    /// takes no marker.
    fn prefix(&self, depth: usize) -> Vec<Span> {
        let containers = &self.containers[..depth.min(self.containers.len())];
        containers
            .iter()
            .map(|container| match container {
                Container::Item(item) => Span::raw(" ".repeat(item.indent)),
                Container::Frame => {
                    Span::styled(BAR, part_style(self.theme, FRAME_PART, RULE_ROLE))
                }
                Container::Quote => {
                    Span::styled(BAR, part_style(self.theme, QUOTE_BAR_PART, RULE_ROLE))
                }
            })
            .collect()
    }

    /// The columns the open containers' prefixes leave for text, at least
    /// one.
    fn content_width(&self) -> u16 {
        let taken = spans_width(&self.prefix(self.containers.len()));
        let room = usize::from(self.width).saturating_sub(taken);
        u16::try_from(room).unwrap_or(u16::MAX).max(MIN_RULE_WIDTH)
    }

    /// Adds `line` with `prefix` ahead of its own, over the body text style.
    fn push_line(&mut self, line: Line, prefix: Prefix) {
        let mut line = line.with_style(self.theme.style(Role::Text));
        if !(prefix.first.is_empty() && prefix.rest.is_empty()) {
            line = line.with_outer_prefix(prefix);
        }
        self.lines.push(line);
    }

    /// The lines built, after closing what the input left open.
    fn finish(mut self) -> Text {
        self.flush_inline();
        self.close_code();
        if self.lines.is_empty() {
            return Text::raw("");
        }
        Text::new(self.lines)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// `source` read as CommonMark, with GitHub tables, strikethrough, and task
/// lists, and rendered at `width` in `theme`'s styles: headings in
/// [`Role::Title`] after one `#` per level, code in [`Role::Info`], list
/// markers in [`Role::Accent`], quote bars and rules in [`Role::Border`],
/// and links as linked spans. A theme restyles a part alone with a custom
/// role: `markdown.heading.1` to `markdown.heading.6`,
/// `markdown.inline_code`, `markdown.quote`, `markdown.quote_bar`,
/// `markdown.code_frame`, and `markdown.html`.
///
/// Each paragraph, heading, list item, and line of code stays one line, so
/// the transcript wraps it and a copied selection joins it back. Indents,
/// quote bars, and a code block's language are drawn on every row that needs
/// them but are never copied; `width` sizes the rules and fits the tables. Code keeps its lines as
/// written, and unfinished input, such as a fence a stream has not closed
/// yet, renders as far as it goes. Call it from
/// [`TranscriptSource::build`](crate::widgets::TranscriptSource::build) with
/// the width it is given, so a resize renders the block again.
pub fn render_markdown(source: &str, width: u16, theme: &Theme) -> Text {
    render_markdown_with(source, width, theme, &MarkdownOptions::default())
}

/// `source` rendered as [`render_markdown`] does, with each code block
/// whose fence names a language highlighted by `highlighter`: `rust`,
/// `Python`, or an extension such as `rs`. A theme restyles a highlight
/// name with the custom role `syntax.<name>`, as `syntax.keyword`.
#[cfg(feature = "syntax-core")]
pub fn render_markdown_highlighted(
    source: &str,
    width: u16,
    theme: &Theme,
    highlighter: &SyntaxHighlighter,
) -> Text {
    let options = MarkdownOptions::default();
    let mut renderer = Renderer::new(source, width, theme, &options);
    renderer.highlighter = Some(highlighter);
    render(renderer)
}

/// `source` rendered as [`render_markdown`] does, with `options`.
pub fn render_markdown_with(
    source: &str,
    width: u16,
    theme: &Theme,
    options: &MarkdownOptions,
) -> Text {
    render(Renderer::new(source, width, theme, options))
}

/// `source`, one of `blocks`, rendered with `options`.
pub(super) fn render_block(
    source: &str,
    width: u16,
    theme: &Theme,
    options: &MarkdownOptions,
    blocks: &MarkdownBlocks,
) -> Text {
    let mut renderer = Renderer::new(source, width, theme, options);
    renderer.blocks = Some(blocks);
    render(renderer)
}

/// Reads `source` with `extensions`, its links taking the addresses it does
/// not define from `blocks`.
fn parser<'s>(
    source: &'s str,
    extensions: Options,
    blocks: Option<&'s MarkdownBlocks>,
) -> Parser<'s, impl FnMut(BrokenLink<'s>) -> Option<(CowStr<'s>, CowStr<'s>)>> {
    let find = move |link: BrokenLink<'s>| {
        let target = blocks?.target(&link.reference)?;
        Some((CowStr::from(target), CowStr::from("")))
    };
    Parser::new_with_broken_link_callback(source, extensions, Some(find))
}

/// The source of `renderer` read as Markdown and rendered.
fn render(mut renderer: Renderer<'_>) -> Text {
    let (joined, extensions) = match renderer.options.renders_math {
        true => (
            JoinedMath::new(renderer.source).source,
            EXTENSIONS.union(Options::ENABLE_MATH),
        ),
        false => (Cow::Borrowed(renderer.source), EXTENSIONS),
    };
    let source = match renderer.options.renders_math {
        true => with_dollars(&joined, extensions),
        false => Cow::Borrowed(joined.as_ref()),
    };
    let events = parser(&source, extensions, renderer.blocks).into_offset_iter();
    for (event, range) in events {
        renderer.apply(event, &range);
    }
    renderer.finish()
}

/// Whether `event` starts a block that may stand apart from the one before.
fn starts_block(event: &Event<'_>) -> bool {
    matches!(
        event,
        Event::Rule
            | Event::Start(
                Tag::BlockQuote(_)
                    | Tag::CodeBlock(_)
                    | Tag::FootnoteDefinition(_)
                    | Tag::Heading { .. }
                    | Tag::HtmlBlock
                    | Tag::Item
                    | Tag::List(_)
                    | Tag::Paragraph
                    | Tag::Table(_)
            )
    )
}

/// Whether no letter or digit touches the bytes `range` of `source`.
fn stands_alone(source: &str, range: &Range<usize>) -> bool {
    let before = source[..range.start].chars().next_back();
    let after = source[range.end..].chars().next();
    !before.into_iter().chain(after).any(|c| c.is_alphanumeric())
}

/// How a footnote's `label` is shown where it is referred to and before its
/// text: a number raised, as `¹`, and any other as written.
fn footnote_mark(label: &str) -> String {
    let written = || format!("[^{}]", sanitize(label, SanitizeOptions::default()));
    raised_number(label).unwrap_or_else(written)
}

/// `label` in raised digits when it is a number.
fn raised_number(label: &str) -> Option<String> {
    label
        .chars()
        .map(|c| superscript(c).filter(|_| c.is_ascii_digit()))
        .collect()
}

/// The number of `#` marks a heading of `level` shows.
fn heading_depth(level: HeadingLevel) -> usize {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

/// The number of dashes underlining the text of `heading`, or `None` when
/// something else makes it a heading.
fn underline_dashes(heading: &str) -> Option<usize> {
    let (_, underline) = heading.trim_end().rsplit_once('\n')?;
    let dashes = underline.trim_start_matches(|c: char| c.is_whitespace() || c == QUOTE_MARK);
    dashes.chars().all(|c| c == DASH).then_some(dashes.len())
}

/// The digits `item` starts with, blanks before them aside.
fn leading_digits(item: &str) -> &str {
    let item = item.trim_start();
    let end = item.find(|c: char| !c.is_ascii_digit());
    &item[..end.unwrap_or(item.len())]
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::style::Color;
    use crate::text::width::{truncate, width as columns};
    use crate::text::{LayoutRow, WrapMode, wrap};

    /// The rows of `source` rendered and wrapped at `width` in the dark theme.
    fn rows(source: &str, width: u16) -> Vec<String> {
        drawn(&render_markdown(source, width, &Theme::dark()), width)
    }

    /// The rows `text` wraps to at `width`, prefixes drawn.
    fn drawn(text: &Text, width: u16) -> Vec<String> {
        let layout = wrap(text, width, WrapMode::Word);
        let row = |row: &LayoutRow| {
            let line = &text.lines[row.line];
            let prefix = line.prefix_spans(row.range.start == 0).iter();
            let prefix: String = prefix.map(|span| span.content.as_ref()).collect();
            let drawn = truncate(&prefix, usize::from(row.prefix)).to_owned()
                + &line.plain()[row.range.clone()];
            drawn.trim_end().to_owned()
        };
        layout.rows().iter().map(row).collect()
    }

    /// The span of `source`'s first line whose text is `content`.
    fn span_of(source: &str, content: &str) -> Span {
        let text = render_markdown(source, 80, &Theme::dark());
        let spans = text.lines.into_iter().flat_map(|line| {
            let prefix = line.prefix_spans(true).to_vec();
            prefix.into_iter().chain(line.spans)
        });
        spans
            .into_iter()
            .find(|span| span.content == content)
            .unwrap_or_else(|| panic!("no span {content:?}"))
    }

    #[test]
    fn test_inline_styles_nest_and_soft_breaks_join_with_a_space() {
        assert_eq!(rows("a *b **c** d*\nnext", 80), ["a b c d next"]);
        let both = Style::new().with(Attributes::ITALIC).with(Attributes::BOLD);
        assert_eq!(span_of("a *b **c** d*", "c").style, both);
        assert_eq!(
            span_of("~~gone~~", "gone").style,
            Style::new().with(Attributes::STRIKE)
        );
        let code = Theme::dark().style(CODE_ROLE);
        assert_eq!(
            span_of("**`x`**", "x").style,
            Style::new().with(Attributes::BOLD).patch(code)
        );
    }

    #[test]
    fn test_blocks_are_separated_by_one_blank_line() {
        let source = "# Title\nbody\n\n---\n\n## Sub";
        assert_eq!(
            rows(source, 7),
            ["# Title", "", "body", "", "───────", "", "## Sub"]
        );
        let title = Theme::dark().style(HEADING_ROLE);
        assert_eq!(span_of("# Title", "Title").style, title);
    }

    #[test]
    fn test_custom_roles_style_one_part_alone() {
        let color = |index| Style::new().fg(Color::Indexed(index));
        let theme = Theme::dark()
            .with_style(Role::Custom("markdown.heading.2"), color(1))
            .with_style(Role::Custom("markdown.inline_code"), color(2))
            .with_style(Role::Custom("markdown.quote"), color(3));
        let source = "# one\n\n## two\n\n`chip`\n\n```\nblock\n```\n\n> said\n\nafter";
        let text = render_markdown(source, 80, &theme);
        let style = |content: &str| {
            let mut spans = text.lines.iter().flat_map(|line| &line.spans);
            spans.find(|span| span.content == content).map(|s| s.style)
        };
        assert_eq!(style("one"), Some(theme.style(HEADING_ROLE)));
        assert_eq!(style("two"), Some(color(1)));
        assert_eq!(style("chip"), Some(color(2)));
        assert_eq!(style("block"), Some(theme.style(CODE_ROLE)));
        assert_eq!(style("said"), Some(color(3)));
        assert_eq!(style("after"), Some(Style::new()));
    }

    #[test]
    fn test_custom_roles_tell_frames_bars_and_html_from_other_rules() {
        let color = |index| Style::new().fg(Color::Indexed(index));
        let theme = Theme::dark()
            .with_style(Role::Custom("markdown.code_frame"), color(1))
            .with_style(Role::Custom("markdown.quote_bar"), color(2))
            .with_style(Role::Custom("markdown.html"), color(3));
        let options = MarkdownOptions::default().with_framed_code();
        let source = "> ```\n> x\n> ```\n\n<br>\n\n---";
        let text = render_markdown_with(source, 9, &theme, &options);
        let colors = |line: usize| {
            let line = &text.lines[line];
            let spans = line.prefix_spans(true).iter().chain(&line.spans);
            spans.map(|span| span.style.fg).collect::<Vec<_>>()
        };
        let of = |index| color(index).fg;
        assert_eq!(colors(0), [of(2), of(1)], "the bar, then the frame's top");
        assert_eq!(colors(1)[..2], [of(2), of(1)], "both bars");
        assert_eq!(colors(4), [of(3)]);
        assert_eq!(colors(6), [theme.style(RULE_ROLE).fg]);
    }

    #[test]
    fn test_hidden_heading_marks_leave_the_text_alone() {
        let options = MarkdownOptions::default().without_heading_marks();
        let text = render_markdown_with("## C# *now*\n\nbody", 80, &Theme::dark(), &options);
        assert_eq!(drawn(&text, 80), ["C# now", "", "body"]);
    }

    #[test]
    fn test_kept_line_breaks_start_new_lines_under_the_same_indent() {
        let options = MarkdownOptions::default().with_line_breaks();
        let source = "one\ntwo\n\n- a\n  b\n\n> c\n> d";
        let text = render_markdown_with(source, 80, &Theme::dark(), &options);
        assert_eq!(
            drawn(&text, 80),
            ["one", "two", "", "• a", "  b", "", "│ c", "│ d"]
        );
    }

    #[test]
    fn test_source_spacing_has_a_blank_line_only_where_the_source_does() {
        let options = MarkdownOptions::default().with_source_spacing();
        let shown = |source: &str| {
            drawn(
                &render_markdown_with(source, 80, &Theme::dark(), &options),
                80,
            )
        };
        assert_eq!(
            shown("# T\nRun:\n```\nmake\n```\nthen\n\n\nend"),
            ["# T", "Run:", "make", "then", "", "end"]
        );
        assert_eq!(
            shown("- a\n  - b\n\n- c\n- d\n  ```\n  x\n  ```\n  e"),
            ["• a", "  • b", "", "• c", "• d", "  x", "  e"]
        );
        assert_eq!(
            shown("a\n> b\n>\n> c\n\nd"),
            ["a", "│ b", "│", "│ c", "", "d"]
        );
    }

    #[test]
    fn test_dashes_under_text_draw_a_rule_but_other_headings_stay() {
        let options = MarkdownOptions::default()
            .with_dashes_as_rules()
            .with_source_spacing();
        let source = "above\n---\nbelow\n\n> quoted\n> ----\n\nT\n===\n## S\nlist\n-";
        let text = render_markdown_with(source, 8, &Theme::dark(), &options);
        assert_eq!(
            drawn(&text, 8),
            [
                "above",
                "────────",
                "below",
                "",
                "│ quoted",
                "│ ──────",
                "",
                "# T",
                "## S",
                "list",
                "-",
            ]
        );
        assert_eq!(text.lines[0].spans[0].style, Style::new());
    }

    #[test]
    fn test_hard_break_starts_a_new_line() {
        assert_eq!(rows("one  \ntwo\\\nthree", 80), ["one", "two", "three"]);
    }

    #[test]
    fn test_top_level_paragraph_is_left_for_the_transcript_to_wrap() {
        let source = "a paragraph longer than the width";
        let text = render_markdown(source, 10, &Theme::dark());
        assert_eq!(
            text,
            Text::from(Line::raw(source).with_style(Theme::dark().style(Role::Text)))
        );
    }

    #[test]
    fn test_list_items_wrap_under_their_marker_and_nest() {
        let source = "- alpha beta gamma\n  - inner\n- last";
        assert_eq!(
            rows(source, 10),
            ["• alpha", "  beta", "  gamma", "  • inner", "• last"]
        );
    }

    #[test]
    fn test_ordered_list_counts_from_its_start() {
        assert_eq!(rows("3. a\n4. b\n5. c", 80), ["3. a", "4. b", "5. c"]);
    }

    #[test]
    fn test_source_numbers_show_as_written_at_every_depth() {
        let options = MarkdownOptions::default().with_source_numbers();
        let source = "1. a\n1. b\n   1. x\n   1. y\n10. c";
        let text = render_markdown_with(source, 80, &Theme::dark(), &options);
        assert_eq!(
            drawn(&text, 80),
            ["1. a", "1. b", "   1. x", "   1. y", "10. c"]
        );
    }

    #[test]
    fn test_loose_list_items_are_separated_by_blank_lines() {
        assert_eq!(
            rows("- a\n\n- b\n\nafter", 80),
            ["• a", "", "• b", "", "after"]
        );
    }

    #[test]
    fn test_task_markers_show_their_state() {
        assert_eq!(
            rows("- [x] done\n- [ ] open", 80),
            ["• [x] done", "• [ ] open"]
        );
    }

    #[test]
    fn test_block_quote_bars_every_wrapped_row_and_blank_line() {
        let source = "> one two three\n>\n> four";
        assert_eq!(rows(source, 9), ["│ one two", "│ three", "│", "│ four"]);
    }

    #[test]
    fn test_blank_line_before_a_quote_has_no_bar() {
        assert_eq!(rows("before\n\n> quoted", 80), ["before", "", "│ quoted"]);
    }

    #[test]
    fn test_code_block_keeps_its_lines_and_markup_and_expands_tabs() {
        let source = "```rust\nlet *x* = 1;\n\tindented\n```\nafter";
        assert_eq!(
            rows(source, 80),
            ["rust", "let *x* = 1;", "    indented", "", "after"]
        );
        let code = Theme::dark().style(CODE_ROLE);
        assert_eq!(span_of(source, "let *x* = 1;").style, code);
    }

    #[test]
    fn test_indented_text_keeps_its_indent_and_markup_but_fences_stay_code() {
        let options = MarkdownOptions::default().without_indented_code();
        let source = "a\n\n    some *long* words\n      - b\n\n- c\n\n  d\n\n```\n    e\n```";
        let text = render_markdown_with(source, 14, &Theme::dark(), &options);
        assert_eq!(
            drawn(&text, 14),
            [
                "a",
                "",
                "    some long",
                "    words",
                "      - b",
                "",
                "• c",
                "",
                "  d",
                "",
                "    e",
            ]
        );
        let code = Some(Theme::dark().style(CODE_ROLE));
        let style = |line: usize| text.lines[line].spans.last().map(|span| span.style);
        assert_ne!(style(2), code);
        assert_eq!(style(9), code);
    }

    #[test]
    fn test_fence_language_is_a_dim_label_only_when_named() {
        let label = span_of(
            "```python extra words
x = 1
```",
            "python",
        );
        assert_eq!(label.style, Theme::dark().style(Role::Dim));
        assert_eq!(
            rows(
                "```
x = 1
```",
                80
            ),
            ["x = 1"]
        );
        assert_eq!(
            rows(
                "    indented
",
                80
            ),
            ["indented"]
        );
        assert_eq!(
            rows(
                "- item

  ```sh
  ls
  ```",
                80
            ),
            ["• item", "", "  sh", "  ls"]
        );
    }

    /// `source` rendered with framed code at `width` in the dark theme.
    fn framed(source: &str, width: u16) -> Text {
        let options = MarkdownOptions::default().with_framed_code();
        render_markdown_with(source, width, &Theme::dark(), &options)
    }

    #[test]
    fn test_framed_code_is_labelled_barred_and_wrapped_inside_its_containers() {
        let text = framed("- item\n\n  ```sh\n  ls -la /etc\n\n  ```\n\nafter", 14);
        assert_eq!(
            drawn(&text, 14),
            [
                "• item",
                "",
                "  ╭─ sh ──────",
                "  │ ls -la",
                "  │ /etc",
                "  │",
                "  ╰───────────",
                "",
                "after",
            ]
        );
        let band = Theme::dark().style(Role::CodeBlock);
        let fills: Vec<bool> = text
            .lines
            .iter()
            .map(|line| line.fill == Some(band))
            .collect();
        assert_eq!(
            fills,
            [false, false, false, true, true, false, false, false]
        );
    }

    #[test]
    fn test_code_label_names_only_frames_without_a_language() {
        let options = MarkdownOptions::default()
            .with_framed_code()
            .with_code_label("code");
        let source = "```\na\n```\n\n```sh\nb\n```";
        let text = render_markdown_with(source, 12, &Theme::dark(), &options);
        let rows = drawn(&text, 12);
        assert_eq!((&*rows[0], &*rows[4]), ("╭─ code ────", "╭─ sh ──────"));
    }

    #[test]
    fn test_square_corners_replace_both_round_ones() {
        let options = MarkdownOptions::default()
            .with_framed_code()
            .with_square_corners();
        let text = render_markdown_with("```\na\n```", 5, &Theme::dark(), &options);
        assert_eq!(drawn(&text, 5), ["┌────", "│ a", "└────"]);
    }

    #[test]
    fn test_copied_text_has_list_markers_but_no_bars_frames_or_labels() {
        let source = "> - outer text\n>   - inner\n>\n>   ```sh\n>   ls\n>   ```\n\n- > quoted";
        let plain = "- outer text\n\n  - inner\nls\n\nquoted".replace('-', "•");
        assert_eq!(render_markdown(source, 9, &Theme::dark()).plain(), plain);
        assert_eq!(framed(source, 9).plain(), plain);
    }

    #[test]
    fn test_framed_diff_keeps_its_bands_and_the_codes_under_its_context() {
        let text = framed("```diff\n same\n-old\n+new\n```", 20);
        let theme = Theme::dark();
        let fills: Vec<Option<Style>> = text.lines.iter().map(|line| line.fill).collect();
        let on_code = |role| Some(theme.style(Role::CodeBlock).patch(theme.style(role)));
        assert_eq!(
            fills,
            [
                None,
                Some(theme.style(Role::CodeBlock)),
                on_code(Role::Removed),
                on_code(Role::Added),
                None,
            ]
        );
    }

    #[test]
    fn test_unclosed_fence_renders_what_has_streamed() {
        assert_eq!(
            rows("text\n\n```\nfn main() {", 80),
            ["text", "", "fn main() {"]
        );
    }

    #[test]
    fn test_table_pads_columns_to_their_widest_cell_by_alignment() {
        let source = "| a | bb | c |\n|---|:--:|--:|\n| xyz | 1 | 22 |";
        assert_eq!(
            rows(source, 80),
            ["a   │ bb │  c", "────┼────┼───", "xyz │ 1  │ 22"]
        );
    }

    #[test]
    fn test_wide_table_wraps_its_widest_cells_in_aligned_columns() {
        let source = "| id | note |\n|---:|---|\n| 7 | one **two three** four |\n| 8 | five |";
        assert_eq!(
            rows(source, 15),
            [
                "id │ note",
                "───┼───────────",
                " 7 │ one two",
                "   │ three four",
                " 8 │ five",
            ]
        );
        let text = render_markdown(source, 15, &Theme::dark());
        let bold = |line: &Line| {
            let spans = line.spans.iter();
            let bold = spans.filter(|span| span.style.attributes.contains(Attributes::BOLD));
            bold.map(|span| span.content.to_string())
                .collect::<String>()
        };
        assert_eq!(
            (bold(&text.lines[2]), bold(&text.lines[3])),
            ("two".into(), "three".into())
        );
    }

    #[test]
    fn test_chat_options_keep_a_reply_as_its_lines_were_written() {
        let source =
            "Two steps:\n1. read\n3. write\n\nRun:\n\n    ls -l\n    pwd\n\nDone.\n---\nNext";
        let text = render_markdown_with(source, 12, &Theme::dark(), &MarkdownOptions::chat());
        let expected = [
            "Two steps:",
            "1. read",
            "3. write",
            "",
            "Run:",
            "",
            "    ls -l",
            "    pwd",
            "",
            "Done.",
            &"─".repeat(12),
            "Next",
        ];
        assert_eq!(drawn(&text, 12), expected);
    }

    #[test]
    fn test_math_is_shown_plain_and_prices_and_variables_as_written() {
        let theme = Theme::dark();
        let options = MarkdownOptions::default().with_math();
        let shown = |source: &str| drawn(&render_markdown_with(source, 40, &theme, &options), 40);
        assert_eq!(shown("so $x^2$, (*$\\pi$*)"), ["so x², (π)"]);
        for written in ["$5-$10 or US$3 and US$4", "$HOME/bin:$PATH", "set $A=$B"] {
            assert_eq!(shown(written), [written]);
        }
        assert_eq!(rows("so $x^2$", 40), ["so $x^2$"], "unless asked for");
        assert_eq!(shown(r"so \( x^2 \)n, \[1\]"), ["so x²n, [1]"]);
        assert_eq!(
            shown("> so\n> \\[\n> x^2\n> \\]\n> then"),
            ["│ so", "│   x²", "│ then"]
        );
        assert_eq!(shown("|a|\n|-|\n|\\(x^2\\)|"), ["a", "──", "x²"]);
        let source = "- so\n  $$\n  a \\\\\n  b\n  $$\n  then";
        assert_eq!(shown(source), ["• so", "    a", "    b", "  then"]);
        assert_eq!(shown("|a|\n|-|\n|$$x$$|"), ["a", "─", "x"]);
    }

    #[test]
    fn test_math_lines_that_look_like_blocks_stay_math() {
        let theme = Theme::dark();
        let options = MarkdownOptions::default().with_math();
        for (open, close) in [("$$", "$$"), ("\\[", "\\]")] {
            for line in ["- b", "+ b", "* b", "= b", "1. b", "# b", "> b"] {
                let source = format!("so\n{open}\na \\\\\n{line}\n{close}\nthen");
                let text = render_markdown_with(&source, 40, &theme, &options);
                let expected = ["so", "  a", &format!("  {line}"), "then"];
                assert_eq!(drawn(&text, 40), expected, "{source}");
            }
        }
    }

    #[test]
    fn test_footnotes_show_raised_marks_and_hang_under_them() {
        let source = "So[^1] and [^a-z].\n\n[^1]: word\n[^note]: one two three";
        let text = render_markdown(source, 14, &Theme::dark());
        let expected = [
            "So¹ and",
            "[^a-z].",
            "",
            "¹ word",
            "",
            "[^note] one",
            "        two",
            "        three",
        ];
        assert_eq!(drawn(&text, 14), expected);
        let mark = span_of(source, "¹").style;
        assert_eq!(mark, Theme::dark().style(Role::Accent));
        assert_eq!(span_of(source, "[^a-z]").style, Style::new());
    }

    #[test]
    fn test_link_text_carries_its_url() {
        let span = span_of("see [docs](https://a.example)", "docs");
        assert_eq!(span.link.as_deref(), Some("https://a.example"));
        assert_eq!(span_of("see [docs](https://a.example)", "see ").link, None);
    }

    #[test]
    fn test_link_targets_follow_the_text_unless_it_shows_them() {
        let options = MarkdownOptions::default().with_link_targets();
        let shown = |source: &str| {
            let text = render_markdown_with(source, 80, &Theme::dark(), &options);
            drawn(&text, 80)
        };
        assert_eq!(
            shown("see [the *docs*](https://a.example), or"),
            ["see the docs (https://a.example), or"]
        );
        assert_eq!(
            shown("<https://a.example> or <me@a.example>"),
            ["https://a.example or me@a.example"]
        );
        assert_eq!(shown("| a |\n|---|\n| [b](c) |"), ["a", "─────", "b (c)"]);
    }

    #[test]
    fn test_empty_source_is_one_empty_line() {
        assert_eq!(rows("", 80), [""]);
    }

    proptest! {
        #[test]
        fn test_any_input_renders_without_panicking(source in "[-> *`#|:~\\[\\]()a-z0-9 \n]{0,120}", width in 0u16..40) {
            render_markdown(&source, width, &Theme::dark());
            framed(&source, width);
            let options = MarkdownOptions::default().with_framed_code().with_source_spacing().without_indented_code().with_dashes_as_rules();
            render_markdown_with(&source, width, &Theme::dark(), &options);
        }

        #[test]
        fn test_framed_rows_fit_the_width(
            label in "[a-z表]{0,12}",
            code in "[a-z表 ]{0,40}",
            width in 4u16..40,
        ) {
            for row in drawn(&framed(&format!("```{label}\n{code}\n```"), width), width) {
                prop_assert!(columns(&row) <= usize::from(width), "{row:?} at {width}");
            }
        }

        #[test]
        fn test_table_rows_fit_the_width_and_keep_every_word(
            cells in prop::collection::vec("[a-z表]{1,9}( [a-z表]{1,9}){0,4}", 6),
            width in 16u16..60,
        ) {
            let source = format!(
                "|{}|{}|{}|\n|---|---|---|\n|{}|{}|{}|",
                cells[0], cells[1], cells[2], cells[3], cells[4], cells[5]
            );
            let rows = rows(&source, width);
            for row in &rows {
                prop_assert!(columns(row) <= usize::from(width), "{row:?} at {width}");
            }
            let letters = |text: &str| {
                let mut letters: Vec<char> = text.chars().filter(|c| c.is_alphabetic()).collect();
                letters.sort_unstable();
                letters
            };
            prop_assert_eq!(letters(&rows.concat()), letters(&cells.concat()));
        }

        #[test]
        fn test_list_and_quote_rows_fit_the_width(
            words in prop::collection::vec("[a-z]{1,12}", 1..30),
            quote in any::<bool>(),
            width in 4u16..40,
        ) {
            let marker = if quote { "> " } else { "- " };
            let source = format!("{marker}{}", words.join(" "));
            let text = render_markdown(&source, width, &Theme::dark());
            for row in drawn(&text, width) {
                prop_assert!(columns(&row) <= usize::from(width), "{row:?} at {width}");
            }
        }
    }
}
