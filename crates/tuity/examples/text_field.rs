//! A [`TextField`] for a name, which Enter greets; Escape or `C-c` quits.
//! Run with `cargo run --example text_field`.

use tuity::backend::TerminalError;
use tuity::input::Input;
use tuity::key::{Key, KeyCode, Mods};
use tuity::runtime::{RunOptions, run};
use tuity::style::{Role, Theme};
use tuity::ui::{Application, EventCx, Frame, Response, Widget, WidgetId};
use tuity::widgets::{TextField, TextResponse};

// ========================================================================
// Constants
// ========================================================================

/// The field's id.
const NAME: WidgetId = WidgetId::new("name");

/// The label left of the field.
const LABEL: &str = "name:";

/// The cells the label takes.
const LABEL_CELLS: u16 = 6;

/// The rows the field takes, above the greeting.
const FIELD_ROWS: u16 = 1;

// ========================================================================
// Data Structures
// ========================================================================

/// A name field and the greeting Enter leads to.
struct App {
    /// The field.
    field: TextField,
    /// What Enter last said.
    greeting: String,
}

// ========================================================================
// App Implementations
// ========================================================================

impl Application for App {
    type Message = ();

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
        let mut response = None;
        let field = &mut self.field;
        let used = cx.dispatch(input, |id, input, cx| {
            id == NAME && field.handle(input, cx).keep(&mut response)
        });
        if response == Some(TextResponse::Submitted) {
            self.greeting = format!("Hello, {}!", self.field.value());
        }
        cx.request_redraw();
        let quit = [
            Key::new(KeyCode::Escape, Mods::NONE),
            Key::new(KeyCode::Char('c'), Mods::CTRL),
        ];
        if !used && matches!(input, Input::Key(key) if quit.contains(key)) {
            cx.quit();
        }
    }

    fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}

    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        if frame.focus().focused().is_none() {
            frame.focus().focus(NAME);
        }
        let (row, greeting) = frame.area().split_top(FIELD_ROWS);
        let (label, field) = row.split_left(LABEL_CELLS);
        frame.draw_str(label, LABEL, theme.style(Role::Dim));
        frame.focus().sync(&mut self.field);
        self.field.draw(frame, field, theme);
        frame.draw_str(greeting, &self.greeting, theme.style(Role::Accent));
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Runs the example until it quits.
fn main() -> Result<(), TerminalError> {
    let field = TextField::new(NAME);
    let greeting = String::new();
    run(RunOptions::default(), |_waker| App { field, greeting })?;
    Ok(())
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use tuity::geometry::{Point, Size};
    use tuity::testing::TestWindow;

    use super::*;

    const SIZE: Size = Size::new(20, 2);
    const TYPED: &str = "Ada";
    const TYPED_CELLS: u16 = 3;

    #[test]
    fn test_typing_fills_the_field_and_enter_greets_the_name() {
        let (field, greeting) = (TextField::new(NAME), String::new());
        let mut window = TestWindow::new(App { field, greeting }, SIZE);
        window.type_text(TYPED);
        assert_eq!(window.find(TYPED), Some(Point::new(LABEL_CELLS, 0)));
        let caret = window.cursor().map(|cursor| cursor.position);
        assert_eq!(caret, Some(Point::new(LABEL_CELLS + TYPED_CELLS, 0)));
        window.key("<cr>");
        assert_eq!(window.rows()[1], "Hello, Ada!");
        window.key("<esc>");
        assert!(window.should_quit());
    }
}
