# tuirs Phase 4 Plan: Inline Mode and Public Release

> use `code-drive-subagents` or `code-execute-plan`

**goal:** Add inline mode with native scrollback, complete the documentation and examples, and publish the first release.

**test cmd:** `cargo test --workspace --features testing`

**spec:** `.agents/specs/2026-12-19-16-12-47-tuirs-specs.md`

**depends on:** phase 3 plan complete. Signatures here build on the phase 2 API as it stands after the summer-code port; re-check them against the code before starting.

## Files

| +/~ | Path | What |
|-----|------|------|
| + | `crates/tuirs/src/backend/inline.rs` | `InlineScreen`: a live region below committed scrollback |
| ~ | `crates/tuirs/src/backend/session.rs` | `Viewport` option |
| ~ | `crates/tuirs/src/runtime/mod.rs` | Drive either screen kind |
| ~ | `crates/tuirs/src/widgets/transcript/mod.rs` | Commit finished blocks to scrollback |
| + | `examples/inline_chat.rs` | Inline counterpart of `chat.rs` |
| + | `README.md`, `CHANGELOG.md`, `LICENSE-MIT`, `LICENSE-APACHE` | Release files |
| + | `docs/guide/*.md` | Getting started, widget contract, transcript, testing, migrating from ratatui |
| + | `.github/workflows/ci.yml` | Linux, macOS, Windows; MSRV job |

## [x] T1: Inline screen

`crates/tuirs/src/backend/inline.rs`, `backend/session.rs`

1. test:

   ```rust
   #[test]
   fn committed_rows_are_written_above_the_live_region_and_never_rewritten() { todo!() }

   #[test]
   fn live_region_shrinking_erases_the_rows_it_gave_up() { todo!() }

   #[test]
   fn live_region_taller_than_the_terminal_is_clamped_to_its_height() { todo!() }

   #[test]
   fn resize_repaints_the_live_region_only() { todo!() }

   #[test]
   fn leaving_puts_the_cursor_on_the_row_after_the_live_region() { todo!() }
   ```

2. run → **FAIL**
3. impl:

   ```rust
   pub enum Viewport { Fullscreen, Inline(InlineOptions) }
   pub struct InlineOptions { pub max_rows: u16 }

   pub struct InlineScreen<W: Write> { /* live: CellBuffer, live_rows, writer */ }
   impl<W: Write> InlineScreen<W> {
       pub fn new(writer: W, size: Size, depth: ColorDepth, options: InlineOptions) -> Self { todo!() }
       /// Appends finished rows to the terminal's own scrollback.
       pub fn commit(&mut self, block: &CachedBlock) -> Result<(), TerminalError> { todo!() }
       pub fn begin_frame(&mut self, rows: u16) -> &mut CellBuffer { todo!() }
       pub fn present(&mut self) -> Result<(), TerminalError> { todo!() }
       pub fn resize(&mut self, size: Size) { todo!() }
   }

   /// What the runtime draws through, implemented by `Screen` and `InlineScreen`.
   pub trait Surface {
       fn begin_frame(&mut self, wanted_rows: u16) -> &mut CellBuffer;
       fn present(&mut self) -> Result<(), TerminalError>;
       fn last_frame(&self) -> &CellBuffer;
       fn resize(&mut self, size: Size);
       fn write_raw(&mut self, bytes: &[u8]) -> Result<(), TerminalError>;
   }
   ```

   Committed rows are wrapped at the width they were committed at; the terminal reflows or truncates them on resize. State this limit in the guide.

4. run → **PASS**

## [x] T2: Runtime and transcript in inline mode

`crates/tuirs/src/runtime/mod.rs`, `widgets/transcript/mod.rs`

1. test:

   ```rust
   #[test]
   fn block_marked_final_is_committed_once_and_leaves_the_live_region() { todo!() }

   #[test]
   fn streaming_block_stays_live_until_marked_final() { todo!() }

   #[test]
   fn application_measure_sets_the_live_region_height_each_frame() { todo!() }
   ```

2. run → **FAIL**
3. impl:

   ```rust
   // TranscriptSource gains, with a default so fullscreen sources are unchanged:
   fn is_final(&self, _index: usize) -> bool { false }

   // Application gains, with a default:
   /// Rows wanted in inline mode at `width`.
   fn measure(&self, _width: u16) -> u16 { u16::MAX }
   ```

   `Driver` becomes generic over `Surface`. Mouse tracking defaults to off in inline mode so the terminal's own selection and scrollback keep working.

4. run → **PASS**
5. `examples/inline_chat.rs` with a `TestWindow` test; manual check in a real terminal, including scrollback after exit.
6. commit: `feat: add inline viewport with native scrollback`

## [x] T3: Documentation

`README.md`, `docs/guide/*.md`, crate and module docs

1. README: what tuirs is for (streaming, long-transcript apps), a 30-line example, the benchmark table from `docs/benchmarks/`, how it differs from ratatui, status and MSRV.
2. Guides, one file each: getting started; the widget contract and lending; the transcript and its source; focus and popups; testing with `TestWindow`; fullscreen versus inline; migrating from ratatui (a table mapping `Paragraph`, `Line`, `Span`, `Buffer`, `TestBackend`, `Terminal::draw` to their tuirs counterparts, drawn from the summer-code port).
3. Every public item has a doc comment (`missing_docs = "deny"` already enforces it); every guide code sample is a doctest or an example that compiles.
4. run `cargo doc --workspace --no-deps` → **PASS** with no warnings

## [/] T4: CI and platform support

`.github/workflows/ci.yml`

1. Jobs: fmt, clippy, tests with `--features testing`, layers test, examples build, doc build; on Linux, macOS and Windows; plus one job on the MSRV toolchain.
2. Windows: run the `chat` example by hand in Windows Terminal; list what does not work (kitty keyboard, OSC 52 availability) in the README.
3. Benchmarks do not run in CI; `docs/benchmarks/README.md` says how to reproduce them.

## [x] T5: Release

`Cargo.toml`, `CHANGELOG.md`, licenses

1. Follow `rust-publish`: description, keywords, categories, repository, readme and license (`MIT OR Apache-2.0`, matching misty) on both crates.
2. Check the name `tuirs` and `tuirs-core` on crates.io before anything else in this task; if either is taken, stop and ask the user for a name.
3. `cargo publish --dry-run -p tuirs-core`, then `-p tuirs`.
4. Publishing, tagging and any announcement are outward-facing: ask the user before each.
5. commit: `chore: prepare 0.1.0 release`

## Done when

- `inline_chat` leaves a correct scrollback after exit in two terminals.
- CI is green on all three platforms and the MSRV job.
- Both dry-run publishes succeed and the user has approved or deferred the real publish.
