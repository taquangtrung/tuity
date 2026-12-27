//! A [`Popup`] centered over a dotted background, blanking what is under
//! it: `p` opens it, Escape closes it, `q` or `C-c` quits.
//! Run with `cargo run --example popup`.

use tuity::backend::TerminalError;
use tuity::geometry::{Rect, Size};
use tuity::input::Input;
use tuity::key::{KeyCode, Mods};
use tuity::runtime::{RunOptions, run};
use tuity::style::{Role, Theme};
use tuity::ui::{Application, EventCx, Frame, Widget, WidgetId};
use tuity::widgets::{Block, Borders, Placement, Popup};

// ========================================================================
// Constants
// ========================================================================

/// The popup's id.
const POPUP: WidgetId = WidgetId::new("popup");

/// The popup's size: the message and a border around it.
const POPUP_SIZE: Size = Size::new(22, 3);

/// What the popup says.
const MESSAGE: &str = "Hello from a popup";

/// What the background is drawn with.
const DOT: &str = ".";

/// The rows a line of dots takes.
const ROW_HEIGHT: u16 = 1;

// ========================================================================
// Data Structures
// ========================================================================

/// A background and a popup over it.
#[derive(Default)]
struct App {
    /// The popup, while open.
    popup: Option<Popup>,
}

// ========================================================================
// App Implementations
// ========================================================================

impl Application for App {
    type Message = ();

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
        let Input::Key(key) = input else {
            return;
        };
        match (key.code, key.mods) {
            (KeyCode::Char('q'), Mods::NONE) | (KeyCode::Char('c'), Mods::CTRL) => cx.quit(),
            (KeyCode::Char('p'), Mods::NONE) => {
                self.popup = Some(Popup::new(POPUP, Placement::Centered, POPUP_SIZE));
            }
            (KeyCode::Escape, Mods::NONE) => self.popup = None,
            _ => return,
        }
        cx.request_redraw();
    }

    fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}

    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        let area = frame.area();
        let dots = DOT.repeat(usize::from(area.width));
        for y in area.y..area.bottom() {
            let row = Rect::new(area.x, y, area.width, ROW_HEIGHT);
            frame.draw_str(row, &dots, theme.style(Role::Dim));
        }
        let Some(popup) = self.popup.as_mut() else {
            return;
        };
        popup.show(frame, theme, |frame, rect| {
            let inner = Block::new(POPUP, Borders::ALL).draw(frame, rect, theme);
            frame.draw_str(inner, MESSAGE, theme.style(Role::Text));
        });
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Runs the example until it quits.
fn main() -> Result<(), TerminalError> {
    run(RunOptions::default(), |_waker| App::default())?;
    Ok(())
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use tuity::geometry::Point;
    use tuity::testing::TestWindow;

    use super::*;

    const SIZE: Size = Size::new(30, 5);

    #[test]
    fn test_p_opens_a_centered_popup_hiding_the_dots_and_escape_closes_it() {
        let mut window = TestWindow::new(App::default(), SIZE);
        assert_eq!(window.find(MESSAGE), None);
        window.key("p");
        assert_eq!(window.find(MESSAGE), Some(Point::new(5, 2)));
        assert_eq!(window.rows()[1], "....┌────────────────────┐....");
        assert_eq!(window.rows()[2], "....│Hello from a popup  │....");
        window.key("<esc>");
        assert_eq!(window.find(MESSAGE), None);
        assert_eq!(window.rows()[2], DOT.repeat(usize::from(SIZE.width)));
    }
}
