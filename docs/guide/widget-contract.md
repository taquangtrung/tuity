# The widget contract

Every Tuity widget implements one trait, [`Widget`], so an app drives a transcript, a picker, and a text field the same way. The app owns its widgets; Tuity keeps no tree of them.

## The trait

```rust,ignore
pub trait Widget {
    type Response: Response;
    type Output;

    fn id(&self) -> WidgetId;
    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) -> Self::Response;
    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, theme: &Theme) -> Self::Output;
    fn measure(&self, width: u16, theme: &Theme) -> usize;

    // With defaults:
    fn set_focused(&mut self, focused: bool) {}
    fn is_focused(&self) -> bool { false }
    fn about_to_wait(&mut self, cx: &mut EventCx<'_>) -> Option<Instant> { None }
}
```

- **`id`** returns a stable [`WidgetId`], made from a name with `WidgetId::new("editor")`. The focus tree uses it to find the widget.
- **`handle`** reacts to one input and returns a response type specific to the widget. Every response can say whether the widget used the input, through [`Response::is_ignored`], so a dispatcher knows when to stop.
- **`draw`** paints into an area of the frame. Most widgets return `()`; a [`Block`] returns its inner area.
- **`measure`** returns how many rows the widget wants at a given width, for layouts that size to content.
- **`about_to_wait`** returns when the widget next needs a frame without any input, for a blinking caret or a spinner. Widgets never read the clock themselves.

## Controlled widgets

The app owns the values. A widget keeps only view state: the caret, the scroll position, the highlighted row. A text field reports that its text changed, and the app reads the value and decides what to do with it.

```rust
use tuity::input::Input;
use tuity::ui::{EventCx, Widget, WidgetId};
use tuity::widgets::{TextField, TextResponse};

const NAME: WidgetId = WidgetId::new("name");

struct Form {
    name: TextField,
    submitted: Option<String>,
}

impl Form {
    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
        match self.name.handle(input, cx) {
            TextResponse::Submitted => self.submitted = Some(self.name.value().to_owned()),
            TextResponse::Changed | TextResponse::Moved => {}
            _ => return,
        }
        cx.request_redraw();
    }
}

let form = Form { name: TextField::new(NAME), submitted: None };
assert!(form.submitted.is_none());
```

## Lending data

A widget that shows the app's data, like a transcript of messages, does not copy it. The app lends the data for one call, and the loan is itself a widget:

```rust
use tuity::geometry::Rect;
use tuity::input::Input;
use tuity::style::Theme;
use tuity::ui::{EventCx, Frame, Widget};
use tuity::widgets::{Transcript, TranscriptResponse, TranscriptSource};

fn draw(transcript: &mut Transcript, messages: &impl TranscriptSource, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
    transcript.lend(messages).draw(frame, area, theme);
}

fn handle(transcript: &mut Transcript, messages: &impl TranscriptSource, input: &Input, cx: &mut EventCx<'_>) -> TranscriptResponse {
    transcript.lend(messages).handle(input, cx)
}
```

[`Lent`] holds the widget and the reference. The loan lasts one call, so the app is free to change its data between frames. The widget notices what changed through the versions the data reports (see [the transcript](transcript.md)).

## Routing input

An app can route input by hand, as the counter in [getting started](getting-started.md) does. Or it can use the focus tree: widgets register their rects while drawing, and [`EventCx::dispatch`] offers each input along the route the tree computes. See [focus and popups](focus-and-popups.md).

## Effects

A handler never writes to the terminal. To copy to the clipboard, send a notification, set the title, or change the cursor shape, it queues an [`Effect`] with `cx.push(effect)`. The runtime writes it after the next frame. An async app that owns its [`Driver`] can also queue one between turns with `driver.push(effect)`.

## Lending the terminal to another program

An external editor or a shell needs the terminal to itself. A handler asks for that with `cx.suspend(work)`. After the input, the loop stops reading keys, puts the terminal back as the shell had it, and runs `work`. When `work` returns, the app is drawn again in full, at the terminal's new size if it changed. Report the outcome with a message through the `Waker` that `run` hands the app:

```rust
use std::path::PathBuf;
use std::process::Command;

use tuity::runtime::Waker;
use tuity::ui::EventCx;

/// Opens `path` in an editor, and tells the app whether that went well.
fn edit(path: PathBuf, waker: Waker<bool>, cx: &mut EventCx<'_>) {
    cx.suspend(move || {
        let status = Command::new("vi").arg(path).status();
        let _ = waker.send(status.is_ok_and(|status| status.success()));
    });
}
```

- **Ctrl+Z** reaches the app as a key. On Unix, bind it to `cx.suspend` with [`stop_process`], and the shell's `fg` brings the app back. `examples/suspend.rs` does both.
- **An async app** run by `run_async` needs nothing more, though the work blocks the thread while it runs. One that owns its [`Driver`] checks `driver.wants_suspend()` after each turn. When it is true, the app drops its input stream, calls `driver.suspend(&mut session)`, and opens a new stream. It has no `Waker`, so the work reports through a channel of the app's own, such as `std::sync::mpsc`. The work is over when `suspend` returns, so `try_recv` then has the outcome.
- **A test window** never runs the work by itself, since it may start a real editor. `wants_suspend()` says that the app asked, and `run_suspended()` runs it.

## Selecting text off the screen

With the mouse reported, a terminal leaves plain drags to the app. [`ScreenSelection`] selects the cells a drag covers, for text whose widget has no selection of its own: a drag by cell, a double click by word, a triple click by row. Offer it the input nothing else used, except during its own drag, when it goes first. Draw it last:

```rust
use tuity::input::Input;
use tuity::style::Theme;
use tuity::ui::{Effect, EventCx, Frame, Widget};
use tuity::widgets::{ScreenSelection, ScreenSelectionResponse};

fn handle(selection: &mut ScreenSelection, input: &Input, cx: &mut EventCx<'_>) {
    if !selection.is_selecting() {
        // Offer the input to the other widgets here, and return if one used it.
    }
    if let ScreenSelectionResponse::Selected(text) = selection.handle(input, cx) {
        cx.push(Effect::Copy(text));
    }
}

fn draw(selection: &mut ScreenSelection, frame: &mut Frame<'_>, theme: &Theme) {
    let area = frame.area();
    selection.draw(frame, area, theme);
}
```

A word is letters, digits, and underscores. For a double click to take a whole path or URL, make the selection with `.words(WordRule::NonBlank)`.

A release after a drag over blanks answers `ScreenSelectionResponse::Empty`, so an app does not take it for a click. `cells()` returns the first and last cell selected, for an app that maps them to its own text, as to cut from an input.

It holds places on the screen, not text, so call `clear` when what is under it changes. The wheel and a resize clear it already.

## Keymaps

A stock widget looks up each [`Key`] in a [`Keymap`], which binds it to an action. Each widget family has its own action type:

| Action             | Widgets                                                  |
|--------------------|----------------------------------------------------------|
| [`EditAction`]     | `TextField`, `TextArea`                                  |
| [`ListAction`]     | `List`, `Table`, `Picker`, `Select`, `ContextMenu`       |
| [`ScrollAction`]   | `Transcript`                                             |
| [`ActivateAction`] | `Button`, `Checkbox`, a closed `Select`                  |

A widget given no keymap uses its `default_keymap()`, which is shared rather than copied. Each widget's docs list its default keys.

### Changing the keys

Copy the defaults, change the copy, and give it to the widget (or its view control) in an `Arc`, which many widgets can share:

```rust
use std::sync::Arc;

use tuity::key::{Keymap, parse_key};
use tuity::ui::WidgetId;
use tuity::widgets::{EditAction, TextField};

let mut keys: Keymap<EditAction> = TextField::default_keymap();
keys.unbind_notation("C-k")?; // left unused, for an app command
keys.rebind_notation("M-k", EditAction::KillToEnd)?; // moved off every other key
keys.bind_notation("C-a", EditAction::SelectAll)?; // replaces "move to the start"
assert_eq!(keys.action(parse_key("C-k")?), None);
assert!(keys.bind_notation("C-", EditAction::Undo).is_err());

let field = TextField::new(WidgetId::new("name")).keymap(Arc::new(keys));
# drop(field);
# Ok::<(), tuity::key::NotationError>(())
```

How bindings behave:

- A key bound to nothing is ignored by the widget, so the app or the next widget on the route gets it.
- The exception is an editor, which types a plain character that is not bound. Binding the character runs the action instead.
- Some actions have no default key, such as `SelectAll`, `TransposeChars`, `UppercaseWord`, `SetMark`, and `CopyRegion` in an editor, or `Copy` in a transcript. They work once you bind them.

### Key sequences

A binding can be a sequence of keys, written with spaces: `g g`, `C-x C-s`. The default keymaps bind single keys only.

When a key starts a bound sequence, the widget waits for the next key and reports the first one as used, so the app does not act on it. Then:

- If the next key completes the sequence, its action runs.
- If it does not, the waiting keys are dropped (an editor types their characters, in order) and the new key is handled on its own.
- Escape cancels the sequence, unless the sequence binds it.

A key is either a binding of its own or the start of sequences, never both, so nothing waits on a timer. Binding `g g` unbinds `g`, and binding `g` unbinds every sequence that starts with it.

```rust
use std::sync::Arc;

use tuity::key::{Keymap, PendingKeys, Resolution, parse_key};
use tuity::ui::WidgetId;
use tuity::widgets::{List, ListAction};

let mut keys: Keymap<ListAction> = List::default_keymap();
keys.bind_notation("g g", ListAction::Home)?;
keys.bind_notation("G", ListAction::End)?;

let mut pending = PendingKeys::new();
let g = parse_key("g")?;
assert_eq!(pending.press(&keys, g).resolution, Resolution::Pending);
assert_eq!(pending.press(&keys, g).resolution, Resolution::Matched(ListAction::Home));

let list = List::new(WidgetId::new("files")).keymap(Arc::new(keys));
# drop(list);
# Ok::<(), tuity::key::NotationError>(())
```

Handing a widget a keymap with the same bindings again keeps a waiting key, so a view may build its keymap on every rebuild. Keeping one `Arc` on the app is cheaper: the widget then compares pointers instead of bindings.

## Text editors

`TextField` and `TextArea` are form fields: one line or a few, with readline and Emacs editing keys, undo, and selection. Their keys can be rebound, but they stay small on purpose. For a full editor with modes, search, syntax highlighting, and multiple cursors, use [Cherry](https://crates.io/crates/cherry) through `cherry-tuity`. Its `EditorView` is a Tuity widget over a Cherry editor the app owns and lends, the same way a transcript is lent its blocks.

[`Widget`]: https://docs.rs/tuity/latest/tuity/ui/trait.Widget.html
[`WidgetId`]: https://docs.rs/tuity/latest/tuity/ui/struct.WidgetId.html
[`Response::is_ignored`]: https://docs.rs/tuity/latest/tuity/ui/trait.Response.html#tymethod.is_ignored
[`Block`]: https://docs.rs/tuity/latest/tuity/widgets/struct.Block.html
[`Lent`]: https://docs.rs/tuity/latest/tuity/ui/struct.Lent.html
[`EventCx::dispatch`]: https://docs.rs/tuity/latest/tuity/ui/struct.EventCx.html#method.dispatch
[`Driver`]: https://docs.rs/tuity/latest/tuity/runtime/struct.Driver.html
[`stop_process`]: https://docs.rs/tuity/latest/tuity/backend/fn.stop_process.html
[`Effect`]: https://docs.rs/tuity/latest/tuity/ui/enum.Effect.html
[`ScreenSelection`]: https://docs.rs/tuity/latest/tuity/widgets/struct.ScreenSelection.html
[`Keymap`]: https://docs.rs/tuity/latest/tuity/key/struct.Keymap.html
[`Key`]: https://docs.rs/tuity/latest/tuity/key/struct.Key.html
[`EditAction`]: https://docs.rs/tuity/latest/tuity/widgets/enum.EditAction.html
[`ListAction`]: https://docs.rs/tuity/latest/tuity/widgets/enum.ListAction.html
[`ScrollAction`]: https://docs.rs/tuity/latest/tuity/widgets/enum.ScrollAction.html
[`ActivateAction`]: https://docs.rs/tuity/latest/tuity/widgets/enum.ActivateAction.html
