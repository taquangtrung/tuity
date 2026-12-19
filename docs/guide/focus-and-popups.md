# Focus and popups

The [`FocusTree`] decides which widget has the keyboard and where each input goes. It is rebuilt every frame from the rects widgets register while drawing, so it never routes input to a widget that is no longer on screen.

## Registering and routing

A widget registers its rect while it draws, through `frame.focus()`. The widgets that ship with tuirs register themselves; a custom widget calls `frame.focus().register(id, area)`.

The routing rules:

- **Tab order** is registration order. Tab and Shift+Tab move through it and wrap.
- **Keys and pastes** go to the focused widget, then bubble to each container it was registered inside (`enter` and `leave` mark a container).
- **Pointer input** goes to the topmost rect under the pointer, and a press there focuses it. A widget that takes a press keeps the pointer until the release, so a drag that leaves it still reaches it.
- **A focused id that is not registered** in a frame loses focus.

The app offers an input along the route with [`EventCx::dispatch`], answering for each widget id whether that widget used it:

```rust
use tuirs::app::{EventCx, Response, Widget, WidgetId};
use tuirs::backend::Input;
use tuirs::widgets::TextField;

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

Before drawing a widget, call `frame.focus().sync(&mut widget)` so it knows whether it has the keyboard (a text field shows its caret only then).

## Popups

A [`Popup`] is a box drawn on the overlay layer, above everything the base layer draws, even what draws after it. It blanks its whole area first, so nothing under it shows through, and it is moved as little as needed to stay on screen.

```rust
use tuirs::app::{Frame, Role, Theme, Widget, WidgetId};
use tuirs::core::geometry::Size;
use tuirs::widgets::{Block, Borders, Placement, Popup};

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

`Placement::Below(point)` and `Placement::Above(point)` open next to an anchor and flip to the other side when only that side fits.

## Traps and popovers

Opening a trap keeps Tab inside a dialog:

- `cx.focus().open_trap(id)` opens a dialog trap; Tab cycles only through the widgets registered inside the popup.
- `cx.focus().open_popover(id)` opens a popover: a trap that a press outside dismisses. Collect dismissed popovers with `take_dismissed()` and close them.
- `cx.focus().close_trap(id)` closes the trap and restores the focus it took.

`examples/context_menu.rs` shows the whole cycle: open a popover on a click, dispatch input to the menu, and close it on a choice, on Escape, or on a click outside.

[`FocusTree`]: https://docs.rs/tuirs/latest/tuirs/app/struct.FocusTree.html
[`EventCx::dispatch`]: https://docs.rs/tuirs/latest/tuirs/app/struct.EventCx.html#method.dispatch
[`Popup`]: https://docs.rs/tuirs/latest/tuirs/widgets/struct.Popup.html
