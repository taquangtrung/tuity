# Testing

The `testing` feature adds three tools, none of which needs a terminal, so tests run anywhere `cargo test` does:

- [`TestWindow`] runs a low-level `Application`.
- [`TreeWindow`] runs a view-tier `App`.
- [`draw_widget`] draws one widget alone.

```sh
cargo add --dev tuity --features testing
```

## Testing an app

[`TestWindow`] runs an app on an in-memory screen, with a clock that moves only when the test says so. After each input it draws every frame the input asked for, so the screen is current when the test reads it.

```rust
use tuity::backend::Input;
use tuity::geometry::{Point, Size};
use tuity::key::{Key, KeyCode};
use tuity::style::{Role, Theme};
use tuity::testing::TestWindow;
use tuity::ui::{Application, EventCx, Frame};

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

| Drive                                      | Read back                                  |
|--------------------------------------------|--------------------------------------------|
| `key("C-x C-s")`, in emacs or vim notation | `rows()`, the text of each row             |
| `type_text`, `paste`                       | `cell(point)`, symbol and style            |
| `click`, `drag`, `wheel`                   | `find(text)`, where text first appears     |
| `resize`, `send(message)`                  | `cursor()`, `frames_drawn()`               |
| `advance(duration)`, to run wake-ups       | `effects()`, the copies and titles written |

`frames_drawn` makes idle behaviour testable: an input that changes nothing should draw no frame.

`TestWindow::inline` runs the app in an inline viewport. Then `frame()` is the live region, `committed_rows()` counts the rows sent to scrollback, and `take_output()` returns every byte written, scrollback included.

## Testing a view app

[`TreeWindow`] runs a view app on an in-memory screen and finds controls by the text they show:

```rust
use tuity::geometry::Size;
use tuity::testing::TreeWindow;
use tuity::view::controls::checkbox;
use tuity::view::{App, Element};

#[derive(Default)]
struct Flags {
    wrap: bool,
}

impl App for Flags {
    fn view(&self) -> Element<'_, Self> {
        checkbox("Wrap", self.wrap)
            .on_change(|app: &mut Self, wrap| app.wrap = wrap)
            .into()
    }
}

let mut window = TreeWindow::new(Flags::default(), Size::new(20, 1));
window.click_on("Wrap");
assert!(window.app().wrap);
assert_eq!(window.rows()[0], "[x] Wrap");
```

`click_on` clicks the first place, reading top to bottom, where the text appears over a control. A heading or border title that repeats a button's label is skipped. If no control shows the text, it clicks the first place the text appears. `locate` and `find` return the first place the text appears, over a control or not.

## Testing one widget

[`draw_widget`] draws one widget alone into a buffer, for unit tests of how a widget draws:

```rust
use tuity::geometry::Size;
use tuity::style::Theme;
use tuity::testing::draw_widget;
use tuity::text::Text;
use tuity::ui::WidgetId;
use tuity::widgets::Paragraph;

let mut paragraph = Paragraph::new(WidgetId::new("p"), Text::raw("wrapped at eight"));
let buffer = draw_widget(&mut paragraph, Size::new(8, 2), &Theme::dark());
assert_eq!(buffer.row_text(0).trim_end(), "wrapped");
assert_eq!(buffer.row_text(1).trim_end(), "at eight");
```

Every example in `crates/tuity/examples` ends with a test; they are the fullest reference.

[`TestWindow`]: https://docs.rs/tuity/latest/tuity/testing/struct.TestWindow.html
[`TreeWindow`]: https://docs.rs/tuity/latest/tuity/testing/struct.TreeWindow.html
[`draw_widget`]: https://docs.rs/tuity/latest/tuity/testing/fn.draw_widget.html
