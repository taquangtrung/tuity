# The transcript

[`Transcript`] is a virtualized list of text blocks, the widget to build a chat, a log, or an agent's session on. Its cost per frame depends on the rows on screen and the blocks that changed, not on the length of the list: an idle frame at 10,000 blocks costs about the same as at 100 (see [the benchmarks](../benchmarks/README.md)).

## How it stays fast

- Each block's wrapped layout is cached by block id, version, and width. An idle frame builds nothing, and a streaming block rebuilds only itself. Drawing with a different theme clears the cache, so blocks rebuild in the new colours.
- Only blocks in or near the viewport are built. The rest keep an estimated height, corrected when they scroll into view, without making the view jump at the bottom.
- Heights live in a Fenwick tree, so finding the block at a row is O(log n).
- Drawing, hit-testing, and selection share one layout, so they never disagree.

## The source

The app keeps its own data and implements [`TranscriptSource`] over it. The transcript asks for a block's text only when the block's version or the width changed.

```rust
use tuity::style::{Role, Theme};
use tuity::text::{BlockId, Line, Text, Version};
use tuity::widgets::TranscriptSource;

struct Message {
    id: u64,
    text: String,
    version: u64,
}

struct Log {
    messages: Vec<Message>,
}

impl Log {
    /// Appends to the last message, as a stream does: bump its version.
    fn append(&mut self, piece: &str) {
        if let Some(last) = self.messages.last_mut() {
            last.text.push_str(piece);
            last.version += 1;
        }
    }
}

impl TranscriptSource for Log {
    fn len(&self) -> usize {
        self.messages.len()
    }

    fn id(&self, index: usize) -> BlockId {
        BlockId(self.messages[index].id)
    }

    fn version(&self, index: usize) -> Version {
        Version(self.messages[index].version)
    }

    fn build(&self, index: usize, _width: u16, theme: &Theme) -> Text {
        let style = theme.style(Role::Text);
        let lines = self.messages[index].text.lines();
        Text::new(lines.map(|line| Line::styled(line.to_owned(), style)).collect())
    }

    fn gap(&self, _index: usize) -> u16 {
        1
    }
}

let mut log = Log { messages: vec![Message { id: 0, text: String::new(), version: 0 }] };
log.append("hello");
assert_eq!(log.version(0), Version(1));
```

A source must follow three rules:

- **Ids are stable.** A block keeps its id for its whole life. Reusing an id for different content shows stale text.
- **Every change bumps the version.** The version is the only way the transcript learns that a block changed.
- **`build` is pure.** The transcript calls it whenever it needs the block, and may never call it for a block that stays off screen.

## Drawing and input

Keep the transcript next to its source, and lend the source on each call, as `examples/chat.rs` does:

```rust
use tuity::input::Input;
use tuity::style::Theme;
use tuity::ui::{EventCx, Frame, Widget};
use tuity::widgets::{Transcript, TranscriptResponse, TranscriptSource};

struct Chat<S> {
    transcript: Transcript,
    log: S,
}

impl<S: TranscriptSource> Chat<S> {
    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        let area = frame.area();
        self.transcript.lend(&self.log).draw(frame, area, theme);
    }

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) -> TranscriptResponse {
        self.transcript.lend(&self.log).handle(input, cx)
    }
}
```

The transcript scrolls with the wheel, the arrow keys, Page Up and Page Down, Home and End. It sticks to the bottom as new rows arrive. Once the user scrolls up it stays put, and it sticks again when they return to the bottom.

## Jumping to a block

`scroll_to_block(id)` shows a block with its first row at the top of the view, or as near the top as the end of the list allows. The next draw does the scrolling, after building the blocks around the target, so it lands exactly even on a block that was never built. Ask for a frame after calling it.

`reveal_block(id)` scrolls only as far as the block needs to show, and not at all when it already does, as for a cursor that moves from block to block. A block taller than the view shows from its first row.

An app that draws over the bottom rows, as with a "more below" line, says how many with `set_covered_rows(rows)`. `reveal_block` and a search then stop clear of them, except at the end of the list.

## Folding long blocks

A block such as a tool's output can be long and seldom read. Return the number of lines to show from the source's `fold_lines(index)`, and the block starts folded, under a line such as `▸ 42 more lines`. A click on that line shows the block whole, and a click on the line then at its end folds it again; both answer `TranscriptResponse::FoldToggled`, and `folds_toggled()` names the blocks.

- **Enter**, in a focused transcript, unfolds every folded block in view, or folds them when none is. Bind `ScrollAction::ToggleFolds` to another key to move it. When no block in view folds, the key is left for the app.
- `set_unfolded(id, true)` and `is_unfolded(id)` do the same from the app.
- A search reads the hidden lines too, and unfolds the block it finds a match in.
- A copy holds only the lines shown, never the fold line.
- A block that would hide a single line shows it instead.
- `fold_line(index, fold, theme)` returns the line itself, for one that starts behind the block's own gutter or names a key. `fold` says how many lines are hidden, or that the block shows whole; `fold.line(theme)` is the usual line.
- A source that wraps another must pass on `fold_lines` and `fold_line` too, as every method with a default: one left out compiles, and the blocks never fold.
- In an inline viewport, a finished block goes to the scrollback as it is then, folded or not.

## Search

`set_query(text)` marks every match in view in the theme's `Role::Accent` style, and an empty text ends the search. A query without capitals ignores case. `find_next(&source)` and `find_previous(&source)` go to the match after or before the current one, wrapping around the ends, and scroll it to the middle of the view unless it already shows:

```rust
use tuity::ui::EventCx;
use tuity::widgets::{Transcript, TranscriptSource};

/// Goes to the newest match of what was typed in a search box.
fn search(transcript: &mut Transcript, log: &impl TranscriptSource, typed: &str, cx: &mut EventCx<'_>) {
    if transcript.set_query(typed) {
        transcript.find_previous(log);
        cx.request_redraw();
    }
}
```

The first search starts from the view: `find_previous` from its bottom, `find_next` from its top. To step through matches from the keyboard, bind `ScrollAction::FindNext` and `ScrollAction::FindPrevious` in the transcript's keymap; no key is bound to them by default.

A search builds each block it passes that is not cached, so its cost follows the distance to the match. A query with no match reads the whole list.

## Selection and hit-testing

Press and drag to select text; double click selects a word and triple click a line. When the drag ends, the response is `TranscriptResponse::SelectionChanged`. `selected_text(&source)` then returns the selected text, with rows that were split only by wrapping joined back together. To copy it through OSC 52, queue `Effect::Copy` with it.

A drag held past the top or bottom goes on scrolling. For that, the app returns the transcript's wake-up from its own `about_to_wait`; the view tier does it already:

```rust
use std::time::Instant;

use tuity::ui::{EventCx, Widget};
use tuity::widgets::{Transcript, TranscriptSource};

fn about_to_wait(
    transcript: &mut Transcript,
    log: &impl TranscriptSource,
    cx: &mut EventCx<'_>,
) -> Option<Instant> {
    transcript.lend(log).about_to_wait(cx)
}
```

To select text outside a transcript, see [selecting text off the screen](widget-contract.md#selecting-text-off-the-screen).

`hit_test(point)` maps a cell to the block and text offset drawn there in the last frame, for example to fold a tool call on click. A single click also returns `TranscriptResponse::Clicked` with the same hit.

## Prefixes and decoration

A gutter, a bar, or a line number belongs on screen but not in a copy. Give it to the line as a `Prefix`: what is drawn before its first row, and before each row it wraps to after that. A line that is all ornament, such as the rule above a code block, is a `Line::decoration`:

```rust
use tuity::text::{Line, Prefix, Span, Text};

let bar = Prefix::repeated(vec![Span::raw("│ ")]);
let text = Text::new(vec![
    Line::decoration(vec![Span::raw("╭─ sh")]),
    Line::raw("cargo test").with_prefix(bar),
]);
assert_eq!(text.plain(), "cargo test");
```

Neither is copied or found by a search. A drag that starts on a prefix selects from the start of the row beside it. To put one prefix ahead of another, such as an indent before a gutter, use `with_outer_prefix`.

## Hyperlinks

A span made with `Span::link(text, url)`, or any span given `.with_link(url)`, is a hyperlink. It draws in the theme's `Role::Link` style under the span's own style. The screen writes it inside an OSC 8 sequence, so a terminal that supports OSC 8 makes it clickable. The URL is sanitized first: control characters are removed and anything outside printable ASCII is percent-encoded, so it cannot end the sequence early.

`parse_ansi` turns the OSC 8 links in a program's output into linked spans. For a terminal that prints OSC 8 as garbage, set `SessionOptions::hyperlinks` to `false`; the text still draws in the link style.

A click on a link returns `TranscriptResponse::Clicked` like any click, and `link_at(hit)` returns its URL. The transcript never opens a link itself; the app decides:

```rust
use std::sync::Arc;

use tuity::widgets::{Transcript, TranscriptResponse};

/// The URL of the link a click landed on, if it landed on one.
fn clicked_link(transcript: &Transcript, response: &TranscriptResponse) -> Option<Arc<str>> {
    let TranscriptResponse::Clicked(hit) = response else { return None };
    transcript.link_at(*hit)
}
```

## Markdown

To render blocks as Markdown, and to stream long replies cheaply, see [Markdown](markdown.md).

## Inline mode

In an inline viewport, the transcript moves finished blocks into the terminal's own scrollback. The source marks a block finished with `is_final`. See [committing to scrollback](fullscreen-vs-inline.md#committing-to-scrollback).

[`Transcript`]: https://docs.rs/tuity/latest/tuity/widgets/struct.Transcript.html
[`TranscriptSource`]: https://docs.rs/tuity/latest/tuity/widgets/trait.TranscriptSource.html
