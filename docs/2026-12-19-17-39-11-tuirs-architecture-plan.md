# tuirs architecture plan

This is the overview of tuirs: what each part is, what it owns, how the parts connect, and what each phase must deliver. Read it first. The task-level detail (test names, signatures, task order) lives in the five phase plans linked under [Phases](#phases); where this document and a phase plan disagree on a signature, the phase plan wins.

**spec:** `.agents/specs/2026-12-19-16-12-47-tuirs-specs.md`

## Goal

summer-code rebuilds and re-wraps its whole transcript on every frame, so frame cost grows with session length. tuirs is a standalone TUI workspace whose frame cost depends on the visible rows plus the blocks that changed, and it replaces ratatui in summer-code.

## Design principles

- **Integer cell geometry.** Positions and sizes on screen are `u16` cells. Scroll offsets and row counts are `usize`, so a transcript longer than 65,535 rows still scrolls.
- **Cached text layout.** A block's wrapped layout is keyed by block id, content version and width. It is rebuilt only when the version or the width changes.
- **One layout pass.** The same layout serves drawing, hit-testing and selection, so the three can never disagree.
- **No retained widget tree.** The app owns its widgets and lends data to them per call. Widgets are fully controlled: values arrive as props, changes leave as responses, and only view state (caret, scroll, open list) stays inside.
- **Stable widget ids.** Every widget has an id. It is the focus stop in phase 2 and the store key in phase 5.
- **Redraw on demand.** A frame is drawn only when something marked the app dirty, at most once per frame interval. Widgets report their next wake-up time and never read the clock directly.
- **Own types at the boundary.** No crossterm type appears in the public API. crossterm is named only inside `backend`.
- **No dependency on misty or ratatui.** Pixel-free code is copied from misty under tuirs names; misty itself is never changed.

## Workspace and layers

Three workspace members: `crates/tuirs-core` (pure data and text, no terminal crate), `crates/tuirs` (everything that touches a terminal or a widget), and `benches/replay` (the `tuirs-bench` member). Edition 2024, `rust-version = "1.85"`, with `missing_docs`, `unsafe_code` denied workspace-wide.

Inside `crates/tuirs`, a module may import only the layers below it. `tests/layers.rs` enforces this order, the crossterm confinement, and that `tuirs-core` names no terminal crate.

```text
+----------------------------------------------------------+
| view      element tree, store, controls       (phase 5)  |
+----------------------------------------------------------+
| testing   TestWindow, draw_widget   (feature `testing`)  |
+----------------------------------------------------------+
| runtime   run, Driver, Waker, frame pacing               |
+----------------------------------------------------------+
| widgets   transcript, editors, picker, overlays, statics |
+----------------------------------------------------------+
| app       Widget, Frame, Theme, FocusTree, EventCx,      |
|           Application                                    |
+----------------------------------------------------------+
| backend   session, input, screen output, OSC, inline     |
+----------------------------------------------------------+
| tuirs-core (separate crate)                              |
|           geometry, style, keys, text, cells, ports      |
+----------------------------------------------------------+
```

## Components

### Core (`tuirs-core`)

- **Geometry:** `Point`, `Size`, `Rect` in cells, with intersection, inset and edge splits that saturate to empty instead of underflowing.
- **Style:** `Color` (default, indexed, RGB) with downgrade to 256 or 16 colours, attribute flags, underline styles, and a `Style` whose `patch` keeps the unset fields of its base. Phase 2 adds an optional hyperlink id for OSC 8.
- **Keys:** `Key`, `KeyCode`, `Mods`, and a notation parser that accepts both emacs (`C-x`) and vim (`<c-x>`) spellings, round-trips through display, and names the bad token on error.
- **Text width:** per grapheme cluster. Truncation and fitting never split a wide cluster.
- **Styled text:** `Span`, `Line`, `Text`. Newlines inside a span start a new line. Sanitizing expands tabs to the next stop and replaces other control characters with a visible placeholder. ANSI SGR input parses into styled spans; malformed escapes are skipped.
- **Wrapping:** `wrap` returns a `TextLayout` of visual rows with a two-way mapping between byte offsets and row and column. Zero width yields no rows.
- **Layout cache:** `LayoutCache` holds one text and layout per `BlockId`, reused while `Version` and width match, with a `retain` pass that drops blocks that no longer exist.
- **Cells:** `Cell`, `CellBuffer`, `Cursor`. Wide clusters occupy two cells with a continuation mark; overwriting one half blanks the other. `diff` yields only the changed runs, in row order.
- **Ports from misty:** fuzzy match, list state, motion, clock, scroll, and the line editor (made public, with cell offsets in place of pixel offsets). Anything only a pixel caller used is dropped.

### Backend

- **Session:** `TerminalSession` enters raw mode and the requested features (alternate screen, bracketed paste, mouse tracking, kitty keyboard), installs a panic hook that restores the terminal, restores on drop, and can suspend around an external editor. Colour depth is detected from `COLORTERM` and `TERM`. The enter and leave sequences come from pure builders so they are testable without a terminal.
- **Input:** `InputReader` translates crossterm events into the tuirs `Input` enum (key, paste, pointer button, pointer move, wheel, resize, focus). It offers a blocking read with timeout, a drain for typeahead, and an async stream behind the `event-stream` feature.
- **Screen:** `Screen` owns a front and a back `CellBuffer`. Each frame is diffed against the last, written as styled runs inside synchronized output, then swapped. The last completed frame stays readable for selection and copy. A raw write path carries bytes outside the cell grid.
- **OSC (phase 2):** pure builders for window title, OSC 52 copy (wrapped for tmux), OSC 8 links, cursor shape and notifications.
- **Inline (phase 4):** `InlineScreen` keeps a live region below rows it has committed to the terminal's own scrollback. Committed rows are never rewritten. A `Surface` trait covers both screen kinds so the runtime can drive either.
- **Errors:** setup and write failures return a typed `TerminalError`.

### App layer

- **`Widget`:** the contract is `id`, `handle(input, cx)` returning a response, `draw(frame, area, theme)`, and `measure(width)` returning rows, plus focus and wake-up hooks with defaults.
- **`Frame`:** a clipped drawing surface over a `CellBuffer` with a base layer and an overlay layer composited above it. It can draw a row range of a cached layout, which is what makes drawing proportional to visible rows.
- **`Theme`:** a palette, one `Style` per semantic `Role` (accent, border, dim, error, selection, text, title, warning), and spinner frames. Dark and light presets.
- **`FocusTree`:** rebuilt each frame from the rects widgets register. Tab order is registration order. Keys go to the focused widget then bubble to its container; pointer input goes to the topmost rect. Popovers trap focus, restore the previous focus on close, and are dismissed by a click outside. A focused id that is not registered this frame loses focus.
- **`EventCx`:** gives a widget the time, the size and the click count, and takes redraw requests, quit, and queued `Effect`s (copy, notify, title, cursor shape). Effects are queued, never written immediately.
- **`Application`:** what the runtime drives: `handle` for input, `update` for messages posted from other threads, `draw`, and an optional next wake-up.

### Widgets

- **Static:** paragraph, rule, fill (a line whose background reaches the right edge), block (borders and a truncated title, yielding its inner area), spinner (frame depends only on time passed).
- **Scroll view:** `ScrollState` with `usize` offsets, stick-to-bottom that follows growth until the user scrolls up, and an anchor row that stays in view across width changes.
- **Transcript:** a virtualized list of blocks over a `TranscriptSource` trait (length, id, version, build for a width, gap). It owns a `LayoutCache`, block heights, scroll and selection. An idle frame builds no block; bumping one version rebuilds one block; only blocks in or near the viewport are built. Heights of blocks never built are estimated and corrected when built, without making the viewport jump at the bottom. Selection granularity follows click count (cell, word, line), and copied text rejoins wrapped rows.
- **Editors:** text field and text area over the ported line editor, with cell wrapping, masking, growth to a maximum row count, and paste handling.
- **Picker:** a synchronous in-memory fuzzy list over a `PickerSource` trait. It reports the chosen source index, not the filtered row.
- **Overlays and bars:** popup (clears its area, traps focus, stays on screen near its anchor), context menu, and a status line that drops its lowest-priority segments first when narrow.

### Runtime

`Driver` is the loop over any input source and writer: it takes inputs and messages, and on each turn draws if dirty and the frame interval has passed, then returns the next wake-up. `run` wraps it with a real session and reader. `Waker` posts messages from any thread. Because `Driver` is a plain struct, an async app can drive it from its own `select!`; tuirs takes no async runtime dependency.

### Testing

`TestWindow` wraps a `Driver` over an in-memory writer and a substitute clock. It sends keys by notation, paste, click, drag, wheel, resize and messages, advances time, and exposes each cell's symbol and style, the rows as text, the cursor, queued effects and the frame count. `draw_widget` draws one widget alone for unit tests.

### View tier (phase 5)

Taken from misty's element tree. The app writes a `view` function returning an element tree, rebuilt on every input and frame. Controls are thin wrappers that map props onto a phase 2 widget. View state lives in a `Store` keyed by widget id, where the default id is the element's path and an explicit id overrides it. Callbacks are queued and run after the tree is dropped. There is no render-tree diff beyond which ids are new or gone, no signals, and no immediate mode. Layout is row and column in cells with fixed, flex, percent and auto extents. The low-level tier is unchanged, and an `Application` can embed a view tree in one area.

## Frame data flow

```text
terminal bytes
      |
      v
InputReader          crossterm event -> tuirs Input
      |
      v
Driver.input / Driver.message
      |
      v
Application.handle / update
      |
      v
FocusTree.dispatch   focused widget, then bubble; pointer to topmost rect
      |
      v
Widget.handle        returns a response; may request redraw, queue effects
      |
      v
Driver.turn          skip unless dirty and the frame interval has passed
      |
      v
Screen.begin_frame   cleared back buffer
      |
      v
Application.draw     widgets draw into Frame and register rects;
      |              Transcript draws visible rows from cached layouts
      v
Screen.present       diff against last frame, styled runs, synchronized output
      |
      v
effects written raw  title, OSC 52, notifications
      |
      v
next wake-up         earliest instant any widget asked for
```

## Phases

Each phase depends on the one before it. Phase exits are the gates; a phase is not done until its exit holds.

### Phase 1: core, backend, benchmark

Detail: [phase 1 plan](2026-12-19-16-14-52-tuirs-phase-1-core-backend-plan.md).

Delivers `tuirs-core` in full, the backend session, input and screen, the layers test, and the replay benchmark.

The benchmark uses a deterministic generated transcript (user turns, markdown with code fences, diffs, tool output with wide characters; no recorded user data). It compares a ratatui 0.30 baseline that reproduces summer-code's current per-frame work against a tuirs path, over four scenarios (`idle_frame`, `stream_append`, `scroll_back`, `resize`) at 100, 1,000 and 10,000 items.

**Exit:** tests and clippy pass clean, and `docs/benchmarks/phase-1-baseline.md` shows the ratatui `idle_frame` time growing with transcript length.

### Phase 2: widget contract, runtime, first widgets

Detail: [phase 2 plan](2026-12-19-16-14-52-tuirs-phase-2-widgets-plan.md).

Delivers the app layer, the runtime, `TestWindow`, the first widget set, the OSC builders, and one example per widget plus a streaming `chat` example. The benchmark's tuirs path switches to the `Transcript` widget.

**Exit:** tests and clippy pass clean; `idle_frame` and `stream_append` are flat from 100 to 10,000 items and every scenario beats the phase 1 baseline at 1,000 items; the `chat` example works by hand in a real terminal (streaming, scroll back, resize, mouse selection, copy).

### Phase 3: port summer-code

Detail: [phase 3 plan](2026-12-19-16-14-52-tuirs-phase-3-summer-code-port-plan.md).

Replaces ratatui and crossterm in `summer-code/crates/cli`. The scope rule: summer-code keeps its own `InputEditor`, markdown renderer, highlighter and reducer. This phase changes what they draw with, not what they do.

- **State:** each transcript item gains a block id and a version, bumped wherever the reducer mutates it. A `TranscriptSource` over `TuiState` calls the existing per-item row builders. The Ctrl+O pager is a second `Transcript` with its own cache.
- **Text producers:** markdown emits tuirs text with explicit rule and band rows in place of the `RULE` and `FILL` sentinels; tool output goes through the tuirs ANSI parser. The thread-local markdown cache and the hand-written SGR parser go away, since caching now belongs to the transcript.
- **Keys:** about 340 mechanical sites move to tuirs key types. Keybinding files parse with the tuirs notation, with a fallback for any old spelling.
- **View:** draws through `Frame`; every popup goes through the popup widget. The per-frame transcript rebuild and its scroll and window helpers are deleted.
- **Mouse:** selection comes from the transcript, and from the last completed frame elsewhere, replacing buffer scraping.
- **Loop:** the tokio `select!` stays and drives `Driver`. The unconditional idle redraw, the hand-written pacing, and the hand-rolled terminal restore, title, OSC 52 and editor teardown are replaced by the session and effects.
- **Tests:** the 81 view tests, 51 input tests and 7 loop tests are ported by changing only the harness, with new regression tests for popup clearing, a 70,000-row scroll, idle frames, and selection.

Start on a new branch after the uncommitted `crates/session` split in summer-code is committed.

**Exit:** no ratatui or crossterm import remains; all ported and new tests pass; an idle frame builds no transcript block and frame time does not grow with transcript length; the manual terminal checklist (two terminals, one of them tmux) is clean or its differences are listed.

### Phase 4: inline mode and public release

Detail: [phase 4 plan](2026-12-19-16-14-52-tuirs-phase-4-release-plan.md).

Delivers the inline viewport: the transcript commits blocks marked final to native scrollback, the app's measure sets the live region height, and mouse tracking defaults to off so the terminal's own selection works. Committed rows keep the width they were committed at; the guide states this limit.

Also delivers the README, the guides (getting started, widget contract, transcript, focus and popups, testing, fullscreen versus inline, migrating from ratatui), CI on Linux, macOS and Windows with an MSRV job, and release metadata under `MIT OR Apache-2.0`. Benchmarks do not run in CI.

**Exit:** `inline_chat` leaves correct scrollback after exit in two terminals; CI is green on all platforms; both `cargo publish --dry-run` runs succeed.

### Phase 5: declarative view tier

Detail: [phase 5 plan](2026-12-19-16-14-52-tuirs-phase-5-view-tier-plan.md).

Delivers the view tier described above, controls over each phase 2 widget, three new widgets with controls (button, checkbox, select), a `TreeWindow` that finds controls by label, and form, dialog and chat examples. This phase is an outline: its details are re-derived from misty's `docs/design/element-tree.md` once phases 2 to 4 have settled the contract.

**Exit:** no public item from phases 2 to 4 changed signature (`cargo semver-checks` clean), and the three examples run with passing tests.

## Working rules

- **Test first.** Each unit is written test first, following the test, fail, implement, pass steps in its phase plan.
- **Conventions mirrored from misty:** section banners, alphabetically sorted fields and variants, `#[non_exhaustive]` on public enums that will grow.
- **Benchmarks:** each phase saves its numbers under `docs/benchmarks/` with the machine, toolchain and commit.
- **Examples:** one per widget, each under 120 lines, each with a `TestWindow` test.

## Decisions that need the user

- **Unused `cherry` dependency in summer-code (phase 3):** it is declared but unused, and the README says the input box is built on it. Ask before removing it or correcting the README.
- **Crate names (phase 4):** check `tuirs` and `tuirs-core` on crates.io first; if either is taken, stop and ask for a name.
- **Publishing (phase 4):** publish, tag and announcement each need approval.

## Open questions

- **Where `view` sits in the layer order.** The phase 5 plan says "above `widgets`", but `run_app` uses the runtime's options and waker, so `view` must sit above `runtime`. The diagram above assumes that.
- **Flex solver or `taffy` (phase 5).** The default is an integer solver, because rounding in cells is the hard part and taffy works in floats. Confirm with a short comparison when the phase starts.
- **`Driver` changes shape in phase 4.** It becomes generic over `Surface` after summer-code already depends on it. This is acceptable before the first release, but phase 3 code will need a small follow-up edit.
