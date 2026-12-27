//! A [`TextArea`] that grows a row per line up to its limit, then scrolls,
//! with a count of its lines and characters below it: Enter starts a new
//! line, Escape or `C-c` quits. Run with `cargo run --example text_area`.

use tuity::backend::TerminalError;
use tuity::input::Input;
use tuity::key::{KeyCode, Mods};
use tuity::runtime::{RunOptions, run};
use tuity::style::{Role, Theme};
use tuity::ui::{Application, EventCx, Frame, Response, Widget, WidgetId};
use tuity::widgets::TextArea;

// ========================================================================
// Constants
// ========================================================================

/// The editor's id.
const EDITOR: WidgetId = WidgetId::new("editor");

/// The most rows the editor grows to.
const MAX_ROWS: u16 = 5;

/// What ends a line of the value.
const LINE_FEED: char = '\n';

// ========================================================================
// Data Structures
// ========================================================================

/// An editor and a count of what is in it.
struct App {
    /// The editor.
    editor: TextArea,
}

// ========================================================================
// App Implementations
// ========================================================================

impl Application for App {
    type Message = ();

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
        let editor = &mut self.editor;
        let used = cx.dispatch(input, |id, input, cx| {
            id == EDITOR && !editor.handle(input, cx).is_ignored()
        });
        cx.request_redraw();
        let Input::Key(key) = input else {
            return;
        };
        let quit = matches!(
            (key.code, key.mods),
            (KeyCode::Escape, Mods::NONE) | (KeyCode::Char('c'), Mods::CTRL)
        );
        if quit && !used {
            cx.quit();
        }
    }

    fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}

    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        let area = frame.area();
        if frame.focus().focused().is_none() {
            frame.focus().focus(EDITOR);
        }
        let rows = self.editor.measure(area.width, theme);
        let (editor_area, rest) = area.split_top(u16::try_from(rows).unwrap_or(MAX_ROWS));
        frame.focus().sync(&mut self.editor);
        self.editor.draw(frame, editor_area, theme);
        let value = self.editor.value();
        let lines = value.split(LINE_FEED).count();
        let count = format!("{lines} lines, {} chars", value.chars().count());
        frame.draw_str(rest, &count, theme.style(Role::Dim));
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Runs the example until it quits.
fn main() -> Result<(), TerminalError> {
    let editor = TextArea::new(EDITOR).max_rows(MAX_ROWS);
    run(RunOptions::default(), |_waker| App { editor })?;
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

    const SIZE: Size = Size::new(20, 6);

    #[test]
    fn test_enter_grows_the_editor_a_row_and_the_caret_follows() {
        let editor = TextArea::new(EDITOR).max_rows(MAX_ROWS);
        let mut window = TestWindow::new(App { editor }, SIZE);
        window.type_text("ab").key("<cr>").type_text("cd");
        assert_eq!(window.rows()[..3], ["ab", "cd", "2 lines, 5 chars"]);
        let caret = window.cursor().map(|cursor| cursor.position);
        assert_eq!(caret, Some(Point::new(2, 1)));
    }
}
