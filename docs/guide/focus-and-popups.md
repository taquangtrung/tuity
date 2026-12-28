# Focus and popups

The [`FocusTree`] decides which widget has the keyboard and where each input goes. It is rebuilt every frame from the rects widgets register while drawing, so it never routes input to a widget that is no longer on screen.

## Registering and routing

A widget registers its rect while it draws, through `frame.focus()`. The stock widgets register themselves; a custom widget calls `frame.focus().register(id, area)`.

The tree routes input by these rules:

- **Tab order** is registration order. Tab and Shift+Tab move through it and wrap around.
- **Keys and pastes** go to the focused widget first, then bubble up through each container it was registered inside. `enter` and `leave` mark a container.
- **Pointer input** goes to the topmost rect under the pointer. A rect registered inside `frame.overlay` is above every base rect; within a layer, the one registered last is on top.
- **A press** focuses the widget under it. The exception is a press on the empty part of a container that already holds the focus: the focus stays where it is.
- **A drag** stays with the widget that took the press until the release, even if the pointer leaves it. If the release is lost, the next press or the widget leaving the screen ends the drag.
- **A focused id that is not registered** in a frame loses the focus.

The app offers an input along the route with [`EventCx::dispatch`], answering for each widget id whether that widget used it:

```rust
use tuity::input::Input;
use tuity::ui::{EventCx, Response, Widget, WidgetId};
use tuity::widgets::TextField;

const FIRST: WidgetId = WidgetId::new("first");
const LAST: WidgetId = WidgetId::new("last");

struct Names {
    first: TextField,
    last: TextField,
}

impl Names {
    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
        let (first, last) = (&mut self.first, &mut self.last);
        let used = cx.dispatch(input, |id, input, cx| match id {
            FIRST => !first.handle(input, cx).is_ignored(),
            LAST => !last.handle(input, cx).is_ignored(),
            _ => false,
        });
        if used {
            cx.request_redraw();
        }
    }
}
```

Before drawing a widget, call `frame.focus().sync(&mut widget)` so it knows whether it has the keyboard. A text field, for example, shows its caret only when it does.

## Popups

A [`Popup`] is a box drawn on the overlay layer, above everything on the base layer, even what is drawn after it. It blanks its whole area first, so nothing underneath shows through, and moves as little as needed to stay on screen.

```rust
use tuity::geometry::Size;
use tuity::style::{Role, Theme};
use tuity::ui::{Frame, Widget, WidgetId};
use tuity::widgets::{Block, Borders, Placement, Popup};

const DIALOG: WidgetId = WidgetId::new("dialog");

fn draw_dialog(popup: &mut Popup, frame: &mut Frame<'_>, theme: &Theme) {
    popup.show(frame, theme, |frame, rect| {
        let inner = Block::new(DIALOG, Borders::ALL).draw(frame, rect, theme);
        frame.draw_str(inner, "Saved.", theme.style(Role::Text));
    });
}

let popup = Popup::new(DIALOG, Placement::Centered, Size::new(20, 3));
assert_eq!(popup.id(), DIALOG);
```

`Placement::Below(point)` and `Placement::Above(point)` open next to an anchor, and flip to the other side when only that side fits.

## Traps and popovers

A trap keeps Tab inside a dialog:

- `cx.focus().open_trap(id)` opens a trap. Tab then cycles only through the widgets registered inside the popup.
- `cx.focus().open_popover(id)` opens a popover: a trap that a press outside it dismisses. Collect dismissed popovers with `take_dismissed()` and close them.
- `cx.focus().close_trap(id)` closes the trap and gives the focus back to the widget that had it.

`examples/context_menu.rs` shows the whole cycle: it opens a popover on a click, dispatches input to the menu, and closes it on a choice, on Escape, or on a click outside. On the view tier, put `context_menu` in the tree while the menu is open and it does all of this itself; `App::button` hears the right click that opens it, as in `examples/files.rs`.

[`FocusTree`]: https://docs.rs/tuity/latest/tuity/ui/struct.FocusTree.html
[`EventCx::dispatch`]: https://docs.rs/tuity/latest/tuity/ui/struct.EventCx.html#method.dispatch
[`Popup`]: https://docs.rs/tuity/latest/tuity/widgets/struct.Popup.html
