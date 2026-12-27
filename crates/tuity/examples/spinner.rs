//! A [`Spinner`] that wakes the loop only for its next frame: Space starts or stops it,
//! `q` or `C-c` quits. Run with `cargo run --example spinner`.

use std::time::Instant;

use tuity::backend::TerminalError;
use tuity::input::Input;
use tuity::key::{KeyCode, Mods};
use tuity::runtime::{RunOptions, run};
use tuity::style::{Role, Theme};
use tuity::ui::{Application, EventCx, Frame, Widget, WidgetId};
use tuity::widgets::Spinner;

// ========================================================================
// Constants
// ========================================================================

/// The spinner's id.
const SPINNER: WidgetId = WidgetId::new("spinner");

/// The cells the spinner and the blank after it take.
const SPINNER_CELLS: u16 = 2;

/// What shows beside the spinner while busy.
const BUSY: &str = "working; Space stops";

/// What shows while idle.
const IDLE: &str = "idle; Space starts";

// ========================================================================
// Data Structures
// ========================================================================

/// A busy sign that Space turns on and off.
#[derive(Default)]
struct App {
    /// The spinner, while busy.
    spinner: Option<Spinner>,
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
            (KeyCode::Char(' '), Mods::NONE) => {
                self.spinner = self.spinner.is_none().then(|| Spinner::new(SPINNER));
            }
            _ => return,
        }
        cx.request_redraw();
    }

    fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}

    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        let (glyph, label) = frame.area().split_left(SPINNER_CELLS);
        let Some(spinner) = self.spinner.as_mut() else {
            frame.draw_str(label, IDLE, theme.style(Role::Dim));
            return;
        };
        spinner.draw(frame, glyph, theme);
        frame.draw_str(label, BUSY, theme.style(Role::Text));
    }

    fn about_to_wait(&mut self, cx: &mut EventCx<'_>) -> Option<Instant> {
        self.spinner.as_mut()?.about_to_wait(cx)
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
    use tuity::geometry::Size;
    use tuity::testing::TestWindow;
    use tuity::widgets::SPINNER_INTERVAL;

    use super::*;

    const SIZE: Size = Size::new(30, 1);
    const IDLE_FRAMES: u32 = 5;

    #[test]
    fn test_space_starts_a_spinner_that_turns_with_time_and_stops_waking_once_stopped() {
        let theme = Theme::dark();
        let frames = theme.spinner();
        let mut window = TestWindow::new(App::default(), SIZE);
        window.key("<space>").advance(SPINNER_INTERVAL);
        assert_eq!(window.rows()[0], format!("{} {BUSY}", frames[1]));
        window.key("<space>");
        assert_eq!(window.rows()[0], format!("  {IDLE}"));
        window.advance(SPINNER_INTERVAL);
        let drawn = window.frames_drawn();
        window.advance(SPINNER_INTERVAL * IDLE_FRAMES);
        assert_eq!(window.frames_drawn(), drawn, "no wake-ups once stopped");
    }
}
