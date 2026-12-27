# Getting started

A Tuity app is a struct the runtime hands each input to, and asks to draw. Nothing is drawn unless the app asks for a frame, so an idle app costs nothing.

Tuity has two tiers, and an app picks one:

- **The low-level tier.** The app implements [`Application`], owns its widgets, and routes input to them itself. This guide starts here.
- **The view tier.** The app implements `view`, which describes the screen as a tree built from its state, and Tuity keeps the widgets. See [the view tier](view-tier.md).

Both tiers share the same widgets, focus rules, and runtime.

## Add the dependency

```sh
cargo add tuity
cargo add --dev tuity --features testing
```

The `testing` feature adds [`TestWindow`], a headless window for tests. The other features are:

- `markdown`: renders Markdown into transcript blocks (see [Markdown](markdown.md)).
- `syntax`: `markdown` plus highlighted code blocks.
- `syntax-core`: `syntax` without its bundled grammars, for an app that [adds its own](markdown.md#highlighting-code).
- `event-stream`: an async input stream, for an app that runs its own `select!` loop.

## A first app

This counter shows a number, raises it on `+`, and quits on `q`.

```rust,no_run
use tuity::backend::TerminalError;
use tuity::input::Input;
use tuity::key::KeyCode;
use tuity::runtime::{RunOptions, run};
use tuity::style::{Role, Theme};
use tuity::ui::{Application, EventCx, Frame};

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
- `draw` paints the whole frame from the app's state. There is no widget tree to keep in sync.
- [`run`] sets up the terminal, restores it on exit or panic, and returns the app when it quits.

## Posting from other threads

`run` passes a [`Waker`] to the closure that builds the app. Any thread can post a message through it, and the runtime hands each message to `update`. The `chat` example streams a reply word by word this way:

```sh
cargo run --example chat --features markdown
```

## A theme that fits the terminal

An app draws in the theme `Application::theme` returns, [`Theme::dark`] unless it says otherwise. To follow the terminal instead, ask it for its background once, before the app runs, and return the theme that fits:

```rust,no_run
use tuity::backend::TerminalTraits;
use tuity::style::Theme;

let theme = Theme::for_background(TerminalTraits::probe().background);
```

A terminal that does not say counts as dark. `probe` waits at most a second, and only for the rare terminal that answers nothing at all.

## The guides

Read them in this order, or jump to the one you need:

1. [The widget contract](widget-contract.md): how widgets take input, draw, and bind keys.
2. [Focus and popups](focus-and-popups.md): routing input through the focus tree, and drawing above the screen.
3. [Lists, tables, and tabs](lists-and-tables.md): rows of the app's data, of any length.
4. [The transcript](transcript.md): a long, streaming list of text blocks that stays fast.
5. [Markdown](markdown.md): rendering and streaming a model's replies.
6. [Fullscreen versus inline](fullscreen-vs-inline.md): drawing below the prompt instead of on the alternate screen.
7. [The view tier](view-tier.md): describing the screen as a tree instead of routing input by hand.
8. [Testing](testing.md): driving an app headless and reading back its cells.

[`Application`]: https://docs.rs/tuity/latest/tuity/ui/trait.Application.html
[`TestWindow`]: https://docs.rs/tuity/latest/tuity/testing/struct.TestWindow.html
[`EventCx::request_redraw`]: https://docs.rs/tuity/latest/tuity/ui/struct.EventCx.html#method.request_redraw
[`Theme::dark`]: https://docs.rs/tuity/latest/tuity/style/struct.Theme.html#method.dark
[`run`]: https://docs.rs/tuity/latest/tuity/runtime/fn.run.html
[`Waker`]: https://docs.rs/tuity/latest/tuity/runtime/struct.Waker.html
