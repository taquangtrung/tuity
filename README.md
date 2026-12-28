# Tuity

Tuity is a terminal UI library for Rust whose frame cost follows the visible rows and the blocks that changed, not the length of what it shows. It is built for apps that stream into a long transcript: chat clients, coding agents, log viewers.

## Why

An app that streams into a long transcript should not slow down as the session grows. Tuity caches each block's wrapped layout by id, version, and width, builds only the blocks in view, and draws a frame only when the app asked for one, so the cost of a frame follows the rows on screen. Median time per frame over a generated transcript at 120 x 40 cells:

| Scenario | 100 items | 1,000 items | 10,000 items |
|----------|----------:|------------:|-------------:|
| Idle frame | 52 µs | 49 µs | 60 µs |
| Streaming append | 74 µs | 61 µs | 67 µs |
| Scroll back | 140 µs | 137 µs | 112 µs |
| Resize | 298 µs | 289 µs | 338 µs |

The benchmark method, its rebuild-every-frame baseline, and how to run it are in [`docs/benchmarks`](https://github.com/taquangtrung/tuity/blob/main/docs/benchmarks/README.md).

## Gallery

Each picture is drawn by the `gallery` example, in one of the built-in themes.

A streamed Markdown reply, a command's folded output, an editor with suggestions, and a notice, in `nord`:

![A chat showing a Markdown reply with highlighted code and a table, above an editor offering commands](https://raw.githubusercontent.com/taquangtrung/tuity/main/docs/images/chat.svg)

A tree, a context menu, a line to drag, a sorted table, a rule, and a list, in `catppuccin`:

![A file tree with an open menu beside a table of jobs and a list of commands](https://raw.githubusercontent.com/taquangtrung/tuity/main/docs/images/browse.svg)

Fields, a select, a checkbox, buttons, a picker, and a dialog, in `gruvbox`:

![A sign-up form beside a command picker, with a dialog above them](https://raw.githubusercontent.com/taquangtrung/tuity/main/docs/images/form.svg)

A sparkline, bars, progress, a spinner, and an image drawn as cells, in `dracula`:

![A load chart above bars, progress bars, and a picture of a ball](https://raw.githubusercontent.com/taquangtrung/tuity/main/docs/images/charts.svg)

A diff, in `solarized-light`:

![A highlighted diff with the changed words marked](https://raw.githubusercontent.com/taquangtrung/tuity/main/docs/images/diff.svg)

## Example

```rust,no_run
use tuity::prelude::*;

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

More in [`crates/tuity/examples`](https://github.com/taquangtrung/tuity/tree/main/crates/tuity/examples): one per widget, a streaming Markdown `chat`, `inline_chat`, which leaves the conversation in the terminal's scrollback a block at a time, `hyperlinks`, which reports a clicked link, `suspend`, which opens an editor, `async_loop`, which runs an app inside a tokio program, `markdown`, which renders a model's replies, and on the view tier `form`, `dialog`, `keymap`, `scroll`, and `view_chat`.

## Design

- **Retained widgets, two ways to hold them.** Widgets keep view state (caret, scroll, selection) and cached layout across frames. On the low-level tier the app owns them, draws them, and routes input itself, helped by a focus tree rebuilt each frame. On the [view tier](https://github.com/taquangtrung/tuity/blob/main/docs/guide/view-tier.md) the app describes its screen as a tree built from its state, with a callback per change, and a store keeps the widgets by id.
- **Redraw on demand.** A frame is drawn only when a handler asked for one, at most once per frame interval. Widgets report their next wake-up instead of reading the clock.
- **A virtualized transcript.** [`Transcript`](https://github.com/taquangtrung/tuity/blob/main/docs/guide/transcript.md) draws a list of any length in time proportional to the rows on screen, jumps to any block, folds long ones, and searches its text.
- **Text selection anywhere.** A transcript and the editors select their own text; `ScreenSelection` selects and copies whatever else is on screen.
- **Lists, tables, and tabs.** [`List` and `Table`](https://github.com/taquangtrung/tuity/blob/main/docs/guide/lists-and-tables.md) are lent the app's rows and draw only those on screen, with fixed, percent, or flexible columns, sortable titles, and multi-select; `Tabs` picks the page.
- **Rebindable keys.** Each stock widget runs its keys through a `Keymap` the app can change: rebind, unbind, or bind a sequence such as `g g`.
- **Hyperlinks.** A span can carry a URL, drawn as a sanitised OSC 8 link; a click reports it through `Transcript::link_at`, and the app decides what to open.
- **Markdown.** With the `markdown` feature, `render_markdown` renders a model's Markdown into a transcript block: headings, lists, quotes, code, tables, and links, with list and quote rows wrapped under their markers, and quote bars left out of a copy; `MarkdownLog` holds streamed replies as a transcript source, each Markdown block its own transcript block, so a token rebuilds only the last ones. Code blocks can be framed. With the `syntax` feature, they are highlighted by the language their fence names.
- **Diffs.** `render_diff` shows a unified diff on bands to the right edge, with the changed words marked and optional line numbers.
- **Scroll containers.** On the view tier, `scroll(child)` shows a slice of a tall or wide child, scrolled by the wheel and the Page keys, and Tab scrolls the focused control into view.
- **Inline viewport.** An app can draw below the prompt and commit finished rows to the terminal's own scrollback.
- **Output for screen readers.** With `RunOptions::plain`, finished text is printed once, in order, and only the line being typed is ever rewritten.
- **The event loop included.** `run` owns the session, input, and frame pacing; `run_async` does the same inside an async program, on any async runtime, and `Driver` lets an app turn the loop itself. A handler can lend the terminal to an editor or a shell and get it back.
- **Own types at the boundary.** No crossterm type appears in the public API.
- **Pictures and charts.** `Image` draws by the kitty protocol, Sixel, or cells; `Sparkline` and `BarChart` draw small charts.
- **Themes.** The theme can follow the terminal's background, be one of seven built in, or be read from a file. `NO_COLOR` is respected.
- **Headless tests.** `TestWindow` sends keys by notation, advances a fake clock, and counts frames; `TreeWindow` does the same for a view app and finds controls by their text.

## Guides

1. [Getting started](https://github.com/taquangtrung/tuity/blob/main/docs/guide/getting-started.md)
2. [The widget contract](https://github.com/taquangtrung/tuity/blob/main/docs/guide/widget-contract.md)
3. [Focus and popups](https://github.com/taquangtrung/tuity/blob/main/docs/guide/focus-and-popups.md)
4. [Lists, tables, and tabs](https://github.com/taquangtrung/tuity/blob/main/docs/guide/lists-and-tables.md)
5. [The transcript](https://github.com/taquangtrung/tuity/blob/main/docs/guide/transcript.md)
6. [Markdown](https://github.com/taquangtrung/tuity/blob/main/docs/guide/markdown.md)
7. [Fullscreen versus inline](https://github.com/taquangtrung/tuity/blob/main/docs/guide/fullscreen-vs-inline.md)
8. [The view tier](https://github.com/taquangtrung/tuity/blob/main/docs/guide/view-tier.md)
9. [Testing](https://github.com/taquangtrung/tuity/blob/main/docs/guide/testing.md)

## Status

Version 0.1.0. The API may change between minor versions until 1.0. Minimum supported Rust version: 1.88. Platform notes are in [Platform support](#platform-support).

## Platform support

Linux and macOS are the primary targets: CI runs the tests on both for every push and pull request. Windows support is experimental: CI lints it on every push but runs the tests only when started by hand, and Windows Terminal has not been checked by hand yet. Of the Windows consoles, only Windows Terminal is asked for its background and for pictures.

## License

Licensed under either of [Apache License, Version 2.0](https://github.com/taquangtrung/tuity/blob/main/LICENSE-APACHE) or [MIT license](https://github.com/taquangtrung/tuity/blob/main/LICENSE-MIT), at your option.
