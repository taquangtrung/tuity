//! A titled [`Block`] filling the window, showing the size of the inner
//! area its draw returns: `b` cycles the borders, `q` or `C-c` quits.
//! Run with `cargo run --example block`.

use tuity::backend::TerminalError;
use tuity::input::Input;
use tuity::key::{KeyCode, Mods};
use tuity::runtime::{RunOptions, run};
use tuity::style::{Role, Theme};
use tuity::text::Line;
use tuity::ui::{Application, EventCx, Frame, Widget, WidgetId};
use tuity::widgets::{Block, Borders};

// ========================================================================
// Constants
// ========================================================================

/// The block's id.
const BLOCK: WidgetId = WidgetId::new("block");

/// The block's title.
const TITLE: &str = "Block";

// ========================================================================
// Data Structures
// ========================================================================

/// Shows one block and what fits inside it.
struct App {
    /// The index into [`border_sets`] of the borders drawn.
    borders: usize,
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
            (KeyCode::Char('b'), Mods::NONE) => {
                self.borders = (self.borders + 1) % border_sets().len();
                cx.request_redraw();
            }
            _ => {}
        }
    }

    fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}

    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        let area = frame.area();
        let inner = Block::new(BLOCK, border_sets()[self.borders])
            .title(Line::raw(TITLE))
            .draw(frame, area, theme);
        let size = format!("inner {}x{}", inner.width, inner.height);
        frame.draw_str(inner, &size, theme.style(Role::Text));
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The border sets `b` cycles through.
fn border_sets() -> [Borders; 3] {
    [Borders::ALL, Borders::TOP | Borders::BOTTOM, Borders::NONE]
}

/// Runs the example until it quits.
fn main() -> Result<(), TerminalError> {
    run(RunOptions::default(), |_waker| App { borders: 0 })?;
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

    const SIZE: Size = Size::new(20, 5);

    #[test]
    fn test_b_drops_the_side_borders_and_the_inner_area_widens() {
        let mut window = TestWindow::new(App { borders: 0 }, SIZE);
        assert_eq!(window.rows()[0], "┌Block─────────────┐");
        assert_eq!(window.find("inner 18x3"), Some(Point::new(1, 1)));
        window.key("b");
        assert_eq!(window.rows()[0], "Block───────────────");
        assert_eq!(window.find("inner 20x3"), Some(Point::new(0, 1)));
    }
}
