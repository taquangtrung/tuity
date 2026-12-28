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
- `event-stream`: `run_async`, for an app [inside an async program](#inside-an-async-program), and an async input stream.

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

## Inside an async program

With the `event-stream` feature, [`run_async`] runs an app without blocking the other tasks. It takes the app, a stream of messages in place of the `Waker`, and a function that sleeps, so any async runtime will do. With tokio:

```rust,ignore
let (sender, messages) = tokio::sync::mpsc::channel(16);
tokio::spawn(fetch_replies(sender));
let messages = tokio_stream::wrappers::ReceiverStream::new(messages);
let app = run_async(RunOptions::default(), app, messages, tokio::time::sleep).await?;
```

The app runs on after the last message. A view app runs as `ViewApp::new(app)`. The whole program is in the `async_loop` example:

```sh
cargo run --example async_loop --features event-stream
```

For a loop with more to wait for, make a [`Driver`] and turn it yourself: feed it from [`input_stream`] and wake it at the time `driver.turn()` returns.

## A theme that fits the terminal

An app draws in the theme `Application::theme` returns, [`Theme::dark`] unless it says otherwise. To follow the terminal instead, ask it for its background once, before the app runs, and return the theme that fits:

```rust,no_run
use tuity::backend::TerminalTraits;
use tuity::style::Theme;

let theme = Theme::for_background(TerminalTraits::probe().background);
```

A terminal that does not say counts as dark. `probe` waits at most a second, and only for the rare terminal that answers nothing at all.

## Terminals without colour

When the user sets `NO_COLOR`, or `TERM` is `dumb`, the app is drawn in its theme without the colours, as [`Theme::without_color`] makes it. Selected text is reversed, errors and warnings are bold, changed words in a diff are underlined, and pictures drawn as cells use characters of different weight. Attributes a theme sets itself are kept, so give a custom role one if only its colour sets it apart. For styles that do not come from the theme, `Frame::color_depth` says while drawing whether there are colours.

## Themes in files

[`Theme::parse`] reads a theme from text, so an app can be restyled without building it again. Each line is `name = "value"`:

```toml
base = "nord"                  # the built-in theme the rest changes
color.sand = "#d0b080"         # a colour to use by name
accent = "sand bold"
selection = "on 238"           # one of the 256 colours
error = "bright-red underline"
"syntax.keyword" = "sand"      # a custom role
spinner = ". o O"
```

A style is a text colour, `on` and a background, and any of `bold`, `dim`, `italic`, `reversed`, `strike`, `hidden`, and `underline`, or its `curly-`, `dashed-`, `dotted-`, and `double-` forms. It replaces the whole style of its role. The roles are the fields of [`RoleStyles`]; a name with a dot in it is a custom role. A mistake is an error that names the line.

[`Theme::named`] gives a built-in theme: `dark` and `light`, which keep the terminal's own background, and `catppuccin`, `dracula`, `gruvbox`, `nord`, and `solarized-light`, which colour the whole screen of a fullscreen app. `Theme::names` lists them, for a settings screen.

[`RoleStyles`]: https://docs.rs/tuity/latest/tuity/style/struct.RoleStyles.html
[`Theme::named`]: https://docs.rs/tuity/latest/tuity/style/struct.Theme.html#method.named
[`Theme::without_color`]: https://docs.rs/tuity/latest/tuity/style/struct.Theme.html#method.without_color
[`Theme::parse`]: https://docs.rs/tuity/latest/tuity/style/struct.Theme.html#method.parse

## Pictures

An [`Image`] holds the pixels of a picture, four bytes each. Tuity reads no image files, so decode one with a crate such as `image` and hand over the bytes. Keep the image in the app: a clone shares the pixels, but a new one each frame is sent to the terminal again.

A picture is always drawn as cells holding two pixels each, which any terminal shows. Give the options what the terminal said it can do, and a fullscreen app draws it in full detail instead: by the kitty protocol, or by Sixel in terminals such as xterm, iTerm2, foot, and Windows Terminal.

```rust,no_run
use tuity::backend::TerminalTraits;
use tuity::image::Image;
use tuity::runtime::RunOptions;

let options = RunOptions::default().with_graphics(TerminalTraits::probe().graphics);
let red = Image::from_rgba(1, 1, vec![255, 0, 0, 255])?;
# Ok::<(), tuity::image::ImageError>(())
```

Show it with the `picture` control or the [`Picture`] widget, or anywhere in a widget with `Frame::draw_image`. Pictures scroll and are covered by popups as text is. Inline apps always draw them as cells, and Sixel draws in up to 256 colours chosen for each picture. The `pictures` example shows two.

[`Image`]: https://docs.rs/tuity/latest/tuity/image/struct.Image.html
[`Picture`]: https://docs.rs/tuity/latest/tuity/widgets/struct.Picture.html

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
[`run_async`]: https://docs.rs/tuity/latest/tuity/runtime/fn.run_async.html
[`Driver`]: https://docs.rs/tuity/latest/tuity/runtime/struct.Driver.html
[`input_stream`]: https://docs.rs/tuity/latest/tuity/backend/fn.input_stream.html
[`Waker`]: https://docs.rs/tuity/latest/tuity/runtime/struct.Waker.html
