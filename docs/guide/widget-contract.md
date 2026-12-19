# The widget contract

Every tuirs widget keeps one contract, the [`Widget`] trait, so an app drives a transcript, a picker, and a text field the same way. The app owns its widgets; tuirs keeps no tree of them.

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

- **`id`** is a stable [`WidgetId`], made from a name with `WidgetId::new("editor")`. It is the widget's focus stop.
- **`handle`** reacts to one input and answers with a response typed for that widget. Every response says whether the widget used the input through [`Response::is_ignored`], so a dispatcher knows when to stop offering it.
- **`draw`** paints into an area of the frame. Its output is `()` for most widgets; a [`Block`] returns its inner area.
- **`measure`** says how many rows the widget wants at a width, for layouts that size to content.
- **`about_to_wait`** says when the widget next needs a frame with no input, such as a caret blink or a spinner. Widgets never read the clock themselves.

## Controlled widgets

Widgets are fully controlled: the app owns the values, and a widget keeps only view state such as the caret, the scroll position, or which list row is highlighted. A text field reports a change; the app reads the value and decides what to do with it.

```rust
use tuirs::app::{EventCx, Widget, WidgetId};
use tuirs::backend::Input;
use tuirs::widgets::{TextField, TextResponse};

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

A widget that shows data the app owns, like a transcript of messages, does not copy it. The app lends the data for one call, and the loan is itself a widget:

```rust
use tuirs::app::{EventCx, Frame, Theme, Widget};
use tuirs::backend::Input;
use tuirs::core::geometry::Rect;
use tuirs::widgets::{Transcript, TranscriptResponse, TranscriptSource};

fn draw(transcript: &mut Transcript, messages: &impl TranscriptSource, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
    transcript.lend(messages).draw(frame, area, theme);
}

fn handle(transcript: &mut Transcript, messages: &impl TranscriptSource, input: &Input, cx: &mut EventCx<'_>) -> TranscriptResponse {
    transcript.lend(messages).handle(input, cx)
}
```

[`Lent`] holds the widget and the reference. Because the loan lasts one call, the app is free to change its data between frames, and the widget notices what changed through the versions the data reports (see [the transcript](transcript.md)).

## Routing input

An app can route input by hand, as the counter in [getting started](getting-started.md) does, or through the focus tree: widgets register their rects while drawing, and [`EventCx::dispatch`] offers each input along the route the tree computes. See [focus and popups](focus-and-popups.md).

## Effects

A handler never writes to the terminal. It queues an [`Effect`] (copy to the clipboard, notify, set the title, change the cursor shape) with `cx.push(effect)`, and the runtime writes it after the next frame.

[`Widget`]: https://docs.rs/tuirs/latest/tuirs/app/trait.Widget.html
[`WidgetId`]: https://docs.rs/tuirs/latest/tuirs/app/struct.WidgetId.html
[`Response::is_ignored`]: https://docs.rs/tuirs/latest/tuirs/app/trait.Response.html#tymethod.is_ignored
[`Block`]: https://docs.rs/tuirs/latest/tuirs/widgets/struct.Block.html
[`Lent`]: https://docs.rs/tuirs/latest/tuirs/app/struct.Lent.html
[`EventCx::dispatch`]: https://docs.rs/tuirs/latest/tuirs/app/struct.EventCx.html#method.dispatch
[`Effect`]: https://docs.rs/tuirs/latest/tuirs/app/enum.Effect.html
