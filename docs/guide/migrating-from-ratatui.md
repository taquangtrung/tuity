# Migrating from ratatui

ratatui is an immediate-mode library: each frame the app builds widgets from scratch and renders them into a buffer, and the library diffs that buffer against the last. tuirs keeps the buffer diff but drops the rebuild. Widgets live in the app across frames, keep their view state, and cache their text layout, so a frame does work in proportion to what changed and what is visible.

The move is mostly mechanical. The two places that need thought are the event loop, which tuirs owns, and long lists, which become a [`Transcript`] over a source.

## Type map

| ratatui | tuirs | Notes |
|---------|-------|-------|
| `Terminal::draw` | `Application::draw(&mut self, frame, theme)` | Called by the runtime only when the app asked for a frame |
| Your `loop { event::read() ... }` | `Application::handle` and `update`, driven by `run` or `Driver` | `Driver` is a plain struct an async app turns from its own `select!` |
| `Frame` | `Frame` | Adds an overlay layer, the focus tree, and the frame's time |
| `Buffer` | `CellBuffer` | Wide characters take two cells with a continuation mark |
| `Rect` | `Rect` | Splits with `split_top`, `split_bottom`, `split_left`, `split_right`, `inset` |
| `Layout::default().constraints(...)` | `Rect` splits | No constraint solver |
| `Style`, `Color`, `Modifier` | `Style`, `Color`, `Attributes` | `Style::patch` keeps the base's unset fields, like ratatui's `patch` |
| `Span`, `Line`, `Text` | `Span`, `Line`, `Text` | Owned (`Cow<'static, str>`), no lifetime parameter |
| `Paragraph` | `Paragraph` | Built once and kept; change it with `set_text` |
| `Paragraph` with `scroll` over a long text | `Transcript` over a `TranscriptSource` | Cached per block, virtualized |
| `List`, `ListState` | `Picker` over a `PickerSource` | Fuzzy filtering built in |
| `Block` | `Block` | `draw` returns the inner area |
| `Clear` then render a popup | `Popup::show` | Overlay layer, clears its area, traps focus |
| `TestBackend` | `TestWindow` (feature `testing`) | Sends keys by notation, advances a fake clock, counts frames |
| `crossterm::event::KeyEvent` | `Key`, `KeyCode`, `Mods` | No crossterm type in the public API |
| `execute!(stdout, EnterAlternateScreen, ...)` | `TerminalSession`, or `run` | Restores on drop and on panic |

## Drawing: from rebuild to keep

In ratatui, a paragraph is built inside the draw closure every frame:

```rust,ignore
terminal.draw(|f| {
    let paragraph = Paragraph::new(text.clone()).wrap(Wrap { trim: false });
    f.render_widget(paragraph, f.area());
})?;
```

In tuirs, the paragraph is a field of the app, built once, and drawn each frame:

```rust
use tuirs::app::{Application, EventCx, Frame, Theme, Widget, WidgetId};
use tuirs::backend::Input;
use tuirs::core::text::Text;
use tuirs::widgets::Paragraph;

struct App {
    paragraph: Paragraph,
}

impl Application for App {
    type Message = String;

    fn handle(&mut self, _input: &Input, _cx: &mut EventCx<'_>) {}

    fn update(&mut self, text: String, cx: &mut EventCx<'_>) {
        self.paragraph.set_text(Text::raw(text));
        cx.request_redraw();
    }

    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        let area = frame.area();
        self.paragraph.draw(frame, area, theme);
    }
}

let app = App { paragraph: Paragraph::new(WidgetId::new("body"), Text::raw("hello")) };
```

## Long lists: from re-wrap to cache

The expensive ratatui pattern is a transcript turned into one `Text` every frame, wrapped by `Paragraph`, and scrolled by line count. Its cost grows with the transcript's length. In tuirs:

1. Give each item a stable id and a version that the code bumps wherever it mutates the item.
2. Implement [`TranscriptSource`] over the items, reusing the code that turned one item into lines.
3. Draw with `transcript.lend(&items).draw(frame, area, theme)`.

Hand-written scroll arithmetic, "stick to bottom" flags, and line-count caches go away: the transcript owns scrolling, selection, and hit-testing. See [the transcript](transcript.md).

## Testing

Replace `TestBackend` assertions on a `Buffer` with [`TestWindow`]. A test that sent events to the app by hand and then called `terminal.draw` becomes:

```rust,ignore
let mut window = TestWindow::new(app, Size::new(80, 24));
window.key("C-x C-s");
assert_eq!(window.rows()[0], "saved");
```

See [testing](testing.md).

[`Transcript`]: https://docs.rs/tuirs/latest/tuirs/widgets/struct.Transcript.html
[`TranscriptSource`]: https://docs.rs/tuirs/latest/tuirs/widgets/trait.TranscriptSource.html
[`TestWindow`]: https://docs.rs/tuirs/latest/tuirs/testing/struct.TestWindow.html
