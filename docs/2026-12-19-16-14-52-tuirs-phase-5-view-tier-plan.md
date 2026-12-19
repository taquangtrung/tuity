# tuirs Phase 5 Plan: Declarative View Tier

> use `code-drive-subagents` or `code-execute-plan`

**goal:** Add an element tree with a store keyed by widget id on top of the phase 2 contract, so apps can describe forms and dialogs as a view function, without breaking the low-level tier.

**test cmd:** `cargo test --workspace --features testing`

**spec:** `.agents/specs/2026-12-19-16-12-47-tuirs-specs.md`

**depends on:** phase 4 plan complete.

**status of this plan:** an outline. It fixes the design and the task order; the signatures are a starting point to re-derive from `~/Workspace/apps/misty/docs/design/element-tree.md` and `misty/src/view/` when the phase starts, because they depend on how the widget contract settled in phases 2 to 4.

**design, taken from misty's element tree:**

- The app writes `fn view(&self) -> Element<'_, Self>`; the tree is rebuilt on every input and every frame.
- Controls are fully controlled. A callback is a closure over `&mut App` and the new value; callbacks are queued and run after the tree is dropped.
- View state (caret, scroll, open list) lives in a `Store` keyed by `WidgetId`. The default id is the element's path in the tree; `.id()` overrides it.
- No render-tree diff: the only diff is which ids are new and which are gone.
- No signals and no immediate mode.

## Files

| +/~ | Path | What |
|-----|------|------|
| + | `crates/tuirs/src/view/element.rs` | `Element`, node kinds, builders |
| + | `crates/tuirs/src/view/layout.rs` | Row and column layout in cells |
| + | `crates/tuirs/src/view/control.rs` | `Control`: props to stored widget |
| + | `crates/tuirs/src/view/store.rs` | `Store`: widgets by id, sync, dispatch, draw |
| + | `crates/tuirs/src/view/app.rs` | `App` trait, `run_app` |
| + | `crates/tuirs/src/view/controls/*.rs` | One file per control over a phase 2 widget |
| ~ | `crates/tuirs/src/testing/mod.rs` | `TreeWindow`: drive an `App` by label |
| ~ | `crates/tuirs/tests/layers.rs` | Add `view` above `widgets` |

## T1: Layout

`crates/tuirs/src/view/layout.rs`

1. test:

   ```rust
   #[test]
   fn fixed_children_take_their_size_and_flex_children_share_the_rest_by_weight() { todo!() }

   #[test]
   fn column_height_is_the_sum_of_measured_children_plus_gaps() { todo!() }

   #[test]
   fn remainder_cells_go_to_the_first_flex_children_so_sizes_sum_exactly() { todo!() }

   #[test]
   fn children_that_do_not_fit_are_clipped_not_overlapped() { todo!() }
   ```

2. impl:

   ```rust
   pub enum Extent { Auto, Cells(u16), Flex(u16), Percent(u8) }
   pub enum Axis { Column, Row }
   pub struct LayoutStyle {
       pub gap: u16, pub height: Extent, pub padding: Edges, pub width: Extent,
   }
   pub struct Edges { pub bottom: u16, pub left: u16, pub right: u16, pub top: u16 }

   /// Places `children` along `axis` inside `area`; `measure` answers rows for a width.
   pub fn place(
       axis: Axis,
       area: Rect,
       children: &[LayoutStyle],
       measure: impl Fn(usize, u16) -> usize,
   ) -> Vec<Rect> { todo!() }
   ```

   Decide here, with a short written comparison, whether an integer flex solver is enough or `taffy` is worth a dependency. Default: write the integer solver; cells make rounding the hard part, and taffy works in floats.

## T2: Element tree and controls

`crates/tuirs/src/view/element.rs`, `view/control.rs`

1. test:

   ```rust
   #[test]
   fn default_id_is_the_path_and_survives_a_sibling_being_appended() { todo!() }

   #[test]
   fn explicit_id_keeps_state_when_the_element_moves() { todo!() }
   ```

2. impl:

   ```rust
   pub struct Element<'a, A> { /* id, kind, style */ }
   enum Kind<'a, A> {
       Container(Container<'a, A>),
       Control(Box<dyn Node<A> + 'a>),
       Text(Text),
   }
   pub fn column<'a, A>(children: impl IntoIterator<Item = Element<'a, A>>) -> Element<'a, A> { todo!() }
   pub fn row<'a, A>(children: impl IntoIterator<Item = Element<'a, A>>) -> Element<'a, A> { todo!() }
   pub fn text<'a, A>(text: impl Into<Text>) -> Element<'a, A> { todo!() }

   /// A control: the props of one widget and what to call when it responds.
   pub trait Control<A> {
       type Widget: Widget + 'static;
       fn create(&self, id: WidgetId) -> Self::Widget;
       fn sync(&self, widget: &mut Self::Widget);
       fn respond(&self, response: <Self::Widget as Widget>::Response, calls: &mut Calls<A>);
   }
   pub struct Calls<A> { /* Vec<Box<dyn FnOnce(&mut A)>> */ }
   ```

## T3: Store

`crates/tuirs/src/view/store.rs`

1. test:

   ```rust
   #[test]
   fn widget_state_persists_across_rebuilds_with_the_same_id() { todo!() }

   #[test]
   fn widget_whose_id_left_the_tree_is_dropped() { todo!() }

   #[test]
   fn callback_runs_after_the_tree_is_dropped_and_sees_the_new_value() { todo!() }

   #[test]
   fn key_nobody_took_reaches_the_apps_key_handler() { todo!() }

   #[test]
   fn prop_changed_by_the_app_overrides_the_stored_widgets_value() { todo!() }
   ```

2. impl:

   ```rust
   pub struct Store { /* entries: HashMap<WidgetId, Box<dyn Stored>>, focus, layout */ }
   impl Store {
       pub fn new() -> Self { todo!() }
       /// Flatten, sync props, drop ids that are gone.
       pub fn sync<A>(&mut self, root: &Element<'_, A>) { todo!() }
       pub fn handle<A>(&mut self, root: &Element<'_, A>, input: &Input, cx: &mut EventCx<'_>) -> Calls<A> { todo!() }
       pub fn draw<A>(&mut self, root: &Element<'_, A>, frame: &mut Frame<'_>, theme: &Theme) { todo!() }
   }
   ```

## T4: App and controls

`crates/tuirs/src/view/app.rs`, `view/controls/*.rs`

1. impl:

   ```rust
   pub trait App: Sized {
       fn view(&self) -> Element<'_, Self>;
       fn key(&mut self, _key: Key) -> bool { false }
       fn theme(&self) -> &Theme;
   }
   pub type Update<A> = Box<dyn FnOnce(&mut A) + Send>;
   pub fn run_app<A: App>(options: RunOptions, build: impl FnOnce(Waker<Update<A>>) -> A) -> Result<A, TerminalError> { todo!() }
   ```

2. Controls, one test file each, each a thin `Control` over a phase 2 widget: text field, text area, picker, paragraph, rule, block, status line, popup, transcript.
3. New controls with no phase 2 widget, added as widgets first: button, checkbox, select.
4. `run_app` is an `Application` that owns a `Store`; the low-level tier is unchanged and an `Application` can embed a view tree in one area.

## T5: Tree window, examples, docs

1. `TreeWindow<A: App>`: find controls by label text, then `click`, `type_text`, `key`, `advance`.
2. Examples: `form.rs`, `dialog.rs`, and `chat.rs` rewritten on the view tier next to the low-level one.
3. Guide: `docs/guide/view-tier.md`, including when to stay on the low-level tier.
4. Benchmark: rebuilding and laying out a 9-field form, the measure misty quotes for its tree, recorded in `docs/benchmarks/phase-5.md`.
5. commit: `feat: add declarative view tier`

## Done when

- No public item from phases 2 to 4 changed signature; `cargo semver-checks` against the last release is clean.
- The three examples run and their `TreeWindow` tests pass.
