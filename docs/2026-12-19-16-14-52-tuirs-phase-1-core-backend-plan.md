# tuirs Phase 1 Plan: Core, Backend, Benchmark

> use `code-drive-subagents` or `code-execute-plan`

**goal:** Build `tuirs-core` and the terminal backend, and record a transcript replay benchmark against the ratatui path, so later phases have a foundation and a baseline number.

**test cmd:** `cargo test --workspace`

**spec:** `.agents/specs/2026-12-19-16-12-47-tuirs-specs.md`

**port source:** `~/Workspace/apps/misty/src` (read only; copy code under tuirs names, never depend on misty).

**conventions to mirror from misty:** section banners (`// Data Structures`, `// Traits`, impl banners), alphabetically sorted fields and variants, `missing_docs = "deny"`, `unsafe_code = "deny"`, `#[non_exhaustive]` on public enums that will grow.

## Files

| +/~ | Path | What |
|-----|------|------|
| + | `Cargo.toml` | Workspace, shared lints, `rust-version = "1.85"`, edition 2024 |
| + | `rustfmt.toml`, `rust-toolchain.toml`, `.gitignore` | Tooling |
| + | `crates/tuirs-core/src/geometry.rs` | `Point`, `Rect`, `Size` in integer cells |
| + | `crates/tuirs-core/src/style.rs` | `Color`, `Attributes`, `UnderlineStyle`, `Style` |
| + | `crates/tuirs-core/src/key/mod.rs` | `Key`, `KeyCode`, `Mods` |
| + | `crates/tuirs-core/src/key/notation.rs` | Parse and print `C-x`, `<esc>`, `g g` |
| + | `crates/tuirs-core/src/text/width.rs` | Grapheme cell widths, truncate, fit |
| + | `crates/tuirs-core/src/text/styled.rs` | `Span`, `Line`, `Text` |
| + | `crates/tuirs-core/src/text/sanitize.rs` | Tabs, newlines, control characters |
| + | `crates/tuirs-core/src/text/ansi.rs` | ANSI SGR to `Text` |
| + | `crates/tuirs-core/src/text/wrap.rs` | `TextLayout`, `wrap` |
| + | `crates/tuirs-core/src/text/cache.rs` | `LayoutCache` |
| + | `crates/tuirs-core/src/cell.rs` | `Cell`, `CellBuffer`, `Cursor`, diff |
| + | `crates/tuirs-core/src/fuzzy.rs` | Port of `base/fuzzy.rs` |
| + | `crates/tuirs-core/src/list.rs` | Port of `base/list.rs` |
| + | `crates/tuirs-core/src/motion.rs`, `clock.rs`, `scroll.rs` | Ports of the same misty files |
| + | `crates/tuirs-core/src/line_edit.rs` | Port of `widgets/text_field/line.rs`, made public |
| + | `crates/tuirs/src/backend/error.rs` | `TerminalError` |
| + | `crates/tuirs/src/backend/output.rs` | `Screen`: diff to escape sequences |
| + | `crates/tuirs/src/backend/session.rs` | `TerminalSession`: setup, teardown, panic hook |
| + | `crates/tuirs/src/backend/input.rs` | `Input`, `InputReader` |
| + | `crates/tuirs/tests/layers.rs` | Layer order and crossterm confinement |
| + | `benches/replay/` | Workspace member `tuirs-bench`, fixture, both render paths |

## T1: Workspace scaffold

`Cargo.toml`, `crates/tuirs-core/Cargo.toml`, `crates/tuirs/Cargo.toml`

1. Create the workspace with members `crates/tuirs-core`, `crates/tuirs`, `benches/replay`.
2. Dependencies: `tuirs-core` takes `unicode-width`, `unicode-segmentation`, `thiserror`; `tuirs` takes `tuirs-core`, `crossterm` (feature `event-stream` optional), `thiserror`.
3. Workspace lints: `missing_docs = "deny"`, `unsafe_code = "deny"`, `clippy::todo = "warn"`.
4. run `cargo check --workspace` → **PASS**

## T2: Geometry

`crates/tuirs-core/src/geometry.rs`

1. test:

   ```rust
   #[test]
   fn intersection_of_disjoint_rects_is_empty() {
       // arrange: two rects that share no cell
       // act: a.intersection(b)
       // assert: result.is_empty()
       todo!()
   }

   #[test]
   fn inset_larger_than_rect_saturates_to_empty() {
       todo!()
   }
   ```

2. run → **FAIL** (`cannot find type Rect`)
3. impl:

   ```rust
   pub struct Point { pub x: u16, pub y: u16 }
   pub struct Size { pub height: u16, pub width: u16 }
   pub struct Rect { pub height: u16, pub width: u16, pub x: u16, pub y: u16 }

   impl Rect {
       pub fn new(x: u16, y: u16, width: u16, height: u16) -> Self { todo!() }
       pub fn contains(self, point: Point) -> bool { todo!() }
       pub fn inset(self, horizontal: u16, vertical: u16) -> Self { todo!() }
       pub fn intersection(self, other: Self) -> Self { todo!() }
       pub fn is_empty(self) -> bool { todo!() }
       /// Splits off `rows` from the top; returns (top, rest).
       pub fn split_top(self, rows: u16) -> (Self, Self) { todo!() }
       pub fn split_bottom(self, rows: u16) -> (Self, Self) { todo!() }
       pub fn split_left(self, cols: u16) -> (Self, Self) { todo!() }
       pub fn split_right(self, cols: u16) -> (Self, Self) { todo!() }
   }
   ```

4. run → **PASS**

## T3: Style

`crates/tuirs-core/src/style.rs` (port `base/cell/style.rs`)

1. test:

   ```rust
   #[test]
   fn patch_keeps_unset_fields_of_the_base() {
       // arrange: base with fg and BOLD, patch with bg only
       // act: base.patch(patch)
       // assert: fg, bg and BOLD are all present
       todo!()
   }

   #[test]
   fn rgb_downgrades_to_nearest_indexed_colour() {
       // act: Color::Rgb(..).downgrade(ColorDepth::Indexed256)
       todo!()
   }
   ```

2. run → **FAIL**
3. impl:

   ```rust
   #[non_exhaustive]
   pub enum Color { Default, Indexed(u8), Rgb(Rgb) }
   pub struct Rgb { pub b: u8, pub g: u8, pub r: u8 }
   pub enum ColorDepth { Ansi16, Indexed256, TrueColor }
   pub struct Attributes(u8); // BOLD, DIM, ITALIC, REVERSED, STRIKE, HIDDEN
   pub enum UnderlineStyle { Curly, Dashed, Dotted, Double, None, Single }
   pub struct Style {
       pub attributes: Attributes,
       pub bg: Option<Color>,
       pub fg: Option<Color>,
       pub underline: Option<UnderlineStyle>,
   }

   impl Color {
       pub fn downgrade(self, depth: ColorDepth) -> Self { todo!() }
   }
   impl Style {
       pub fn new() -> Self { todo!() }
       pub fn fg(self, color: Color) -> Self { todo!() }
       pub fn bg(self, color: Color) -> Self { todo!() }
       pub fn with(self, attributes: Attributes) -> Self { todo!() }
       pub fn patch(self, other: Self) -> Self { todo!() }
   }
   ```

4. run → **PASS**

## T4: Keys and notation

`crates/tuirs-core/src/key/mod.rs`, `key/notation.rs` (port `base/key/mod.rs`, `base/key/notation.rs`; drop `PhysicalKey` and `KeyScheme` unless a ported caller needs them)

1. test:

   ```rust
   #[test]
   fn parses_emacs_and_vim_spellings_to_the_same_key() {
       // act: parse_sequence("C-x") and parse_sequence("<c-x>")
       // assert: equal
       todo!()
   }

   #[test]
   fn sequence_round_trips_through_display() {
       // "g g", "C-x C-s", "<esc>"
       todo!()
   }

   #[test]
   fn unknown_key_name_is_an_error_naming_the_token() {
       todo!()
   }
   ```

2. run → **FAIL**
3. impl:

   ```rust
   pub struct Key { pub code: KeyCode, pub mods: Mods }
   #[non_exhaustive]
   pub enum KeyCode {
       Backspace, Char(char), Delete, Down, End, Enter, Escape, F(u8),
       Home, Insert, Left, PageDown, PageUp, Right, Tab, Up,
   }
   pub struct Mods(u8); // ALT, CTRL, SHIFT, SUPER

   pub struct KeySequence(Vec<Key>);
   pub struct NotationError { pub token: String }

   pub fn parse_sequence(text: &str) -> Result<KeySequence, NotationError> { todo!() }
   impl fmt::Display for KeySequence { /* canonical spelling */ }
   ```

4. run → **PASS**

## T5: Text width

`crates/tuirs-core/src/text/width.rs` (port `base/text.rs`, then make it grapheme-aware)

1. test:

   ```rust
   #[test]
   fn zwj_emoji_sequence_is_one_cluster_two_cells() { todo!() }

   #[test]
   fn truncate_never_splits_a_wide_cluster() {
       // arrange: "ab漢" with a 3-cell budget
       // assert: "ab"
       todo!()
   }

   #[test]
   fn combining_mark_adds_no_width() { todo!() }
   ```

2. run → **FAIL**
3. impl:

   ```rust
   pub fn cluster_width(cluster: &str) -> usize { todo!() }
   pub fn width(text: &str) -> usize { todo!() }
   pub fn truncate(text: &str, cells: usize) -> &str { todo!() }
   pub fn fit(text: &str, cells: usize) -> Cow<'_, str> { todo!() } // pads or truncates
   /// Yields (byte offset, cluster, width) for each grapheme cluster.
   pub fn clusters(text: &str) -> impl Iterator<Item = Cluster<'_>> { todo!() }
   pub struct Cluster<'a> { pub offset: usize, pub text: &'a str, pub width: usize }
   ```

4. run → **PASS**

## T6: Styled text, sanitizing, ANSI

`crates/tuirs-core/src/text/styled.rs`, `sanitize.rs`, `ansi.rs`

1. test:

   ```rust
   #[test]
   fn newline_inside_a_span_starts_a_new_line() {
       // act: Text::from_spans([Span::raw("a\nb")])
       // assert: two lines
       todo!()
   }

   #[test]
   fn tab_expands_to_the_next_stop_not_a_fixed_count() {
       // "ab\tc" with stop 4 gives "ab  c"
       todo!()
   }

   #[test]
   fn other_control_characters_become_the_placeholder() { todo!() }

   #[test]
   fn sgr_sequence_becomes_a_styled_span_and_leaves_no_escape_text() {
       // act: parse_ansi("\x1b[31mred\x1b[0m plain")
       todo!()
   }

   #[test]
   fn malformed_escape_is_skipped_without_panicking() { todo!() }
   ```

2. run → **FAIL**
3. impl:

   ```rust
   pub struct Span { pub content: Cow<'static, str>, pub style: Style }
   pub struct Line { pub spans: Vec<Span>, pub style: Style }
   pub struct Text { pub lines: Vec<Line> }

   impl Span {
       pub fn raw(content: impl Into<Cow<'static, str>>) -> Self { todo!() }
       pub fn styled(content: impl Into<Cow<'static, str>>, style: Style) -> Self { todo!() }
   }
   impl Line {
       pub fn width(&self) -> usize { todo!() }
   }
   impl Text {
       /// Splits spans at newlines.
       pub fn from_spans(spans: impl IntoIterator<Item = Span>) -> Self { todo!() }
   }

   pub const DEFAULT_TAB_STOP: usize = 4;
   pub const CONTROL_PLACEHOLDER: char = '\u{FFFD}';
   pub struct SanitizeOptions { pub tab_stop: usize }
   pub fn sanitize(text: &str, options: SanitizeOptions) -> Cow<'_, str> { todo!() }
   pub fn parse_ansi(text: &str) -> Text { todo!() } // calls: sanitize
   ```

4. run → **PASS**

## T7: Wrapping

`crates/tuirs-core/src/text/wrap.rs`

1. test:

   ```rust
   #[test]
   fn row_count_matches_the_rows_drawn_for_cjk_and_emoji() { todo!() }

   #[test]
   fn word_longer_than_the_width_breaks_inside_the_word() { todo!() }

   #[test]
   fn wide_cluster_that_does_not_fit_moves_to_the_next_row() { todo!() }

   #[test]
   fn offset_to_cell_and_back_round_trips_on_every_cluster_boundary() { todo!() }

   #[test]
   fn zero_width_yields_no_rows_and_does_not_loop() { todo!() }
   ```

2. run → **FAIL**
3. impl:

   ```rust
   pub enum WrapMode { Character, None, Word }
   /// One visual row: a byte range of the flattened line and its width.
   pub struct LayoutRow { pub range: Range<usize>, pub width: u16 }
   pub struct TextLayout { rows: Vec<LayoutRow>, width: u16 }

   pub fn wrap(text: &Text, width: u16, mode: WrapMode) -> TextLayout { todo!() }

   impl TextLayout {
       pub fn row_count(&self) -> usize { todo!() }
       pub fn rows(&self) -> &[LayoutRow] { todo!() }
       /// Row and column of the byte `offset` within source line `line`.
       pub fn position_of(&self, line: usize, offset: usize) -> Option<RowCol> { todo!() }
       pub fn offset_at(&self, position: RowCol) -> Option<LineOffset> { todo!() }
   }
   pub struct RowCol { pub col: u16, pub row: usize }
   pub struct LineOffset { pub line: usize, pub offset: usize }
   ```

4. run → **PASS**

## T8: Layout cache

`crates/tuirs-core/src/text/cache.rs`

1. test:

   ```rust
   #[test]
   fn same_version_and_width_does_not_call_the_builder_again() {
       // arrange: a counting builder closure
       todo!()
   }

   #[test]
   fn new_version_or_width_rebuilds_only_that_block() { todo!() }

   #[test]
   fn retain_drops_blocks_that_no_longer_exist() { todo!() }
   ```

2. run → **FAIL**
3. impl:

   ```rust
   pub struct BlockId(pub u64);
   pub struct Version(pub u64);
   pub struct CachedBlock { pub layout: TextLayout, pub text: Text }

   pub struct LayoutCache { /* HashMap<BlockId, Entry> */ }
   impl LayoutCache {
       pub fn new() -> Self { todo!() }
       pub fn get_or_build(
           &mut self,
           id: BlockId,
           version: Version,
           width: u16,
           build: impl FnOnce(u16) -> Text,
       ) -> &CachedBlock { todo!() }
       pub fn retain(&mut self, keep: impl Fn(BlockId) -> bool) { todo!() }
   }
   ```

4. run → **PASS**

## T9: Cell buffer and diff

`crates/tuirs-core/src/cell.rs` (port `base/cell/buffer.rs`; keep a `CellSource` trait with the same shape)

1. test:

   ```rust
   #[test]
   fn wide_cluster_occupies_two_cells_and_marks_the_second_as_continuation() { todo!() }

   #[test]
   fn overwriting_half_of_a_wide_cluster_blanks_the_other_half() { todo!() }

   #[test]
   fn diff_of_identical_buffers_is_empty() { todo!() }

   #[test]
   fn diff_reports_only_changed_runs_in_row_order() { todo!() }

   #[test]
   fn set_str_clips_at_the_area_edge() { todo!() }
   ```

2. run → **FAIL**
3. impl:

   ```rust
   pub struct Cell { pub style: Style, pub symbol: CompactSymbol }
   pub enum CursorShape { Bar, Block, Underline }
   pub struct Cursor { pub position: Point, pub shape: CursorShape }
   pub struct CellBuffer { /* cells, cursor, size */ }
   /// A changed run on one row.
   pub struct Run<'a> { pub cells: &'a [Cell], pub x: u16, pub y: u16 }

   impl CellBuffer {
       pub fn new(size: Size) -> Self { todo!() }
       pub fn size(&self) -> Size { todo!() }
       pub fn resize(&mut self, size: Size) { todo!() }
       pub fn clear(&mut self) { todo!() }
       pub fn get(&self, point: Point) -> Option<&Cell> { todo!() }
       pub fn set(&mut self, point: Point, cell: Cell) { todo!() }
       /// Returns the cells written.
       pub fn set_str(&mut self, area: Rect, text: &str, style: Style) -> u16 { todo!() }
       pub fn fill(&mut self, area: Rect, cell: Cell) { todo!() }
       pub fn patch_style(&mut self, area: Rect, style: Style) { todo!() }
       pub fn set_cursor(&mut self, cursor: Option<Cursor>) { todo!() }
       pub fn diff<'a>(&'a self, previous: &Self) -> impl Iterator<Item = Run<'a>> { todo!() }
   }
   ```

4. run → **PASS**

## T10: Screen output

`crates/tuirs/src/backend/output.rs`, `backend/error.rs`

1. test:

   ```rust
   #[test]
   fn first_frame_writes_every_row_inside_synchronized_output() {
       // arrange: Screen over a Vec<u8>
       // assert: bytes start with CSI ?2026h and end with CSI ?2026l
       todo!()
   }

   #[test]
   fn unchanged_frame_writes_nothing_but_the_cursor() { todo!() }

   #[test]
   fn adjacent_cells_with_one_style_share_a_single_sgr() { todo!() }

   #[test]
   fn completed_frame_stays_readable_after_present() {
       // assert: screen.last_frame() holds the cells just drawn
       todo!()
   }

   #[test]
   fn rgb_is_downgraded_when_depth_is_indexed() { todo!() }
   ```

2. run → **FAIL**
3. impl:

   ```rust
   #[derive(Debug, thiserror::Error)]
   #[non_exhaustive]
   pub enum TerminalError {
       #[error("terminal I/O failed")]
       Io(#[from] io::Error),
       #[error("not a terminal")]
       NotATerminal,
   }

   pub struct Screen<W: Write> { /* back, front, depth, writer */ }
   impl<W: Write> Screen<W> {
       pub fn new(writer: W, size: Size, depth: ColorDepth) -> Self { todo!() }
       /// The buffer the next frame is drawn into; cleared on each call.
       pub fn begin_frame(&mut self) -> &mut CellBuffer { todo!() }
       /// Diffs against the last frame, writes it, then swaps.
       pub fn present(&mut self) -> Result<(), TerminalError> { todo!() }
       pub fn last_frame(&self) -> &CellBuffer { todo!() }
       pub fn resize(&mut self, size: Size) { todo!() }
       /// Forces the next present to repaint every cell.
       pub fn invalidate(&mut self) { todo!() }
       /// Writes bytes outside the cell grid (title, OSC 52, notifications).
       pub fn write_raw(&mut self, bytes: &[u8]) -> Result<(), TerminalError> { todo!() }
   }
   ```

4. run → **PASS**

## T11: Terminal session

`crates/tuirs/src/backend/session.rs`

1. test:

   ```rust
   #[test]
   fn enter_sequence_contains_each_requested_feature_and_leave_reverses_them() {
       // arrange: write both sequences to Vec<u8> through the pure builders
       todo!()
   }

   #[test]
   fn colour_depth_is_read_from_colorterm_and_term() {
       // table of env values to ColorDepth
       todo!()
   }
   ```

2. run → **FAIL**
3. impl:

   ```rust
   pub struct SessionOptions {
       pub alternate_screen: bool,
       pub bracketed_paste: bool,
       pub kitty_keyboard: bool,
       pub mouse: MouseMode,
   }
   pub enum MouseMode { ButtonsAndDrag, Off }

   pub struct TerminalSession { /* options, saved hook */ }
   impl TerminalSession {
       /// Raw mode, feature sequences, panic hook that restores the terminal.
       pub fn enter(options: SessionOptions) -> Result<Self, TerminalError> { todo!() }
       pub fn size(&self) -> Result<Size, TerminalError> { todo!() }
       /// Leaves and re-enters around `f`, for an external editor.
       pub fn suspend<T>(&mut self, f: impl FnOnce() -> T) -> Result<T, TerminalError> { todo!() }
   }
   impl Drop for TerminalSession { /* restore */ }

   pub fn detect_color_depth(colorterm: Option<&str>, term: Option<&str>) -> ColorDepth { todo!() }
   fn enter_sequence(options: &SessionOptions) -> Vec<u8> { todo!() }
   fn leave_sequence(options: &SessionOptions) -> Vec<u8> { todo!() }
   ```

4. run → **PASS**

## T12: Input

`crates/tuirs/src/backend/input.rs`

1. test:

   ```rust
   #[test]
   fn key_release_and_repeat_kinds_are_not_reported_as_presses() { todo!() }

   #[test]
   fn sgr_mouse_drag_maps_to_pointer_moved_with_the_button_held() { todo!() }

   #[test]
   fn bracketed_paste_arrives_as_one_paste_input() { todo!() }
   ```

2. run → **FAIL**
3. impl:

   ```rust
   #[non_exhaustive]
   pub enum Input {
       FocusGained,
       FocusLost,
       Key(Key),
       Paste(String),
       PointerButton(ButtonInput),
       PointerMoved(Point),
       Resized(Size),
       Wheel(WheelInput),
   }
   pub struct ButtonInput {
       pub button: PointerButton, pub mods: Mods, pub position: Point, pub pressed: bool,
   }
   pub enum PointerButton { Left, Middle, Right }
   pub struct WheelInput { pub mods: Mods, pub position: Point, pub rows: i16 }

   pub struct InputReader;
   impl InputReader {
       /// Blocks until an input arrives or `timeout` passes.
       pub fn read(&mut self, timeout: Option<Duration>) -> Result<Option<Input>, TerminalError> { todo!() }
       /// Discards pending input (typeahead before a prompt).
       pub fn drain(&mut self) -> Result<(), TerminalError> { todo!() }
   }
   /// Behind the `event-stream` feature.
   pub fn input_stream() -> impl Stream<Item = Result<Input, TerminalError>> { todo!() }
   fn translate(event: crossterm::event::Event) -> Option<Input> { todo!() }
   ```

4. run → **PASS**

## T13: Ports from misty

`crates/tuirs-core/src/{fuzzy,list,motion,clock,scroll,line_edit}.rs`

1. Copy each file with its tests from misty: `base/fuzzy.rs`, `base/list.rs`, `base/motion.rs`, `base/clock.rs`, `base/scroll.rs`, `widgets/text_field/line.rs`.
2. Replace `crate::base::text` imports with `crate::text::width`; change `offset_at_cells(f32)` in `LineEdit` to take `usize`; make `LineEdit` and its methods `pub`.
3. Drop anything that only a pixel caller used; do not keep dead code.
4. run → **PASS** (the ported tests pass unchanged apart from the unit changes)

## T14: Layers test

`crates/tuirs/tests/layers.rs` (mirror `misty/tests/layers.rs`)

1. test:

   ```rust
   const LAYERS: &[&str] = &["backend", "app", "widgets", "runtime", "testing"];

   #[test]
   fn modules_import_only_lower_layers() { todo!() }

   #[test]
   fn crossterm_is_named_only_under_backend() { todo!() }

   #[test]
   fn tuirs_core_names_no_terminal_crate() { todo!() }
   ```

2. run → **PASS**

## T15: Replay benchmark and baseline

`benches/replay/Cargo.toml`, `benches/replay/src/lib.rs`, `benches/replay/benches/replay.rs`, `benches/replay/fixtures/`

1. Fixture: a generator that produces a deterministic transcript of N items (user turns, markdown replies with code fences, diffs, tool output with wide characters) from a seed. No recorded user data.
2. Baseline path: reproduce what summer-code does per frame today with ratatui 0.30: rebuild `Vec<Line>` for the whole transcript, measure the tail with `Paragraph::line_count`, render a `Paragraph` into a `TestBackend`.
3. tuirs path for this phase: `LayoutCache` plus `Screen<Vec<u8>>`, drawing the visible tail directly; it is replaced by the `Transcript` widget in phase 2.
4. Scenarios, each at N = 100, 1,000, 10,000 items:
   - `idle_frame`: nothing changed.
   - `stream_append`: one token appended to the last block.
   - `scroll_back`: viewport moved by one page.
   - `resize`: width changed by one column.
5. impl:

   ```rust
   pub struct Fixture { pub items: Vec<Item> }
   pub enum Item { Assistant(String), Diff(String), ToolOutput(String), User(String) }
   pub fn generate(seed: u64, items: usize) -> Fixture { todo!() }

   pub trait RenderPath {
       fn frame(&mut self, fixture: &Fixture, size: Size, scroll: usize);
   }
   pub struct RatatuiBaseline { /* Terminal<TestBackend> */ }
   pub struct TuirsPath { /* LayoutCache, Screen<Vec<u8>> */ }
   ```

6. Run `cargo bench -p tuirs-bench` and save the numbers to `docs/benchmarks/phase-1-baseline.md` with the machine, toolchain and commit.
7. commit: `feat: add tuirs-core, terminal backend, and replay benchmark`

## Done when

- `cargo test --workspace` and `cargo clippy --workspace --all-targets` pass with no warnings.
- The baseline file exists and shows the ratatui path's `idle_frame` time growing with N.
