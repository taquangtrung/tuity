# Testing

The `testing` feature adds a headless window and a one-widget renderer. Neither needs a terminal, so tests run anywhere `cargo test` does.

```toml
[dev-dependencies]
tuirs = { version = "0.1", features = ["testing"] }
```

## TestWindow

[`TestWindow`] runs an app on an in-memory screen with a clock that moves only when the test says so. Every input is followed by every frame it asked for, so the screen is current when the test reads it.

```rust
use tuirs::app::{Application, EventCx, Frame, Role, Theme};
use tuirs::backend::Input;
use tuirs::core::geometry::{Point, Size};
use tuirs::core::key::{Key, KeyCode};
use tuirs::testing::TestWindow;

#[derive(Default)]
struct Echo {
    typed: String,
}

impl Application for Echo {
    type Message = String;

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
        if let Input::Key(Key { code: KeyCode::Char(c), .. }) = input {
            self.typed.push(*c);
            cx.request_redraw();
        }
    }

    fn update(&mut self, message: String, cx: &mut EventCx<'_>) {
        self.typed = message;
        cx.request_redraw();
    }

    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        frame.draw_str(frame.area(), &self.typed, theme.style(Role::Text));
    }
}

let mut window = TestWindow::new(Echo::default(), Size::new(20, 2));
window.type_text("hi");
assert_eq!(window.rows(), ["hi", ""]);
window.send("from a thread".into());
assert_eq!(window.find("thread"), Some(Point::new(7, 0)));
assert_eq!(window.frames_drawn(), 4, "the first frame, two keys, one message");
```

What a test can do:

| Drive | Read back |
|-------|-----------|
| `key("C-x C-s")`, in emacs or vim notation | `rows()`, the text of each row |
| `type_text`, `paste` | `cell(point)`, symbol and style |
| `click`, `drag`, `wheel` | `find(text)`, where text first appears |
| `resize`, `send(message)` | `cursor()`, `frames_drawn()` |
| `advance(duration)`, to run wake-ups | `effects()`, the copies and titles written |

`frames_drawn` makes idle behaviour testable: an input that changes nothing should draw no frame.

`TestWindow::inline` runs the app in an inline viewport. `frame()` is then the live region, `committed_rows()` counts what went to scrollback, and `take_output()` returns the bytes written, scrollback included.

## draw_widget

[`draw_widget`] draws one widget alone into a buffer, for unit tests of a widget's drawing:

```rust
use tuirs::app::{Theme, WidgetId};
use tuirs::core::geometry::Size;
use tuirs::core::text::Text;
use tuirs::testing::draw_widget;
use tuirs::widgets::Paragraph;

let mut paragraph = Paragraph::new(WidgetId::new("p"), Text::raw("wrapped at eight"));
let buffer = draw_widget(&mut paragraph, Size::new(8, 2), &Theme::dark());
assert_eq!(buffer.row_text(0).trim_end(), "wrapped");
assert_eq!(buffer.row_text(1).trim_end(), "at eight");
```

Every example in `crates/tuirs/examples` ends with a `TestWindow` test; they are the fullest reference.

[`TestWindow`]: https://docs.rs/tuirs/latest/tuirs/testing/struct.TestWindow.html
[`draw_widget`]: https://docs.rs/tuirs/latest/tuirs/testing/fn.draw_widget.html
