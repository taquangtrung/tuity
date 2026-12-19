# Getting started

A tuirs app is a struct that implements [`Application`]: the runtime hands it each input and each message posted from another thread, and draws it when it asked for a frame. Nothing is drawn unless the app asks, so an idle app costs nothing.

## Add the dependency

```toml
[dependencies]
tuirs = "0.1"

[dev-dependencies]
tuirs = { version = "0.1", features = ["testing"] }
```

The `testing` feature adds [`TestWindow`], a headless window for tests. The `event-stream` feature adds an async input stream for apps that run their own `select!` loop.

## A first app

This counter shows a number, raises it on `+`, and quits on `q`.

```rust,no_run
use tuirs::app::{Application, EventCx, Frame, Role, Theme};
use tuirs::backend::{Input, TerminalError};
use tuirs::core::key::KeyCode;
use tuirs::runtime::{RunOptions, run};

#[derive(Default)]
struct Counter {
    count: u32,
}

impl Application for Counter {
    type Message = ();

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
        let Input::Key(key) = input else { return };
        match key.code {
            KeyCode::Char('+') => self.count += 1,
            KeyCode::Char('q') => return cx.quit(),
            _ => return,
        }
        cx.request_redraw();
    }

    fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}

    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        let text = format!("count: {} (+ to raise, q to quit)", self.count);
        frame.draw_str(frame.area(), &text, theme.style(Role::Text));
    }
}

fn main() -> Result<(), TerminalError> {
    run(RunOptions::default(), |_waker| Counter::default())?;
    Ok(())
}
```

Three things to notice:

- `handle` calls [`EventCx::request_redraw`] only when something changed. An input that changes nothing draws no frame.
- `draw` paints the whole frame from the app's state. There is no retained widget tree to keep in sync.
- [`run`] sets the terminal up, restores it on exit or panic, and returns the app when it quits.

## Posting from other threads

`run` passes a [`Waker`] to the closure that builds the app. Any thread can post a message through it; the runtime hands each message to `update`. The `chat` example streams a reply word by word this way:

```sh
cargo run --example chat
```

## Next

- [The widget contract](widget-contract.md): how widgets take input and draw.
- [The transcript](transcript.md): a long, streaming list that stays fast.
- [Testing](testing.md): drive an app headless and read back its cells.
- [Fullscreen versus inline](fullscreen-vs-inline.md): drawing below the prompt instead of on the alternate screen.

[`Application`]: https://docs.rs/tuirs/latest/tuirs/app/trait.Application.html
[`TestWindow`]: https://docs.rs/tuirs/latest/tuirs/testing/struct.TestWindow.html
[`EventCx::request_redraw`]: https://docs.rs/tuirs/latest/tuirs/app/struct.EventCx.html#method.request_redraw
[`run`]: https://docs.rs/tuirs/latest/tuirs/runtime/fn.run.html
[`Waker`]: https://docs.rs/tuirs/latest/tuirs/runtime/struct.Waker.html
