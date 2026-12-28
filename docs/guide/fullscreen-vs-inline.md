# Fullscreen versus inline

A Tuity app draws in one of two viewports, chosen in [`RunOptions`]. A third, [plain](#plain-for-screen-readers), is for screen readers.

|                | Fullscreen             | Inline                                   |
|----------------|------------------------|------------------------------------------|
| Where it draws | The alternate screen   | A live region below the prompt           |
| After exit     | Nothing stays          | Committed rows and the last live region  |
| Scrolling back | The app scrolls itself | The terminal's own scrollback            |
| Mouse          | Reported to the app    | Left to the terminal's selection         |
| Live height    | The whole terminal     | What `Application::measure` asks, capped |

## Fullscreen

Fullscreen is the default. `RunOptions::default()` enters the alternate screen and turns on bracketed paste, focus events, mouse reporting, and the kitty keyboard protocol. It puts all of it back on exit or panic.

## Inline

`RunOptions::inline(max_rows)` draws a live region of at most `max_rows` rows below the prompt. The region is as tall as the app's [`Application::measure`] says, so it grows and shrinks with its content:

```rust,no_run
use tuity::backend::TerminalError;
use tuity::input::Input;
use tuity::runtime::{RunOptions, run};
use tuity::style::{Role, Theme};
use tuity::ui::{Application, EventCx, Frame};

struct Status;

impl Application for Status {
    type Message = ();

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
        if matches!(input, Input::Key(_)) {
            cx.quit();
        }
    }

    fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}

    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        frame.draw_str(frame.area(), "working... any key stops", theme.style(Role::Accent));
    }

    /// One row, whatever the width.
    fn measure(&self, _width: u16) -> usize {
        1
    }
}

fn main() -> Result<(), TerminalError> {
    run(RunOptions::inline(10), |_waker| Status)?;
    Ok(())
}
```

The runtime asks for the measure before each frame and again after drawing. A frame that committed rows or grew a block therefore settles its height within the same frame.

### Committing to scrollback

Rows the app is done with are committed above the live region, into the terminal's scrollback, and never written again.

A [`Transcript`] commits the blocks its source marks final with `is_final`. A source of whole messages can mark every message final except a last one that is still streaming:

```rust
use tuity::style::Theme;
use tuity::text::{BlockId, Text, Version};
use tuity::widgets::TranscriptSource;

struct Chat {
    messages: Vec<String>,
    streaming: bool,
}

impl TranscriptSource for Chat {
    fn len(&self) -> usize {
        self.messages.len()
    }

    fn id(&self, index: usize) -> BlockId {
        BlockId(index as u64)
    }

    /// Messages only grow, so their length is a version.
    fn version(&self, index: usize) -> Version {
        Version(self.messages[index].len() as u64)
    }

    fn build(&self, index: usize, _width: u16, _theme: &Theme) -> Text {
        Text::raw(self.messages[index].clone())
    }

    fn is_final(&self, index: usize) -> bool {
        index + 1 < self.messages.len() || !self.streaming
    }
}

let chat = Chat { messages: vec!["Hi".into(), "Hello, how".into()], streaming: true };
assert!(chat.is_final(0));
assert!(!chat.is_final(1));
```

The transcript commits its leading final blocks once, in order, and stops drawing them, so committed blocks must stay at the front of the source. On a fullscreen screen `is_final` is ignored.

A [`MarkdownLog`](markdown.md#streaming-a-long-reply) goes further: it marks each block of a streaming reply final as soon as more text can no longer change it. `examples/inline_chat.rs`, the inline counterpart of `examples/chat.rs`, uses this to send a long reply to the scrollback a block at a time while it streams.

Any other widget can commit a cached block with `frame.commit(block, gap)`, which returns `false` on a fullscreen screen.

### Limits of inline

- **Committed rows keep the width they were committed at.** On a resize the terminal reflows or truncates them like any other output; Tuity cannot rewrap them. The live region is repainted at the new width.
- **The live region is at most the terminal's height**, and at most `max_rows`. The app draws into what fits, and a transcript keeps its newest rows in view.
- **Mouse reporting is off** by default, so the terminal's own selection and wheel scrolling work. If the app needs clicks, turn it on through `RunOptions::session`, at the cost of the terminal's selection.

## Plain, for screen readers

A screen reader reads out what a terminal is sent, so an app that redraws is hard to follow. `RunOptions::plain()` never redraws. It prints each finished row once, as text without styles, and below them shows only the row with the cursor. Typing writes only the characters that changed.

An app that commits its transcript to the scrollback works as it is. Offer the choice as an option of your own, since a terminal does not say whether a screen reader is running:

```sh
cargo run --example inline_chat --features markdown -- --plain
```

- **Only committed rows and the row with the cursor are shown.** A status line, a list, or a dialog is not. Commit what the user must hear, and offer another way to do what a menu does.
- **A streaming block is printed once it is final**, not word by word.

[`RunOptions`]: https://docs.rs/tuity/latest/tuity/runtime/struct.RunOptions.html
[`Application::measure`]: https://docs.rs/tuity/latest/tuity/ui/trait.Application.html#method.measure
[`Transcript`]: https://docs.rs/tuity/latest/tuity/widgets/struct.Transcript.html
