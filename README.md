# tuirs

A terminal UI library for Rust whose frame cost follows the visible rows and the blocks that changed, not the length of what it shows. It is built for apps that stream into a long transcript: chat clients, coding agents, log viewers.

## Why

An app that rebuilds and re-wraps its whole transcript every frame gets slower as the session grows. tuirs caches each block's wrapped layout by id, version, and width, builds only the blocks in view, and draws a frame only when the app asked for one. Measured over a generated transcript at 120 x 40 cells (median time per frame, from [`docs/benchmarks/phase-2.md`](docs/benchmarks/phase-2.md)):

| Scenario | Items | Rebuild each frame (ratatui) | tuirs |
|----------|------:|-----------------------------:|------:|
| Idle frame | 100 | 548 µs | 52 µs |
| Idle frame | 10,000 | 8.32 ms | 60 µs |
| Streaming append | 100 | 824 µs | 74 µs |
| Streaming append | 10,000 | 8.91 ms | 67 µs |
| Scroll back | 10,000 | 8.05 ms | 112 µs |
| Resize | 10,000 | 7.20 ms | 338 µs |

The ratatui column reproduces one app's per-frame work on ratatui, not ratatui at its best: an app that caches its own layout gets much of the same gain. tuirs makes that the default.

## Example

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

More in [`crates/tuirs/examples`](crates/tuirs/examples): one per widget, a streaming `chat`, and `inline_chat`, which leaves the conversation in the terminal's scrollback.

## How it differs from ratatui

- **Retained widgets, no retained tree.** The app owns its widgets across frames; they keep view state (caret, scroll, selection) and cached layout. tuirs keeps no tree of them: the app draws and routes input itself, helped by a focus tree rebuilt each frame.
- **Redraw on demand.** A frame is drawn only when a handler asked for one, at most once per frame interval. Widgets report their next wake-up instead of reading the clock.
- **A virtualized transcript.** [`Transcript`](docs/guide/transcript.md) draws a list of any length in time proportional to the rows on screen.
- **Inline viewport.** An app can draw below the prompt and commit finished rows to the terminal's own scrollback.
- **The event loop included.** `run` owns the session, input, and frame pacing; `Driver` lets an async app turn the loop from its own `select!`.
- **Own types at the boundary.** No crossterm type appears in the public API.
- **Headless tests.** `TestWindow` sends keys by notation, advances a fake clock, and counts frames.

## Guides

1. [Getting started](docs/guide/getting-started.md)
2. [The widget contract](docs/guide/widget-contract.md)
3. [The transcript](docs/guide/transcript.md)
4. [Focus and popups](docs/guide/focus-and-popups.md)
5. [Testing](docs/guide/testing.md)
6. [Fullscreen versus inline](docs/guide/fullscreen-vs-inline.md)
7. [Migrating from ratatui](docs/guide/migrating-from-ratatui.md)

## Status

Pre-release (0.1). The API may change before 1.0. Minimum supported Rust version: 1.85. Platform notes are in [Platform support](#platform-support).

## Platform support

Linux and macOS are the primary targets, and CI runs the tests on Windows too. Windows Terminal has not been checked by hand yet; known gaps will be listed here.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT), at your option.
