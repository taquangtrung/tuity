# tuirs Phase 3 Plan: Port summer-code

> use `code-drive-subagents` or `code-execute-plan`

**goal:** Replace ratatui and crossterm in `summer-code/crates/cli` with tuirs, keeping behavior and tests, and remove the per-frame transcript rebuild.

**test cmd:** `cargo test -p summer-code` (run in `~/Workspace/apps/summer-code`)

**spec:** `.agents/specs/2026-12-19-16-12-47-tuirs-specs.md`

**depends on:** phase 2 plan complete.

**before starting:** summer-code has uncommitted work splitting out `crates/session`. Start this port on a new branch after that work is committed.

**scope rule:** keep summer-code's own `InputEditor`, markdown renderer, highlighter and reducer. This phase changes what they draw with, not what they do. Swapping `InputEditor` for the tuirs `TextArea` is a separate, later change.

All paths below are under `~/Workspace/apps/summer-code/crates/cli/src/` unless they start with `Cargo.toml`.

## Files

| +/~ | Path | What |
|-----|------|------|
| ~ | `Cargo.toml`, `crates/cli/Cargo.toml` | Add `tuirs`; remove `ratatui`, `crossterm` at the end |
| ~ | `tui/theme.rs` | Palette as tuirs `Style` and `Theme` |
| ~ | `tui/markdown.rs` | Emit tuirs `Text`; drop `RULE` and `FILL` sentinels and the thread-local cache |
| ~ | `tui/statusline.rs` | Replace the hand-written SGR parser with `parse_ansi` |
| ~ | `keybindings.rs`, `console.rs`, `tui/{input/mod,picker,detail,section,login,context_menu}.rs` | tuirs `Key` in place of crossterm `KeyEvent` |
| ~ | `tui/state/mod.rs` | Per-item `BlockId` and `Version` |
| + | `tui/view/transcript.rs` | `TranscriptSource` over `TuiState` |
| ~ | `tui/view/mod.rs` | Draw with tuirs `Frame`; delete `transcript_lines` per-frame path, `fit_rules`, `anchor_scroll`, `tail_window`, `visible_owners`, `wrapped_line_rows` |
| ~ | `tui/mouse.rs` | Selection through `Transcript`; delete buffer scraping and the wheel `Command` impls |
| ~ | `tui/mod.rs` | Event loop over tuirs `Driver`, session and effects |
| ~ | `tui/view/tests.rs`, `tui/tests.rs`, `tui/input/tests.rs` | Port to `TestWindow` and tuirs `Key` |
| ~ | `README.md`, `CHANGELOG.md` | Note the change |

## T1: Dependency and theme

`Cargo.toml`, `crates/cli/Cargo.toml`, `tui/theme.rs`

1. Add `tuirs` as a path dependency through `.cargo/local.toml`, the way `cherry` is patched today, with a version requirement in `Cargo.toml`. Keep ratatui until T9.
2. test:

   ```rust
   #[test]
   fn every_theme_role_maps_to_the_colour_it_had_under_ratatui() {
       // table: role name, expected Color
       todo!()
   }
   ```

3. impl: rewrite each `theme.rs` function to return `tuirs::Style`; build one `tuirs::Theme` from them.
4. run → **PASS**

## T2: Text producers

`tui/markdown.rs`, `tui/statusline.rs`

1. test:

   ```rust
   #[test]
   fn tab_in_a_code_fence_expands_to_the_next_stop() { todo!() }

   #[test]
   fn horizontal_rule_and_diff_band_reach_the_right_edge_at_any_width() {
       // draw at width 40 and 120 through draw_widget
       todo!()
   }

   #[test]
   fn tool_output_with_sgr_codes_shows_colour_and_no_escape_text() { todo!() }
   ```

2. run → **FAIL**
3. impl:

   ```rust
   /// One rendered row of a block: plain text, a full-width rule, or a filled band.
   pub enum Row { Band(Line, Style), Rule, Text(Line) }

   pub fn render_markdown(text: &str, theme: &Theme) -> Vec<Row> { todo!() }
   pub fn render_tool_output(text: &str) -> Text { todo!() } // calls: tuirs parse_ansi
   ```

   Delete `render_markdown_cached`, the thread-local map, the `RULE` and `FILL` constants, the three tab replacements, and the SGR parser in `statusline.rs:580-700`. Caching now belongs to the transcript's `LayoutCache`. `Rule` and `Band` rows are drawn width-aware by the source in T4.

4. run → **PASS**

## T3: Key types

`keybindings.rs`, `console.rs`, `tui/input/mod.rs`, `tui/picker.rs`, `tui/detail.rs`, `tui/section.rs`, `tui/login.rs`, `tui/context_menu.rs`

1. test:

   ```rust
   #[test]
   fn every_binding_in_the_default_keybindings_file_parses_to_the_same_action() {
       // arrange: the shipped default keybindings.json
       todo!()
   }

   #[test]
   fn user_file_with_the_old_spelling_still_loads() { todo!() }
   ```

2. run → **FAIL**
3. impl: replace `KeyEvent`, `KeyCode`, `KeyModifiers` with `tuirs::Key`, `KeyCode`, `Mods` (about 340 sites, mechanical). In `keybindings.rs`, parse with `tuirs_core::key::parse_sequence` and keep a fallback for any spelling the old parser accepted that the notation does not.
4. run → **PASS** (`tui/input/tests.rs`, 51 tests, pass after the same mechanical change)

## T4: Transcript source

`tui/state/mod.rs`, `tui/view/transcript.rs`

1. test:

   ```rust
   #[test]
   fn appending_a_token_bumps_only_the_streaming_items_version() { todo!() }

   #[test]
   fn folding_or_unfolding_an_item_bumps_its_version() { todo!() }

   #[test]
   fn source_builds_the_same_rows_the_old_transcript_lines_produced() {
       // for each item kind: user, assistant, tool, diff, notice
       todo!()
   }

   #[test]
   fn hit_on_a_tool_header_maps_to_its_item_for_fold_toggling() { todo!() }
   ```

2. run → **FAIL**
3. impl:

   ```rust
   // state/mod.rs: each transcript item gains
   pub struct ItemMeta { pub id: BlockId, pub version: Version }
   // reduce() bumps `version` wherever it mutates an item.

   // view/transcript.rs
   pub struct StateSource<'a> { pub expanded: bool, pub state: &'a TuiState }
   impl TranscriptSource for StateSource<'_> { /* build: calls the existing per-item row builders */ }
   ```

   `expanded: true` is the Ctrl+O pager, which today re-wraps everything each frame; it uses a second `Transcript` with its own cache.

4. run → **PASS**

## T5: View

`tui/view/mod.rs`

1. test: port `view/tests.rs` (81 tests) first, changing only the harness:

   ```rust
   /// Replaces the TestBackend helper at view/tests.rs:1246.
   fn frame_rows(state: &TuiState, input: &InputEditor, size: Size) -> Vec<String> { todo!() }
   fn cell_at(state: &TuiState, input: &InputEditor, size: Size, at: Point) -> Cell { todo!() }
   ```

   Add:

   ```rust
   #[test]
   fn popup_row_shorter_than_the_popup_shows_no_transcript_text() { todo!() }

   #[test]
   fn transcript_of_70_000_rows_scrolls_to_its_first_row() { todo!() }

   #[test]
   fn second_draw_with_unchanged_state_builds_no_transcript_block() { todo!() }
   ```

   Move the `/tmp/frames` side effect of `zz_dump_frames` behind an env variable.

2. run → **FAIL** (compile errors in `view/mod.rs`)
3. impl:

   ```rust
   pub struct View { /* context_menu, pager: Transcript, popup, transcript: Transcript */ }
   impl View {
       pub fn draw(&mut self, frame: &mut Frame<'_>, state: &TuiState, input: &InputEditor, theme: &Theme) { todo!() }
       pub fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>, state: &TuiState) -> ViewResponse { todo!() }
   }
   ```

   `Areas::of` keeps its arithmetic on tuirs `Rect`. Every popup at the old lines 971, 2504, 2562, 2590 and 2675 goes through `Popup::show`. Delete `transcript_lines` as a per-frame call, `fit_rules`, `anchor_scroll`, `tail_window`, `visible_owners`, `wrapped_line_rows`, `wrapped_height` and `head_window`.

4. run → **PASS**

## T6: Mouse and selection

`tui/mouse.rs`

1. test:

   ```rust
   #[test]
   fn drag_selection_copies_the_text_that_was_on_screen() {
       // regression: the old path read a buffer ratatui had already reset
       todo!()
   }

   #[test]
   fn double_click_selects_a_word_and_triple_click_a_line() { todo!() }

   #[test]
   fn selection_spanning_a_wrapped_line_copies_it_without_an_inserted_newline() { todo!() }

   #[test]
   fn wheel_scrolls_the_region_under_the_pointer() { todo!() }
   ```

2. run → **FAIL**
3. impl: route pointer input through `View::handle`; the transcript's selection replaces cell scraping at `mouse.rs:351-441`; selection in non-transcript regions reads `Screen::last_frame`. Delete `EnableWheel`, `DisableWheel` and the `current_buffer_mut` calls. Fix the module doc that says `?1002` is off.
4. run → **PASS**

## T7: Driver

`tui/mod.rs`

1. test (port `tui/tests.rs`, 7 tests, then add):

   ```rust
   #[test]
   fn idle_key_that_changes_nothing_draws_no_frame() { todo!() }

   #[test]
   fn burst_of_engine_events_inside_one_interval_draws_one_frame() { todo!() }

   #[test]
   fn keys_typed_before_a_permission_prompt_are_discarded() { todo!() }
   ```

2. run → **FAIL**
3. impl:

   ```rust
   pub struct TuiApp { /* input: InputEditor, state: TuiState, view: View, theme */ }
   impl Application for TuiApp {
       type Message = UiMessage;
       /* handle: the intercept chain from tui/mod.rs:482-731 and 886-990 */
   }
   pub enum UiMessage { Engine(UiEvent), Permission(PermissionRequest) }
   ```

   Keep the tokio `select!` over tuirs `input_stream()`, the engine channel and the permission channel, calling `Driver::input`, `Driver::message` and `Driver::turn`. This removes the unconditional idle redraw at line 443 and the hand-written pacing at 809-826. Replace `restore_terminal`, the panic hook, the title stack, OSC 52, the notification write and the Ctrl-G teardown with `TerminalSession`, `TerminalSession::suspend` and `Effect`. Keep the stderr redirect in `platform.rs`.

4. run → **PASS**

## T8: Manual check in a real terminal

1. Run `summer` and check, in at least two terminals (one of them tmux):
   - streaming reply, scroll back while streaming, return to bottom;
   - resize narrower and wider during a stream;
   - CJK and emoji reply scrolls to its end;
   - fold and unfold by click; pager (Ctrl+O);
   - picker, login, context menu, error banner draw over the transcript cleanly;
   - drag, double and triple click copy; paste; external editor (Ctrl-G); Ctrl-L;
   - panic restores the terminal (trigger with a debug-only command).
2. Record anything that differs from the ratatui build and fix or list it.

## T9: Remove ratatui

`Cargo.toml`, `crates/cli/Cargo.toml`, `README.md`, `CHANGELOG.md`

1. Remove `ratatui` and `crossterm` from both manifests; `grep -rn "ratatui\|crossterm" crates` returns only prose.
2. `cherry` is declared but unused today, and the README says the input box is built on it. Ask the user whether to remove the dependency and correct the README; do not decide silently.
3. Run summer-code's own `bench/` if it covers the TUI; otherwise run the tuirs replay benchmark with the summer-code source and save `docs/benchmarks/phase-3.md` in tuirs.
4. run → **PASS**: `cargo test --workspace`, `cargo clippy --workspace --all-targets`
5. commit: `feat(tui): replace ratatui with tuirs`

## Done when

- No ratatui or crossterm import remains in summer-code.
- All ported tests pass, plus the new regression tests in T5, T6 and T7.
- An idle frame builds no transcript block, and frame time does not grow with transcript length in the benchmark.
- The manual check list in T8 is clean or its differences are listed for the user.
