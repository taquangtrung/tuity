# tuirs Phase 2 Plan: Widget Contract, Runtime, First Widgets

> use `code-drive-subagents` or `code-execute-plan`

**goal:** Add the widget contract, focus, runtime and test harness on top of phase 1, and build the first widget set, with `Transcript` replacing the hand-drawn path in the benchmark.

**test cmd:** `cargo test --workspace --features testing`

**spec:** `.agents/specs/2026-12-19-16-12-47-tuirs-specs.md`

**depends on:** phase 1 plan complete.

**port source:** `~/Workspace/apps/misty/src/app/{widget,focus,context,application}.rs`, `widgets/`, `testing/`. Copy the shape and doc tone; replace `f32` pixel geometry with cell geometry.

## Files

| +/~ | Path | What |
|-----|------|------|
| + | `crates/tuirs/src/app/widget.rs` | `Widget`, `Response`, `WidgetId` |
| + | `crates/tuirs/src/app/frame.rs` | `Frame`: base and overlay layers over a `CellBuffer` |
| + | `crates/tuirs/src/app/theme.rs` | `Theme`, `Role` |
| + | `crates/tuirs/src/app/focus.rs` | `FocusTree` |
| + | `crates/tuirs/src/app/context.rs` | `EventCx`, `Effects` |
| + | `crates/tuirs/src/app/application.rs` | `Application` trait |
| + | `crates/tuirs/src/runtime/mod.rs` | `run`, frame pacing, `Waker` |
| + | `crates/tuirs/src/testing/mod.rs` | `TestWindow` (feature `testing`) |
| + | `crates/tuirs/src/widgets/{paragraph,rule,block,spinner}.rs` | Static widgets |
| + | `crates/tuirs/src/widgets/scroll_view.rs` | Scrolling container |
| + | `crates/tuirs/src/widgets/transcript/{mod,source,selection}.rs` | Virtualized block list |
| + | `crates/tuirs/src/widgets/{text_field,text_area}.rs` | Editors over `LineEdit` |
| + | `crates/tuirs/src/widgets/picker.rs` | Fuzzy list picker |
| + | `crates/tuirs/src/widgets/{popup,context_menu,status_line}.rs` | Overlays and bars |
| + | `crates/tuirs/src/backend/osc.rs` | Title, OSC 52, OSC 8, cursor shape |
| + | `examples/*.rs` | One per widget |
| ~ | `benches/replay/src/lib.rs` | `TuirsPath` uses `Transcript` |

## T1: Widget contract

`crates/tuirs/src/app/widget.rs`

1. test:

   ```rust
   #[test]
   fn unit_response_is_ignored() { todo!() }

   #[test]
   fn keep_stores_the_response_and_reports_whether_it_was_used() { todo!() }
   ```

2. run → **FAIL**
3. impl:

   ```rust
   /// Stable identity of a widget: its focus stop and, in phase 5, its store key.
   pub struct WidgetId(u64);
   impl WidgetId {
       pub fn new(name: &str) -> Self { todo!() } // hash of the name
       pub fn child(self, index: usize) -> Self { todo!() }
   }

   pub trait Response {
       fn is_ignored(&self) -> bool;
       fn keep(self, slot: &mut Option<Self>) -> bool where Self: Sized { todo!() }
   }

   pub trait Widget {
       type Response: Response;
       type Output;

       fn id(&self) -> WidgetId;
       fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) -> Self::Response;
       fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, theme: &Theme) -> Self::Output;
       /// Rows the widget needs at `width`.
       fn measure(&self, width: u16, theme: &Theme) -> usize;
       fn set_focused(&mut self, _focused: bool) {}
       fn is_focused(&self) -> bool { false }
       fn about_to_wait(&mut self, _cx: &mut EventCx<'_>) -> Option<Instant> { None }
   }
   ```

4. run → **PASS**

## T2: Frame and theme

`crates/tuirs/src/app/frame.rs`, `app/theme.rs`

1. test:

   ```rust
   #[test]
   fn overlay_layer_is_composited_above_the_base_layer() { todo!() }

   #[test]
   fn drawing_outside_the_clip_changes_no_cell() { todo!() }

   #[test]
   fn draw_layout_writes_only_the_requested_row_range() {
       // arrange: a 100-row TextLayout, area of 5 rows, first_row = 40
       todo!()
   }
   ```

2. run → **FAIL**
3. impl:

   ```rust
   pub struct Frame<'a> { /* base: &'a mut CellBuffer, clip, focus, overlay */ }
   impl Frame<'_> {
       pub fn area(&self) -> Rect { todo!() }
       pub fn fill(&mut self, area: Rect, style: Style) { todo!() }
       pub fn clear(&mut self, area: Rect) { todo!() }
       pub fn draw_str(&mut self, area: Rect, text: &str, style: Style) -> u16 { todo!() }
       pub fn draw_line(&mut self, area: Rect, line: &Line) -> u16 { todo!() }
       pub fn draw_layout(&mut self, area: Rect, block: &CachedBlock, first_row: usize) { todo!() }
       pub fn patch_style(&mut self, area: Rect, style: Style) { todo!() }
       pub fn set_cursor(&mut self, cursor: Option<Cursor>) { todo!() }
       /// Runs `draw` clipped to `area`.
       pub fn clipped<T>(&mut self, area: Rect, draw: impl FnOnce(&mut Self) -> T) -> T { todo!() }
       /// Runs `draw` on the overlay layer, above everything in the base layer.
       pub fn overlay<T>(&mut self, draw: impl FnOnce(&mut Self) -> T) -> T { todo!() }
       pub fn focus(&mut self) -> &mut FocusTree { todo!() }
   }

   pub struct Theme {
       pub palette: Palette,     // 16 named ANSI roles
       pub spinner: &'static [&'static str],
       pub styles: RoleStyles,   // one Style per Role
   }
   #[non_exhaustive]
   pub enum Role {
       Accent, Border, Dim, Error, Selection, Text, Title, Warning,
   }
   impl Theme {
       pub fn dark() -> Self { todo!() }
       pub fn light() -> Self { todo!() }
       pub fn style(&self, role: Role) -> Style { todo!() }
   }
   ```

4. run → **PASS**

## T3: Focus tree

`crates/tuirs/src/app/focus.rs` (port `app/focus.rs` method for method; drop the focus ring drawing)

1. test:

   ```rust
   #[test]
   fn tab_order_is_registration_order_and_wraps() { todo!() }

   #[test]
   fn key_goes_to_the_focused_widget_then_bubbles_to_its_container() { todo!() }

   #[test]
   fn pointer_goes_to_the_topmost_registered_rect() { todo!() }

   #[test]
   fn open_trap_keeps_tab_inside_and_close_restores_the_previous_focus() { todo!() }

   #[test]
   fn click_outside_a_popover_dismisses_it() { todo!() }

   #[test]
   fn focused_id_that_is_not_registered_this_frame_loses_focus() { todo!() }
   ```

2. run → **FAIL**
3. impl:

   ```rust
   pub enum Route { Focused, Pointer(Point) }

   pub struct FocusTree { /* stops, traps, focused, pending */ }
   impl FocusTree {
       pub fn new() -> Self { todo!() }
       pub fn begin_frame(&mut self) { todo!() }
       pub fn register(&mut self, id: WidgetId, rect: Rect) { todo!() }
       /// A pointer target that is not a tab stop.
       pub fn register_hit(&mut self, id: WidgetId, rect: Rect) { todo!() }
       pub fn enter(&mut self, id: WidgetId, rect: Rect) { todo!() }
       pub fn leave(&mut self) { todo!() }
       pub fn end_frame(&mut self) { todo!() }
       pub fn focused(&self) -> Option<WidgetId> { todo!() }
       pub fn is_focused(&self, id: WidgetId) -> bool { todo!() }
       pub fn contains_focus(&self, id: WidgetId) -> bool { todo!() }
       pub fn sync(&self, widget: &mut (impl Widget + ?Sized)) { todo!() }
       pub fn focus(&mut self, id: WidgetId) -> bool { todo!() }
       pub fn blur(&mut self) { todo!() }
       pub fn move_focus(&mut self, delta: isize) { todo!() }
       pub fn open_trap(&mut self, id: WidgetId) { todo!() }
       pub fn open_popover(&mut self, id: WidgetId) { todo!() }
       pub fn close_trap(&mut self, id: WidgetId) { todo!() }
       pub fn take_dismissed(&mut self) -> Vec<WidgetId> { todo!() }
       /// Offers `input` along its route; `offer` answers whether the widget used it.
       pub fn dispatch(
           &mut self,
           input: &Input,
           offer: impl FnMut(WidgetId, &Input) -> bool,
       ) -> bool { todo!() }
   }
   ```

4. run → **PASS**

## T4: Event context and application

`crates/tuirs/src/app/context.rs`, `app/application.rs`

1. test:

   ```rust
   #[test]
   fn third_press_within_the_interval_at_one_cell_counts_three_clicks() { todo!() }

   #[test]
   fn copy_request_is_queued_as_an_effect_not_written_immediately() { todo!() }
   ```

2. run → **FAIL**
3. impl:

   ```rust
   #[non_exhaustive]
   pub enum Effect {
       Copy(String),
       Notify(String),
       SetCursorShape(CursorShape),
       SetTitle(String),
   }

   pub struct EventCx<'a> { /* click_count, effects, now, redraw, size */ }
   impl EventCx<'_> {
       pub fn now(&self) -> Instant { todo!() }
       pub fn size(&self) -> Size { todo!() }
       pub fn click_count(&self) -> u8 { todo!() }
       pub fn request_redraw(&mut self) { todo!() }
       pub fn push(&mut self, effect: Effect) { todo!() }
       pub fn quit(&mut self) { todo!() }
   }

   pub trait Application {
       /// Posted from other threads through a `Waker`.
       type Message: Send + 'static;

       fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>);
       fn update(&mut self, message: Self::Message, cx: &mut EventCx<'_>);
       fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme);
       fn about_to_wait(&mut self, _cx: &mut EventCx<'_>) -> Option<Instant> { None }
       fn theme(&self) -> &Theme;
   }
   ```

4. run → **PASS**

## T5: Runtime

`crates/tuirs/src/runtime/mod.rs`

1. test (against a scripted input source and a substitute clock):

   ```rust
   #[test]
   fn no_redraw_request_means_no_frame() { todo!() }

   #[test]
   fn many_messages_inside_one_interval_produce_one_frame() { todo!() }

   #[test]
   fn loop_wakes_at_the_instant_about_to_wait_returned() { todo!() }

   #[test]
   fn resize_invalidates_the_screen_and_redraws() { todo!() }
   ```

2. run → **FAIL**
3. impl:

   ```rust
   pub const DEFAULT_FRAME_INTERVAL: Duration = Duration::from_millis(16);

   pub struct RunOptions { pub frame_interval: Duration, pub session: SessionOptions }

   /// Posts messages to a running application from any thread.
   pub struct Waker<M> { /* sender */ }
   impl<M: Send> Waker<M> {
       pub fn send(&self, message: M) -> bool { todo!() }
   }

   pub fn run<A: Application>(
       options: RunOptions,
       build: impl FnOnce(Waker<A::Message>) -> A,
   ) -> Result<A, TerminalError> { todo!() }

   /// The loop behind `run`, over any input source and writer, so it is testable
   /// and so an async app can drive its own `select!`.
   pub struct Driver<A: Application, W: Write> { /* app, screen, focus, clock, dirty */ }
   impl<A: Application, W: Write> Driver<A, W> {
       pub fn new(app: A, screen: Screen<W>, clock: Clock, frame_interval: Duration) -> Self { todo!() }
       pub fn input(&mut self, input: Input) { todo!() }
       pub fn message(&mut self, message: A::Message) { todo!() }
       /// Draws if dirty and the interval has passed; returns the next wake-up.
       pub fn turn(&mut self) -> Result<Option<Instant>, TerminalError> { todo!() }
       pub fn app(&mut self) -> &mut A { todo!() }
       pub fn should_quit(&self) -> bool { todo!() }
   }
   ```

4. run → **PASS**

## T6: Test window

`crates/tuirs/src/testing/mod.rs` (port the shape of `misty/src/testing`)

1. test:

   ```rust
   #[test]
   fn rows_returns_the_drawn_text_with_trailing_blanks_trimmed() { todo!() }

   #[test]
   fn advance_moves_the_clock_and_runs_due_wakeups() { todo!() }

   #[test]
   fn click_goes_through_the_focus_tree_like_a_real_pointer_press() { todo!() }
   ```

2. run → **FAIL**
3. impl:

   ```rust
   pub struct TestWindow<A: Application> { /* Driver<A, Vec<u8>> */ }
   impl<A: Application> TestWindow<A> {
       pub fn new(app: A, size: Size) -> Self { todo!() }
       pub fn app(&mut self) -> &mut A { todo!() }
       pub fn key(&mut self, notation: &str) -> &mut Self { todo!() }
       pub fn paste(&mut self, text: &str) -> &mut Self { todo!() }
       pub fn click(&mut self, point: Point) -> &mut Self { todo!() }
       pub fn drag(&mut self, from: Point, to: Point) -> &mut Self { todo!() }
       pub fn wheel(&mut self, point: Point, rows: i16) -> &mut Self { todo!() }
       pub fn resize(&mut self, size: Size) -> &mut Self { todo!() }
       pub fn send(&mut self, message: A::Message) -> &mut Self { todo!() }
       pub fn advance(&mut self, by: Duration) -> &mut Self { todo!() }
       pub fn cell(&self, point: Point) -> &Cell { todo!() }
       pub fn rows(&self) -> Vec<String> { todo!() }
       pub fn find(&self, text: &str) -> Option<Point> { todo!() }
       pub fn cursor(&self) -> Option<Cursor> { todo!() }
       pub fn effects(&mut self) -> Vec<Effect> { todo!() }
       pub fn frames_drawn(&self) -> usize { todo!() }
   }

   /// Draws one widget alone, for widget unit tests.
   pub fn draw_widget<W: Widget>(widget: &mut W, size: Size, theme: &Theme) -> CellBuffer { todo!() }
   ```

4. run → **PASS**
5. commit: `feat: add widget contract, focus tree, runtime, and test window`

## T7: Static widgets

`crates/tuirs/src/widgets/{paragraph,rule,block,spinner}.rs`

1. test:

   ```rust
   #[test]
   fn paragraph_measure_equals_rows_drawn() { todo!() }

   #[test]
   fn rule_spans_the_full_area_width_at_any_width() { todo!() }

   #[test]
   fn fill_paints_the_band_to_the_right_edge_past_the_text() { todo!() }

   #[test]
   fn block_title_is_truncated_not_wrapped_when_too_long() { todo!() }

   #[test]
   fn spinner_frame_depends_only_on_the_time_passed() { todo!() }
   ```

2. run → **FAIL**
3. impl:

   ```rust
   pub struct Paragraph { /* id, text, wrap, cache */ }
   impl Paragraph {
       pub fn new(id: WidgetId, text: Text) -> Self { todo!() }
       pub fn wrap(self, mode: WrapMode) -> Self { todo!() }
       pub fn set_text(&mut self, text: Text) { todo!() }
   }

   pub struct Rule { /* id, glyph, role, title */ }
   impl Rule {
       pub fn new(id: WidgetId) -> Self { todo!() }
       pub fn title(self, title: Line) -> Self { todo!() }
   }

   /// A line whose background runs to the area's right edge.
   pub struct Fill { /* id, line, style */ }

   pub struct Borders(u8); // BOTTOM, LEFT, RIGHT, TOP
   pub struct Block { /* id, borders, title */ }
   impl Block {
       pub fn new(id: WidgetId, borders: Borders) -> Self { todo!() }
       pub fn title(self, title: Line) -> Self { todo!() }
   }
   // Widget::Output for Block = Rect (the inner area).

   pub struct Spinner { /* id, started */ }
   pub const SPINNER_INTERVAL: Duration = Duration::from_millis(100);
   ```

4. run → **PASS**

## T8: Scroll view

`crates/tuirs/src/widgets/scroll_view.rs`

1. test:

   ```rust
   #[test]
   fn offset_past_u16_max_rows_scrolls_correctly() { todo!() }

   #[test]
   fn stick_to_bottom_follows_growth_until_the_user_scrolls_up() { todo!() }

   #[test]
   fn width_change_keeps_the_anchor_row_in_view() { todo!() }
   ```

2. run → **FAIL**
3. impl:

   ```rust
   pub struct ScrollState { /* content_rows, offset, stick_to_bottom, viewport_rows */ }
   impl ScrollState {
       pub fn new() -> Self { todo!() }
       pub fn set_extent(&mut self, content_rows: usize, viewport_rows: u16) { todo!() }
       pub fn scroll_by(&mut self, rows: isize) { todo!() }
       pub fn page(&mut self, pages: isize) { todo!() }
       pub fn to_bottom(&mut self) { todo!() }
       pub fn offset(&self) -> usize { todo!() }
       pub fn rows_below(&self) -> usize { todo!() }
       pub fn visible(&self) -> Range<usize> { todo!() }
   }
   ```

4. run → **PASS**

## T9: Transcript

`crates/tuirs/src/widgets/transcript/{mod,source,selection}.rs`

1. test:

   ```rust
   #[test]
   fn idle_frame_builds_no_block() {
       // arrange: counting source, draw twice
       // assert: build count unchanged after the second draw
       todo!()
   }

   #[test]
   fn bumping_one_version_rebuilds_only_that_block() { todo!() }

   #[test]
   fn only_blocks_in_or_near_the_viewport_are_built_on_first_draw_at_the_tail() { todo!() }

   #[test]
   fn hit_test_returns_the_block_and_byte_offset_under_a_cell() { todo!() }

   #[test]
   fn selection_across_blocks_copies_text_with_wrapped_rows_rejoined() { todo!() }

   #[test]
   fn width_change_keeps_the_top_visible_block_in_view() { todo!() }

   #[test]
   fn removed_block_is_dropped_from_the_cache() { todo!() }
   ```

2. run → **FAIL**
3. impl:

   ```rust
   /// What the app lends the transcript for one call.
   pub trait TranscriptSource {
       fn len(&self) -> usize;
       fn id(&self, index: usize) -> BlockId;
       fn version(&self, index: usize) -> Version;
       /// Builds the block's text for `width`; called only on a cache miss.
       fn build(&self, index: usize, width: u16, theme: &Theme) -> Text;
       /// Blank rows after the block.
       fn gap(&self, _index: usize) -> u16 { 0 }
   }

   pub struct Transcript { /* id, cache, heights, scroll, selection */ }
   impl Transcript {
       pub fn new(id: WidgetId) -> Self { todo!() }
       pub fn lend<'a, S: TranscriptSource>(&'a mut self, source: &'a S) -> Lent<'a, Self, &'a S> { todo!() }
       pub fn scroll(&mut self) -> &mut ScrollState { todo!() }
       pub fn hit_test(&self, point: Point) -> Option<BlockHit> { todo!() }
       pub fn selection(&self) -> Option<&Selection> { todo!() }
       pub fn selected_text<S: TranscriptSource>(&self, source: &S) -> Option<String> { todo!() }
       pub fn clear_selection(&mut self) { todo!() }
   }
   pub struct BlockHit { pub block: BlockId, pub index: usize, pub offset: LineOffset }

   #[non_exhaustive]
   pub enum TranscriptResponse {
       Clicked(BlockHit),
       Ignored,
       Scrolled,
       SelectionChanged,
   }
   ```

   Notes for the implementer: block heights are estimated for blocks never built and corrected when built; the estimate must not make the viewport jump when the user is at the bottom. Selection granularity follows click count (cell, word, line).

4. run → **PASS**
5. Replace `TuirsPath` in `benches/replay` with a `Transcript` over the fixture; rerun; save `docs/benchmarks/phase-2.md`. `idle_frame` and `stream_append` must be flat from N = 100 to N = 10,000.
6. commit: `feat: add static widgets, scroll view, and transcript`

## T10: Text field and text area

`crates/tuirs/src/widgets/{text_field,text_area}.rs` (port from misty; cell wrapping only)

1. test:

   ```rust
   #[test]
   fn caret_cell_is_right_after_a_wide_cluster() { todo!() }

   #[test]
   fn click_on_a_wrapped_row_places_the_caret_at_that_byte_offset() { todo!() }

   #[test]
   fn text_area_grows_to_max_rows_then_scrolls() { todo!() }

   #[test]
   fn paste_with_newlines_inserts_them_in_a_text_area_and_strips_them_in_a_field() { todo!() }

   #[test]
   fn value_prop_change_from_the_app_resets_the_caret_into_range() { todo!() }
   ```

2. run → **FAIL**
3. impl:

   ```rust
   pub struct TextField { /* id, edit: LineEdit, focused, mask, scroll */ }
   impl TextField {
       pub fn new(id: WidgetId) -> Self { todo!() }
       pub fn masked(self, mask: bool) -> Self { todo!() }
       pub fn set_value(&mut self, value: &str) { todo!() }
       pub fn value(&self) -> &str { todo!() }
   }
   pub struct TextArea { /* id, edit, focused, max_rows, scroll */ }
   impl TextArea {
       pub fn new(id: WidgetId) -> Self { todo!() }
       pub fn max_rows(self, rows: u16) -> Self { todo!() }
       pub fn set_value(&mut self, value: &str) { todo!() }
       pub fn value(&self) -> &str { todo!() }
   }
   #[non_exhaustive]
   pub enum TextResponse { Changed, Ignored, Moved, Submitted }
   ```

4. run → **PASS**

## T11: Picker

`crates/tuirs/src/widgets/picker.rs` (port `picker/{matcher,query,row}` at the size summer-code needs: a synchronous in-memory list)

1. test:

   ```rust
   #[test]
   fn typing_filters_and_ranks_rows_by_fuzzy_score() { todo!() }

   #[test]
   fn matched_characters_are_drawn_in_the_accent_style() { todo!() }

   #[test]
   fn cursor_stays_on_the_same_item_when_the_filter_narrows_around_it() { todo!() }

   #[test]
   fn enter_reports_the_chosen_source_index_not_the_filtered_row() { todo!() }
   ```

2. run → **FAIL**
3. impl:

   ```rust
   pub trait PickerSource {
       fn len(&self) -> usize;
       fn label(&self, index: usize) -> &str;
       fn detail(&self, _index: usize) -> Option<&str> { None }
   }
   pub struct Picker { /* id, field: TextField, list: ListState, matches */ }
   impl Picker {
       pub fn new(id: WidgetId) -> Self { todo!() }
       pub fn lend<'a, S: PickerSource>(&'a mut self, source: &'a S) -> Lent<'a, Self, &'a S> { todo!() }
       pub fn query(&self) -> &str { todo!() }
   }
   #[non_exhaustive]
   pub enum PickerResponse { Cancelled, Chosen(usize), Ignored, Used }
   ```

4. run → **PASS**

## T12: Popup, context menu, status line

`crates/tuirs/src/widgets/{popup,context_menu,status_line}.rs`

1. test:

   ```rust
   #[test]
   fn popup_blanks_every_cell_of_its_area_before_drawing_content() {
       // arrange: base layer full of 'x', popup with one short row
       // assert: no 'x' inside the popup rect
       todo!()
   }

   #[test]
   fn popup_is_placed_fully_on_screen_near_its_anchor() { todo!() }

   #[test]
   fn context_menu_click_outside_dismisses_and_click_on_item_chooses() { todo!() }

   #[test]
   fn status_line_drops_lowest_priority_segments_first_when_narrow() { todo!() }
   ```

2. run → **FAIL**
3. impl:

   ```rust
   pub enum Placement { Above(Point), Below(Point), Centered }
   pub struct Popup { /* id, placement, size */ }
   impl Popup {
       pub fn new(id: WidgetId, placement: Placement, size: Size) -> Self { todo!() }
       /// Opens the overlay, clears the area, traps focus, and draws `content` inside.
       pub fn show<T>(
           &mut self,
           frame: &mut Frame<'_>,
           theme: &Theme,
           content: impl FnOnce(&mut Frame<'_>, Rect) -> T,
       ) -> T { todo!() }
   }

   pub struct MenuItem { pub enabled: bool, pub hint: Option<String>, pub label: String }
   pub struct ContextMenu { /* id, anchor, cursor, items */ }
   #[non_exhaustive]
   pub enum MenuResponse { Chosen(usize), Dismissed, Ignored, Used }

   pub struct Segment { pub line: Line, pub priority: u8 }
   pub struct StatusLine { /* id, left: Vec<Segment>, right: Vec<Segment> */ }
   ```

4. run → **PASS**

## T13: Terminal effects

`crates/tuirs/src/backend/osc.rs`

1. test:

   ```rust
   #[test]
   fn osc52_payload_is_base64_and_wrapped_for_tmux_when_in_tmux() { todo!() }

   #[test]
   fn hyperlink_open_and_close_bracket_the_text() { todo!() }

   #[test]
   fn title_with_control_characters_is_sanitized() { todo!() }
   ```

2. run → **FAIL**
3. impl:

   ```rust
   pub fn copy_sequence(text: &str, in_tmux: bool) -> Vec<u8> { todo!() }
   pub fn title_sequence(title: &str) -> Vec<u8> { todo!() }
   pub fn cursor_shape_sequence(shape: CursorShape) -> Vec<u8> { todo!() }
   pub fn notify_sequence(message: &str) -> Vec<u8> { todo!() }
   ```

   OSC 8: add `link: Option<LinkId>` to `Style`, with a `LinkTable` on `CellBuffer`; `Screen::present` brackets runs that share a link. The runtime writes each queued `Effect` through `Screen::write_raw` after the frame.

4. run → **PASS**

## T14: Examples and layers

`examples/*.rs`, `crates/tuirs/tests/layers.rs`

1. One example per widget plus `chat.rs`: a transcript, a text area and a status line fed by a thread that streams text through a `Waker`. Each example under 120 lines.
2. Each example has a test that drives it through `TestWindow` for one interaction.
3. Extend the layers test with `widgets` and `runtime`.
4. run → **PASS**
5. commit: `feat: add editors, picker, overlays, terminal effects, and examples`

## Done when

- `cargo test --workspace --features testing` and `cargo clippy --workspace --all-targets` pass with no warnings.
- `docs/benchmarks/phase-2.md` shows `idle_frame` and `stream_append` flat across N, and each scenario faster than the phase 1 ratatui baseline at N = 1,000.
- `cargo run --example chat` works by hand in a real terminal: streaming, scroll back, resize, mouse selection and copy.
