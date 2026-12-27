//! A multi-select [`List`] lent a thousand numbered rows as a
//! [`ListSource`]: Up and Down move, PageUp and PageDown page, Space or
//! Shift with the arrows selects, Enter or a double click opens, the wheel
//! scrolls, and Escape or `C-c` quits.
//! Run with `cargo run --example list`.

use tuity::backend::TerminalError;
use tuity::input::Input;
use tuity::key::{Key, KeyCode, Mods};
use tuity::runtime::{RunOptions, run};
use tuity::style::{Role, Theme};
use tuity::text::Line;
use tuity::ui::{Application, EventCx, Frame, Widget, WidgetId};
use tuity::widgets::{List, ListResponse, ListSource};

// ========================================================================
// Constants
// ========================================================================

/// The list's id.
const LIST: WidgetId = WidgetId::new("list");

/// The rows the list has; only those on screen are ever asked for.
const ROWS: usize = 1000;

/// The rows the status is shown in, under the list.
const STATUS_ROWS: u16 = 1;

// ========================================================================
// Data Structures
// ========================================================================

/// The list, the only widget, so it takes every input, and the row it
/// opened last.
struct App {
    /// The list.
    list: List,
    /// The row Enter last opened.
    opened: Option<usize>,
}

/// The numbered rows, lent to the list for each call.
struct Numbers;

// ========================================================================
// App Implementations
// ========================================================================

impl Application for App {
    type Message = ();

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
        let response = self.list.lend(&Numbers).handle(input, cx);
        if let ListResponse::Activated(row) = response {
            self.opened = Some(row);
        }
        let escape = Input::Key(Key::new(KeyCode::Escape, Mods::NONE));
        let ctrl_c = Input::Key(Key::new(KeyCode::Char('c'), Mods::CTRL));
        if *input == escape || *input == ctrl_c {
            cx.quit();
        }
        cx.request_redraw();
    }

    fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}

    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        let (rows, status) = frame.area().split_bottom(STATUS_ROWS);
        let mut list = self.list.lend(&Numbers);
        list.set_focused(true);
        list.draw(frame, rows, theme);
        let selected = self.list.state().selected().count();
        let opened = self.opened.map(|row| format!(", opened row {row}"));
        let text = format!("{selected} selected{}", opened.unwrap_or_default());
        frame.draw_str(status, &text, theme.style(Role::Accent));
    }
}

// ========================================================================
// Numbers Implementations
// ========================================================================

impl ListSource for Numbers {
    fn len(&self) -> usize {
        ROWS
    }

    fn line(&self, index: usize, _theme: &Theme) -> Line {
        Line::raw(format!("Row {index}"))
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Runs the example until it quits.
fn main() -> Result<(), TerminalError> {
    let list = List::new(LIST).multi_select(true);
    run(RunOptions::default(), |_waker| App { list, opened: None })?;
    Ok(())
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use tuity::geometry::Size;
    use tuity::testing::TestWindow;

    use super::*;

    const SIZE: Size = Size::new(24, 8);

    #[test]
    fn test_selecting_rows_and_opening_one_shows_in_the_status() {
        let list = List::new(LIST).multi_select(true);
        let mut window = TestWindow::new(App { list, opened: None }, SIZE);
        window.key("SPC S-<down> S-<down> <cr>");
        assert_eq!(window.rows()[7], "3 selected, opened row 2");
    }
}
