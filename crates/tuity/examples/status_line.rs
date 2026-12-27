//! A [`StatusLine`] at the bottom of the window: `i` and Escape switch the
//! mode it shows, a narrower window drops its least important segments,
//! `q` or `C-c` quits. Run with `cargo run --example status_line`.

use tuity::backend::TerminalError;
use tuity::input::Input;
use tuity::key::{KeyCode, Mods};
use tuity::runtime::{RunOptions, run};
use tuity::style::{Role, Theme};
use tuity::text::Line;
use tuity::ui::{Application, EventCx, Frame, Widget, WidgetId};
use tuity::widgets::{Segment, StatusLine};

// ========================================================================
// Constants
// ========================================================================

/// The status line's id.
const STATUS: WidgetId = WidgetId::new("status");

/// The rows the status line takes.
const STATUS_ROWS: u16 = 1;

/// What the window says above the status line.
const HELP: &str = "i: insert  Esc: normal  q: quit";

/// The normal mode's segment, at the highest priority: dropped last.
const NORMAL: (&str, u8) = ("NORMAL", 9);

/// The insert mode's segment, at the highest priority: dropped last.
const INSERT: (&str, u8) = ("INSERT", 9);

/// The segments after the mode, each with its priority: the lowest is
/// dropped first.
const FILE: (&str, u8) = ("main.rs", 5);
const ENCODING: (&str, u8) = ("utf-8", 1);
const POSITION: (&str, u8) = ("1:1", 7);

// ========================================================================
// Data Structures
// ========================================================================

/// A help line and a status line showing the mode.
struct App {
    /// The mode's segment: [`NORMAL`] or [`INSERT`].
    mode: (&'static str, u8),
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
            (KeyCode::Char('i'), Mods::NONE) => self.mode = INSERT,
            (KeyCode::Escape, Mods::NONE) => self.mode = NORMAL,
            _ => return,
        }
        cx.request_redraw();
    }

    fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}

    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        let (body, status) = frame.area().split_bottom(STATUS_ROWS);
        frame.draw_str(body, HELP, theme.style(Role::Dim));
        let segment =
            |(text, priority): (&'static str, u8)| Segment::new(Line::raw(text), priority);
        StatusLine::new(STATUS)
            .left(segment(self.mode))
            .left(segment(FILE))
            .right(segment(ENCODING))
            .right(segment(POSITION))
            .draw(frame, status, theme);
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Runs the example until it quits.
fn main() -> Result<(), TerminalError> {
    run(RunOptions::default(), |_waker| App { mode: NORMAL })?;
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

    const WIDE: Size = Size::new(32, 2);
    const NARROW: Size = Size::new(14, 2);

    #[test]
    fn test_i_shows_insert_and_a_narrow_window_drops_low_priority_segments() {
        let mut window = TestWindow::new(App { mode: NORMAL }, WIDE);
        assert_eq!(window.rows()[1], "NORMAL main.rs         utf-8 1:1");
        window.key("i");
        assert_eq!(window.rows()[1], "INSERT main.rs         utf-8 1:1");
        window.resize(NARROW);
        assert_eq!(window.rows()[1], "INSERT     1:1");
    }
}
