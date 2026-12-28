# The view tier

The view tier lets an app describe its screen as a tree of elements built from its state, instead of owning widgets and routing input to them by hand. The app implements [`App`]: `view` returns the tree, and each control reports changes through a callback that runs on the app's state.

The tree is rebuilt on every input and every frame, but the widgets it describes live on in a store, keyed by id. A text field keeps its caret and a transcript its scroll position between rebuilds.

The view tier sits on top of the low-level tier and changes nothing in it. [`run_app`] runs an `App` through the same runtime as `run`. `ViewApp` wraps an `App` as an ordinary `Application`, so an inline viewport, a test window, or your own driver runs a view app like any other.

## A first app

```rust
use tuity::text::Line;
use tuity::view::controls::{button, checkbox, text_field};
use tuity::view::{App, Element, column, row, text};

#[derive(Default)]
struct Settings {
    name: String,
    saved: bool,
    wrap: bool,
}

impl App for Settings {
    fn view(&self) -> Element<'_, Self> {
        column([
            text(Line::raw("Settings")),
            text_field(&self.name)
                .on_change(|app: &mut Self, name| app.name = name)
                .into(),
            checkbox("Wrap lines", self.wrap)
                .on_change(|app: &mut Self, wrap| app.wrap = wrap)
                .into(),
            row([button("Save").on_press(|app: &mut Self| app.saved = true).into()]),
        ])
        .gap(1)
    }
}
```

Run it with `run_app(RunOptions::default(), |_waker| Settings::default())`, which returns the app when it quits.

The controls show values from the app (`&self.name`, `self.wrap`), and every change goes back through a callback. A control without a callback is read-only: a checkbox with no `on_change` keeps showing the app's value, and a button with no `on_press` is drawn disabled.

## How an input flows

On each input the view tier:

1. Builds the tree with `view` and syncs it into the store, creating widgets for new ids and dropping widgets whose ids are gone.
2. Routes the input through the focus tree to the control it reaches, which hands it to its widget.
3. Drops the tree, then runs the callbacks the input queued, in order, on `&mut` app. Callbacks are `'static` closures, so the tree's borrow of the app has ended by the time they run.
4. Offers a key no control used to [`App::key`], the app's keymap.
5. Asks [`App::should_quit`]. Callbacks can only change the app's state, so quitting is state too.

Other threads change the app by sending an [`Update`] (a boxed `FnOnce(&mut A)`) through the waker `run_app` passes to the builder. The screen is drawn again after each one.

## Ids

A control's widget is stored under its id. By default the id is the control's path in the tree: the root, then the index of each child on the way down. `.id("name")` gives an element a name instead, and the children of a named element take their ids from that name.

Path ids are stable only while the shape of the tree is. If a container gains or loses a child between rebuilds, the controls after that point shift, and would take each other's widgets. To catch this:

- Debug builds panic on an unnamed control that may have shifted this way, and on two elements with the same id.
- Release builds give the later of two clashing elements an id of its own, so each keeps its widget and callbacks.

Name the controls of any list that grows or shrinks.

## Layout

A `column` stacks its children and a `row` places them side by side, with `.gap(cells)` between them and `.padding(edges)` inside. Each element's `.width` and `.height` take an `Extent`:

- `Auto`, the default, is the content's own size: its rows in a column, and in a row its natural width when it has one (a button does) or an equal share of the rest otherwise.
- `Cells(n)` is a fixed size.
- `Flex(weight)` shares what is left among the flexible children by weight.
- `Percent(p)` is a share of the container.

Two more settings say what happens when room is short:

- `.min(cells)` is the fewest cells an element takes along the axis it is stacked on, while its siblings fit.
- `.keep(rank)` decides who gives up cells when the elements do not fit: the lowest rank first, down to nothing. Every element starts at 0, and with equal ranks the last ones are cut at the container's edge.

`.bordered(title)` draws a border around an element with the title in its top edge. `.autofocus()` gives a control the keyboard whenever nothing has it.

## Scrolling

What does not fit is cut at the container's edge. To scroll it instead, wrap it in `scroll(child)`. The child is laid out at its full height, and the element shows a slice of it, with a scroll bar down its right edge when the child is taller.

- **The wheel** over it scrolls it.
- **Tab** to a control out of sight scrolls that control into view.
- **Clicks** reach the control drawn under the pointer.
- **PageUp, PageDown, Home, and End** scroll the innermost `scroll` around the focused control, when that control does not use the key. This happens before the app's `key` sees it.
- **Ctrl+Home and Ctrl+End** do the same, so a text field, which keeps Home and End for its caret, can still reach the top and bottom.

`scroll(child).horizontal()` scrolls sideways instead, and `.both()` scrolls both ways. The child is then laid out at its natural width, such as a row of buttons side by side or a fixed `.width(Extent::Cells(n))`. When that is wider than the view, a bar runs along the bottom edge, the sideways wheel or Shift with the wheel scrolls it, and Tab to a control off to one side scrolls it into view.

When a `scroll` shares a column with other elements, give it a height, such as `.height(Extent::Flex(1))`. Sized to its content, it takes the child's full height and is cut like any other element.

```rust
use tuity::text::Line;
use tuity::view::controls::checkbox;
use tuity::view::layout::Extent;
use tuity::view::{App, Element, column, scroll, text};

const LABELS: [&str; 6] = ["Wrap", "Numbers", "Ruler", "Spelling", "Autosave", "Backups"];

#[derive(Default)]
struct Options {
    flags: [bool; 6],
}

impl App for Options {
    fn view(&self) -> Element<'_, Self> {
        let flags = LABELS.iter().zip(self.flags).enumerate().map(|(index, (label, on))| {
            checkbox(label, on)
                .on_change(move |app: &mut Self, on| app.flags[index] = on)
                .into()
        });
        column([
            text(Line::raw("Options")),
            scroll(column(flags)).height(Extent::Flex(1)),
        ])
    }
}
```

## Layers

A layer draws an element above the rest of the screen. `overlay_if(show, layer(content, size))` adds one when `show` is true. A hidden layer still keeps its slot in the tree, so the ids after it stay the same. `.modal()` keeps Tab inside the layer while it shows; when it closes, the keyboard returns to the control that had it.

```rust
use tuity::geometry::Size;
use tuity::text::Line;
use tuity::view::controls::button;
use tuity::view::{App, Element, column, layer, row, text};

#[derive(Default)]
struct Editor {
    confirming: bool,
}

impl App for Editor {
    fn view(&self) -> Element<'_, Self> {
        let dialog = row([
            button("Yes").on_press(|app: &mut Self| app.confirming = false).into(),
            button("No").on_press(|app: &mut Self| app.confirming = false).into(),
        ])
        .gap(2)
        .bordered("Discard?");
        column([text(Line::raw("Esc to discard"))])
            .overlay_if(self.confirming, layer(dialog, Size::new(24, 3)).modal())
    }
}
```

## The controls

Each control is a thin wrapper over a widget of the low-level tier, in `tuity::view::controls`:

| Control | Shows | Reports |
|---------|-------|---------|
| `button(label)` | a label in brackets | `on_press` |
| `checkbox(label, checked)` | a box and a label | `on_change(bool)` |
| `select(options, chosen)` | the chosen value; opens a list | `on_change(T)` |
| `text_field(value)` | one line, `.masked(true)` for a password | `on_change(String)`, `on_submit` |
| `tabs(titles, selected)` | a row of titles, one selected | `on_select(index)` |
| `text_area(value, version)` | lines that grow to `.max_rows(n)`, a `.placeholder(hint)` while empty, `.highlight(highlighter, language)`, `.suggest(&triggers)` | `on_change(String)`, `on_submit` |
| `picker(source)` | a fuzzy search over a lent source | `on_choose(index)`, `on_cancel` |
| `file_picker(folder)` | files to look through from a folder, `.only_folders()` to ask for a folder | `on_choose(path)`, `on_cancel` |
| `list(source)` | rows of a lent source, `.multi_select(true)` | `on_activate(index)`, `on_move`, `on_toggle(index)` |
| `table(source, &columns)` | a header and rows of a lent source, `.multi_select(true)`, `.sort(order)` | `on_activate(index)`, `on_move`, `on_sort(order)`, `on_toggle(index)` |
| `transcript(source)` | blocks of a lent source, folded by its `fold_lines` | `on_click(hit)`, `on_fold(fold)`, `.copy_on_select()`, `.scroll_to(id)`, `.search(query)` |
| `status_line().left(segment).right(segment)` | segments dropped by priority | nothing |
| `rule(title)` | a line across its row | nothing |
| `progress(ratio)` | a bar with its percent, or a moving block for `None`; `.label(text)` | nothing |
| `picture(&image)` | an image as large as fits, its shape kept | nothing |
| `spinner()` | a turning sign that something runs | nothing |
| `sparkline(&values)` | a series as columns, the latest at the right edge; `.most(value)` | nothing |
| `bar_chart(&bars)` | a labelled bar per row; `.most(value)` | nothing |
| `tree(source)` | nested items of a lent source, or a folder's files | `on_activate(item)`, `on_move(item)` |
| `context_menu(anchor, items)` | a menu below a cell, above everything, open while it is in the tree | `on_choose(index)`, `on_close` |
| `splitter(panes)` | the line between two panes, dragged or moved by the arrows | `on_move(cells)` |
| `toasts(&toasts)` | notices in the corner, above everything, each leaving by itself | nothing |

`text(content)` draws wrapped text.

A few controls take care not to copy or compare more than needed:

- A text field takes the app's value only when it differs from its own, so the caret stays put while the app follows the edits.
- A text area compares a `version` that the app bumps whenever it changes the text itself, so a rebuild compares a number rather than the whole text.
- To let users select and copy text no control handles, return a `WordRule` from `App::screen_selection`.
- The picker, list, table, and transcript are lent the app's data on each call and never copy it. [Lists, tables, and tabs](lists-and-tables.md) covers lists and tables in depth.

To write a control of your own, implement [`Control`]:

- `create` makes the control's widget for an id.
- `sync` copies the props into the widget.
- `handle` turns the widget's response into callback calls.
- `draw` and `measure` pass through to the widget.

`Element::control` turns it into an element.

## Testing

`TreeWindow` runs a view app headless and finds controls by the text they show. See [testing a view app](testing.md#testing-a-view-app).

## Panes the user can size

A `splitter` goes between two elements of a row or column. It reports how many cells it was moved, and the app keeps the size, so it also decides the limits:

```rust
use tuity::text::Line;
use tuity::view::controls::splitter;
use tuity::view::layout::Extent;
use tuity::view::{App, Element, row, text};
use tuity::widgets::Panes;

struct Reader {
    side: u16,
}

impl App for Reader {
    fn view(&self) -> Element<'_, Self> {
        let line = splitter(Panes::SideBySide).on_move(|app: &mut Self, cells| {
            app.side = app.side.saturating_add_signed(cells).clamp(10, 60);
        });
        row([
            text(Line::raw("contents")).width(Extent::Cells(self.side)),
            line.into(),
            text(Line::raw("page")).width(Extent::Flex(1)),
        ])
    }
}
```

## Suggestions while typing

`.suggest(&triggers)` on a text area opens a list at the caret while a word starting with a trigger's mark is typed. Typing narrows it by fuzzy match, Up and Down move, Tab and Enter take the choice, and Escape closes it. While the list is open, Enter takes the choice and does not reach `on_submit`.

```rust
use tuity::view::controls::text_area;
use tuity::view::{App, Element};
use tuity::widgets::{Suggestion, Trigger};

struct Chat {
    draft: String,
    triggers: Vec<Trigger<'static>>,
    version: u64,
}

impl Chat {
    fn new(commands: &'static [Suggestion], files: &'static [Suggestion]) -> Self {
        Self {
            draft: String::new(),
            // A command only starts a message; a file may be named anywhere.
            triggers: vec![Trigger::new('/', commands).at_start(), Trigger::new('@', files)],
            version: 0,
        }
    }
}

impl App for Chat {
    fn view(&self) -> Element<'_, Self> {
        text_area(&self.draft, self.version)
            .suggest(&self.triggers)
            .on_change(|app: &mut Self, text| {
                app.draft = text;
                app.version += 1;
            })
            .into()
    }
}
```

On the low-level tier, a `Suggest` stands beside a `TextArea` or `TextField`: offer it each input first, call `update` with the editor's `value()` and `caret()` after each change, and draw it at the editor's `caret_cell()`.

## Inspecting the screen

While `App::is_inspecting` answers `true`, a panel over the app shows what the element under the pointer is, the ones it is in, and the size and place each got. It also shows what has the keyboard and how long frames take to draw. Turn it on with a key of your own:

```rust
use tuity::key::{Key, KeyCode};
use tuity::text::Line;
use tuity::ui::EventCx;
use tuity::view::{App, Element, text};

#[derive(Default)]
struct Notes {
    inspecting: bool,
}

impl App for Notes {
    fn view(&self) -> Element<'_, Self> {
        text(Line::raw("notes")).id("notes")
    }

    fn key(&mut self, key: Key, _cx: &mut EventCx<'_>) -> bool {
        let used = key.code == KeyCode::F(12);
        self.inspecting ^= used;
        used
    }

    fn is_inspecting(&self) -> bool {
        self.inspecting
    }
}
```

The panel follows the pointer when the options ask for `MouseMode::AllMotion`; otherwise it follows the last click or drag. Elements named with `.id` show their names, and the panel moves out of the pointer's way.

## When to stay on the low-level tier

The view tier rebuilds the tree on every input and every frame. On a 9-field form that costs about 6 µs to handle a key and 52 µs for a whole frame (see [the `view_form` benchmark](../benchmarks/README.md)). That is small next to a terminal's frame budget, but it is not free. Stay on the low-level tier when:

- the screen is one or two large widgets, such as a transcript and an editor, where routing by hand takes a few lines and the tree adds nothing;
- you need full control over the order widgets draw and register in;
- you need a widget the view tier has no control for, and would rather not write one;
- the app is already written against `Application`. Both tiers share widgets, focus, and the runtime, so nothing forces a move.

Both tiers can live in one program: a `ViewApp` is an `Application`, and a low-level app can keep its own `Store` and draw a tree into one area of its frame.

[`App`]: https://docs.rs/tuity/latest/tuity/view/trait.App.html
[`App::key`]: https://docs.rs/tuity/latest/tuity/view/trait.App.html#method.key
[`App::should_quit`]: https://docs.rs/tuity/latest/tuity/view/trait.App.html#method.should_quit
[`Control`]: https://docs.rs/tuity/latest/tuity/view/trait.Control.html
[`Update`]: https://docs.rs/tuity/latest/tuity/view/type.Update.html
[`run_app`]: https://docs.rs/tuity/latest/tuity/view/fn.run_app.html
