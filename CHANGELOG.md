# Changelog

Notable changes to tuirs and tuirs-core are recorded here, in the format of [Keep a Changelog](https://keepachangelog.com/en/1.1.0/): one line per change, saying what changed for an app author, and every breaking change under **Changed** or **Removed** with what to use instead.

## [0.1.0]

The first release.

### Added

- `tuirs-core`: cell geometry, styles with colour downgrade, keys with emacs and vim notation, grapheme-aware text width, styled text with ANSI parsing, wrapping with a two-way offset map, a layout cache keyed by block id, version, and width, and a damage-tracked cell buffer.
- Terminal backend: a session that restores the terminal on drop and on panic, input translated into tuirs's own types, and a screen that writes only changed cells inside synchronized output.
- The widget contract, `Frame` with an overlay layer, `Theme`, a focus tree with traps and popovers, and queued effects (OSC 52 copy, notifications, title, cursor shape, OSC 8 links).
- `run` and `Driver`: an event loop that draws only on request, at most once per frame interval, and can be driven from an async app's own loop.
- Widgets: `Transcript` (virtualized, cached, with selection), `TextField`, `TextArea`, `Picker`, `Popup`, `ContextMenu`, `StatusLine`, `Paragraph`, `Block`, `Rule`, `Fill`, and `Spinner`.
- An inline viewport: a live region below the prompt that commits finished transcript blocks to the terminal's own scrollback (`RunOptions::inline`).
- `TestWindow` and `draw_widget` behind the `testing` feature.
- An example per widget, a streaming `chat`, and `inline_chat`; guides under `docs/guide`.

[0.1.0]: https://github.com/taquangtrung/tuirs/releases/tag/v0.1.0
