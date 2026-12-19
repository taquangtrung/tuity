# Fullscreen versus inline

A tuirs app draws in one of two viewports, chosen in [`RunOptions`].

| | Fullscreen | Inline |
|---|---|---|
| Where it draws | The alternate screen, the whole terminal | A live region below the shell's prompt |
| What stays after exit | Nothing: the shell's screen comes back | Everything committed to scrollback, plus the last live region |
| Scrolling back | The app scrolls its own transcript | The terminal's own scrollback |
| Mouse | Reported to the app by default | Left to the terminal, so its own selection works |
| Live height | The whole terminal | What `Application::measure` asks for, capped |

## Fullscreen

The default. `RunOptions::default()` enters the alternate screen, turns on bracketed paste, focus events, mouse reporting, and the kitty keyboard protocol, and puts all of it back on exit or panic.

## Inline

`RunOptions::inline(max_rows)` draws a live region of at most `max_rows` rows below the prompt. The region is as tall as the app's [`Application::measure`] says, so it grows and shrinks with its content:

```rust,no_run
use tuirs::app::{Application, EventCx, Frame, Role, Theme};
use tuirs::backend::{Input, TerminalError};
use tuirs::runtime::{RunOptions, run};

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
    fn measure(&self, _width: u16) -> u16 {
        1
    }
}

fn main() -> Result<(), TerminalError> {
    run(RunOptions::inline(10), |_waker| Status)?;
    Ok(())
}
```

The runtime asks for the measure before each frame and again after drawing, so a frame that committed rows or grew a block settles its height within the same frame.

### Committing to scrollback

Rows the app is done with are committed above the live region, into the terminal's scrollback, and never written again. The [`Transcript`] does this for blocks its source marks final (see [the transcript](transcript.md#inline-mode)); any widget can commit a cached block with `frame.commit(block, gap)`, which returns `false` on a fullscreen screen.

`examples/inline_chat.rs` is the inline counterpart of `examples/chat.rs`: each message goes to scrollback once its reply has finished streaming.

### Limits

- **Committed rows keep the width they were committed at.** On a resize the terminal reflows or truncates them as it does any other output; tuirs cannot rewrap them. The live region is repainted at the new width.
- **The live region is at most the terminal's height**, and at most `max_rows`. The app draws into what fits; a transcript keeps its newest rows in view.
- **Mouse reporting is off** by default, so the terminal's own selection and wheel scrolling work. Turn it on through `RunOptions::session` if the app needs clicks, at the cost of the terminal's selection.

[`RunOptions`]: https://docs.rs/tuirs/latest/tuirs/runtime/struct.RunOptions.html
[`Application::measure`]: https://docs.rs/tuirs/latest/tuirs/app/trait.Application.html#method.measure
[`Transcript`]: https://docs.rs/tuirs/latest/tuirs/widgets/struct.Transcript.html
