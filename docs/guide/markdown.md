# Markdown

The `markdown` feature renders Markdown into styled text for a [transcript](transcript.md), and keeps a streaming reply cheap to redraw. The `syntax` feature adds highlighted code blocks on top.

```sh
cargo add tuity --features markdown
# or, with highlighted code blocks:
cargo add tuity --features syntax
```

## Rendering a block

`render_markdown(source, width, theme)` renders Markdown into styled `Text`. It supports CommonMark plus GitHub tables, strikethrough, task lists, and footnotes. Call it from `build` with the width the transcript passes, so a resize renders the block again:

```rust
use tuity::style::Theme;
use tuity::text::{BlockId, Text, Version, render_markdown};
use tuity::widgets::TranscriptSource;

struct Reply {
    text: String,
    version: u64,
}

struct Replies(Vec<Reply>);

impl TranscriptSource for Replies {
    fn len(&self) -> usize {
        self.0.len()
    }

    fn id(&self, index: usize) -> BlockId {
        BlockId(index as u64)
    }

    fn version(&self, index: usize) -> Version {
        Version(self.0[index].version)
    }

    fn build(&self, index: usize, width: u16, theme: &Theme) -> Text {
        render_markdown(&self.0[index].text, width, theme)
    }
}
```

How the output is laid out:

- **Paragraphs, headings, and list items** stay one line each. The transcript wraps them, and a copied selection joins them back.
- **Indents and quote bars** are [prefixes](transcript.md#prefixes-and-decoration), drawn on every wrapped row and left out of a copy. List bullets and numbers are copied.
- **Code blocks** keep their lines as written, under a dim line that names the fence's language and is not copied. A fence that a stream has not closed yet renders as code up to where the stream is.
- **Tables** fit the width: when the columns are too wide together, the widest are narrowed and their cells wrap.
- **Footnotes** stay where the source has them. A numbered one shows its number raised, as `¹`, in the text and before the note.
- **Links** become linked spans (see [hyperlinks](transcript.md#hyperlinks)).

Each element draws in a theme role:

| Element                              | Role           |
|--------------------------------------|----------------|
| Headings                             | `Role::Title`  |
| Code                                 | `Role::Info`   |
| List markers                         | `Role::Accent` |
| Quote bars, rules, and table borders | `Role::Border` |

A theme can style some parts on their own with a custom role. Unset, each part keeps the look above:

| Part               | Custom role                                  |
|--------------------|----------------------------------------------|
| Headings, by level | `markdown.heading.1` to `markdown.heading.6` |
| Inline code        | `markdown.inline_code`                       |
| Quoted text        | `markdown.quote`                             |
| Quote bars         | `markdown.quote_bar`                         |
| Code frames        | `markdown.code_frame`                        |
| HTML               | `markdown.html`                              |
| Footnote numbers   | `markdown.footnote`                          |
| Math               | `markdown.math`                              |

```rust
use tuity::style::{Attributes, Role, Style, Theme};

let italic = Style::new().with(Attributes::ITALIC);
let theme = Theme::dark().with_style(Role::Custom("markdown.quote"), italic);
# drop(theme);
```

## Options

`render_markdown_with` takes a `MarkdownOptions`, and `MarkdownLog::new().with_options(options)` renders every reply with one. `MarkdownOptions::chat()` is a good start for a chat: it frames code and keeps a reply's line breaks, blank lines, and list numbers as the model wrote them, reads `---` under a line of text as a rule, takes only fences as code, and shows math in plain characters. Add to it what depends on your theme and terminal, as in `MarkdownOptions::chat().without_heading_marks()`.

Line breaks and framed code have sections below. The other options:

- `without_heading_marks()` leaves out the `#` marks, for a theme that styles each heading level.
- `with_source_spacing()` puts a blank line between blocks only where the source has one, so text can sit right above its code. Without it, blocks are always apart.
- `with_source_numbers()` shows each list number as written. Without it, a list counts on from its first number, as CommonMark asks.
- `without_indented_code()` shows text indented by four columns as text, with its indent and line breaks. Without it, that is a code block, as CommonMark asks.
- `with_dashes_as_rules()` reads `---` right under a line of text as a rule. Without it, the dashes make the text a heading, as CommonMark asks.
- `with_math()` shows TeX math between `$` or `$$`, `\(` and `\)`, or `\[` and `\]` in plain characters: `x^2` as `x²`, `\frac{a}{b}` as `a/b`. What has no plain form stays as written, and so do prices and shell variables.
- `with_link_targets()` shows a link's address after its text, for terminals without hyperlinks. A link whose text is its address shows it once.

## Line breaks

A single line break inside a paragraph is read as a space, as CommonMark asks. Chat apps often keep it instead. For that, pass `MarkdownOptions::default().with_line_breaks()` to `render_markdown_with`, or make the log with `MarkdownLog::new().with_line_breaks()`.

## Framing code

`MarkdownOptions::default().with_framed_code()`, passed to `render_markdown_with`, sets code blocks apart: a rule above with the fence's language in it, a bar before each row, a rule below, and `Role::CodeBlock` behind the code to the right edge. `MarkdownLog::new().with_framed_code()` does it for every reply. A fence that names `diff` or `patch` renders as [a diff](#diffs), with its code highlighted when there is a highlighter and the diff names its files. `with_code_label("code")` labels the frames whose fence names no language, and `with_square_corners()` draws `┌` and `└` in place of the round corners.

Every wrapped row keeps its bar. A copied selection holds the code alone, its lines as they were written.

## Diffs

`render_diff(diff, theme, options)` renders a unified diff, as `git diff` writes it, and needs no feature. Added and removed lines sit on bands to the right edge, and in a line changed only in part the changed words stand out:

```rust
use tuity::style::Theme;
use tuity::text::{DiffNumbers, DiffOptions, render_diff};

let diff = "@@ -7 +7 @@\n-let total = sum(a, b);\n+let total = product(a, b);\n";
let options = DiffOptions::default().with_numbers(DiffNumbers::Split);
let text = render_diff(diff, &Theme::dark(), options);
assert_eq!(text.lines[2].plain(), "+let total = product(a, b);");
```

`DiffNumbers::Split` numbers each line in the old and the new file, and `DiffNumbers::Merged` uses one column, for a narrow window. The numbers are not copied. `without_file_headers()` leaves out the lines before each file's hunks, for an app that names the file itself.

| Element              | Role                                 |
|----------------------|--------------------------------------|
| Added lines, words   | `Role::Added`, `Role::AddedWord`     |
| Removed lines, words | `Role::Removed`, `Role::RemovedWord` |
| Hunk headers         | `Role::Info`                         |
| File headers, notes  | `Role::Dim`                          |

`render_diff_highlighted`, with the `syntax` feature, colours the code as well. It takes each file's language from its name in the diff, and lines under no file name are read in the language you pass:

```rust
use tuity::style::Theme;
use tuity::text::{DiffOptions, SyntaxHighlighter, render_diff_highlighted};

let highlighter = SyntaxHighlighter::new();
let diff = "-let total = sum(a, b);\n+let total = product(a, b);\n";
let options = DiffOptions::default();
let text = render_diff_highlighted(diff, Some("rust"), &Theme::dark(), options, &highlighter);
assert_eq!(text.lines[1].plain(), "+let total = product(a, b);");
```

To put a band behind a line of your own, give it the same style under its text and after it: `line.with_style(band).with_fill(band)`.

## Highlighting code

With the `syntax` feature, `SyntaxHighlighter` highlights a code block by the language its fence names. The name can be an id, an alias, or a file extension, so `rust`, `Rust`, and `rs` all work. The highlighter holds the grammars bundled with [syntactic](https://crates.io/crates/syntactic). Creating one is cheap, but it compiles each grammar the first time a block in that language is highlighted and keeps it, so create one per app and share it:

```rust
use std::sync::Arc;

use tuity::style::Theme;
use tuity::text::{SyntaxHighlighter, render_markdown_highlighted};
use tuity::widgets::MarkdownLog;

let highlighter = Arc::new(SyntaxHighlighter::new());
let log = MarkdownLog::new().with_highlighter(Arc::clone(&highlighter));
// or, for one block:
let source = "~~~rust\nfn main() {}\n~~~\n";
let text = render_markdown_highlighted(source, 40, &Theme::dark(), &highlighter);
# drop((log, text));
```

| Token                       | Role            |
|-----------------------------|-----------------|
| Keywords                    | `Role::Accent`  |
| Strings                     | `Role::Success` |
| Numbers                     | `Role::Warning` |
| Comments                    | `Role::Dim`     |
| Functions, tags, escapes    | `Role::Info`    |
| Types                       | `Role::Title`   |

Constants, functions, properties, and attributes have colours of their own in the preset themes. `Theme::with_styles` drops those: constants then draw as `Role::Warning`, functions as `Role::Info`, and the others as plain code.

A theme can restyle any highlight name with a custom role named `syntax.` plus the name, such as `Role::Custom("syntax.keyword")`. A style reaches the names under it too, so `syntax.keyword` also styles `syntax.keyword.control` until that has a style of its own. The names:

- `attribute`, `comment`, `comment.documentation`, `constant`, `constant.builtin`, `escape`, `label`, `module`, `number`, `property`, `tag`
- `function`, `function.builtin`, `function.macro`, `keyword`, `keyword.control`, `operator`, `type`, `type.builtin`
- `punctuation`, with `.bracket`, `.delimiter`, and `.special`
- `string`, `string.special`, `variable`, `variable.builtin`, `variable.parameter`
- `diff`, with `.delta`, `.minus`, and `.plus`
- `markup`, with `.bold`, `.heading`, `.italic`, `.link`, `.list`, `.quote`, `.raw`, and `.strikethrough`, for Markdown shown as source

A fence with no language, or a language no grammar knows, draws as plain code.

### Outside Markdown

`render` highlights any code, such as a file preview, and `language_of` tells a file's language from its name:

```rust
use tuity::style::Theme;
use tuity::text::SyntaxHighlighter;

let highlighter = SyntaxHighlighter::new();
let language = highlighter.language_of("src/main.rs").unwrap_or_default();
let text = highlighter.render("fn main() {}\n", language, &Theme::dark());
assert_eq!(text.plain(), "fn main() {}");
```

`TextArea::highlight(highlighter, "markdown")` highlights what is typed, and `text_area(..).highlight(..)` does it on the view tier.

### Choosing grammars

The bundled grammars add about 10 MB to a release binary. To choose your own, use the `syntax-core` feature instead of `syntax`, and hand `SyntaxHighlighter::with_grammars` the text of each TextMate grammar (`.tmLanguage.json`) you want:

```rust,ignore
let highlighter = SyntaxHighlighter::with_grammars([
    include_str!("../grammars/rust.tmLanguage.json"),
    include_str!("../grammars/python.tmLanguage.json"),
])?;
```

The highlighter remembers the blocks it highlighted last, line by line. A token streamed into a code block re-tokenizes only the line it changed, so highlighted code costs about a third more than plain code, at any length.

## Streaming a long reply

A transcript rebuilds a whole block when its version changes. If a reply is one block, every streamed token re-renders all of it. `MarkdownLog` avoids this by splitting each reply into its top-level Markdown blocks, each its own transcript block, so a token rebuilds only the blocks it can change. On a 32 KiB reply that is tens of microseconds per token instead of milliseconds (see [the benchmarks](../benchmarks/README.md)).

`MarkdownLog` is itself a `TranscriptSource`, so the app lends it to a transcript like any other source. It finds a block in O(log replies):

```rust
use tuity::widgets::{MarkdownLog, TranscriptSource};

let mut log = MarkdownLog::new();
log.push_reply(); // a new reply starts
log.append("# Weather\n\nSunny, "); // each streamed piece
log.append("then rain.\n");
log.finish(); // the reply is complete

assert_eq!(log.len(), 2, "a heading and a paragraph");
assert_eq!(log.reply_of(1), 0);
```

`reply_of(index)` maps a transcript block, as a click reports it, back to its reply. `examples/markdown.rs` streams its replies this way.

In an inline viewport, `MarkdownLog` marks each block final as soon as more text can no longer change it, so a long reply moves to the scrollback a block at a time while it is still streaming (see [committing to scrollback](fullscreen-vs-inline.md#committing-to-scrollback)). A block with a link such as `[docs][1]` waits for the address or the end of the reply, and so do the blocks after it.

### With your own source

An app with its own source can split replies with `MarkdownBlocks`, which `MarkdownLog` is built on. Call `update` as the reply grows, then build each block with `render(text, index, ..)` and give it `version(index)` as its version. A link such as `[docs][1]` finds its address in any block, and its block gets a new version when the address arrives.
