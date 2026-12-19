# The transcript

[`Transcript`] is a virtualized list of text blocks: the widget a chat, a log, or an agent's session is built on. Its cost per frame follows the rows on screen and the blocks that changed, not the length of the list. At 10,000 blocks an idle frame costs about the same as at 100 (see [the benchmarks](../benchmarks/phase-2.md)).

## How it stays fast

- Each block's wrapped layout is cached by block id, version, and width. An idle frame builds nothing, and a streaming block rebuilds only itself.
- Only blocks in or near the viewport are built. The rest keep an estimated height, corrected when they scroll into view, without the viewport jumping at the bottom.
- Heights live in a Fenwick tree, so finding the block at a row is O(log n).
- One layout serves drawing, hit-testing, and selection, so the three never disagree.

## The source

The app keeps its own data and implements [`TranscriptSource`] over it. The transcript asks for a block's text only when its version or the width changed.

```rust
use tuirs::app::{Role, Theme};
use tuirs::core::text::{BlockId, Line, Text, Version};
use tuirs::widgets::TranscriptSource;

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

The rules the source keeps:

- **Ids are stable.** A block keeps its id for its whole life. Reusing an id for different content shows stale text.
- **Bump the version on every change.** The version is the only way the transcript learns a block changed.
- **`build` is pure.** It is called at whatever time the transcript needs the block, possibly never for blocks that stay off screen.

## Drawing and input

Lend the source on each call, as `examples/chat.rs` does:

```rust,ignore
self.transcript.lend(&self.log).draw(frame, area, theme);
let response = self.transcript.lend(&self.log).handle(input, cx);
```

The transcript scrolls with the wheel, arrow keys, Page Up and Page Down, Home and End. It sticks to the bottom while new rows arrive, until the user scrolls up, and sticks again once they return to the bottom.

## Selection and hit-testing

A press and drag selects text; a double click selects a word and a triple click a line. When the drag ends the response is `TranscriptResponse::SelectionChanged`, and `selected_text(&source)` returns the text with rows that only wrapping split joined back together. Queue `Effect::Copy` with it to copy through OSC 52.

`hit_test(point)` maps a cell to the block and text offset drawn there last frame, for folding a tool call on click, for example. A single click also answers `TranscriptResponse::Clicked` with the same hit.

## Inline mode

In an [inline viewport](fullscreen-vs-inline.md), the transcript commits finished blocks to the terminal's own scrollback. Mark a block finished with `is_final`, as `examples/inline_chat.rs` does:

```rust,ignore
fn is_final(&self, index: usize) -> bool {
    index + 1 < self.messages.len() || !self.streaming
}
```

The transcript commits its leading final blocks once, in order, and stops drawing them. Committed blocks must stay at the front of the source. On a fullscreen screen `is_final` is ignored.

[`Transcript`]: https://docs.rs/tuirs/latest/tuirs/widgets/struct.Transcript.html
[`TranscriptSource`]: https://docs.rs/tuirs/latest/tuirs/widgets/trait.TranscriptSource.html
