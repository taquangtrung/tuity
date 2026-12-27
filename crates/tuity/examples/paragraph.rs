//! A [`Paragraph`] wrapped to the window's width: resize to rewrap, `w`
//! toggles wrapping, `q` or `C-c` quits.
//! Run with `cargo run --example paragraph`.

use tuity::backend::TerminalError;
use tuity::input::Input;
use tuity::key::{KeyCode, Mods};
use tuity::runtime::{RunOptions, run};
use tuity::style::Theme;
use tuity::text::{Text, WrapMode};
use tuity::ui::{Application, EventCx, Frame, Widget, WidgetId};
use tuity::widgets::Paragraph;

// ========================================================================
// Constants
// ========================================================================

/// The paragraph's id.
const PARAGRAPH: WidgetId = WidgetId::new("paragraph");

/// What the paragraph says.
const TEXT: &str = "The quick brown fox jumps over the lazy dog.\nA second line, wrapped too.";

// ========================================================================
// Data Structures
// ========================================================================

/// Shows one paragraph, wrapped by word or not at all.
struct App {
    /// The paragraph.
    paragraph: Paragraph,
    /// Whether it wraps by word.
    wrapped: bool,
}

// ========================================================================
// App Implementations
// ========================================================================

impl App {
    /// The paragraph, wrapped by word.
    fn new() -> Self {
        Self {
            paragraph: Paragraph::new(PARAGRAPH, Text::raw(TEXT)),
            wrapped: true,
        }
    }
}

impl Application for App {
    type Message = ();

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
        let Input::Key(key) = input else {
            return;
        };
        match (key.code, key.mods) {
            (KeyCode::Char('q'), Mods::NONE) | (KeyCode::Char('c'), Mods::CTRL) => cx.quit(),
            (KeyCode::Char('w'), Mods::NONE) => {
                self.wrapped = !self.wrapped;
                let mode = match self.wrapped {
                    true => WrapMode::Word,
                    false => WrapMode::None,
                };
                self.paragraph = Paragraph::new(PARAGRAPH, Text::raw(TEXT)).wrap(mode);
                cx.request_redraw();
            }
            _ => {}
        }
    }

    fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}

    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        let area = frame.area();
        self.paragraph.draw(frame, area, theme);
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Runs the example until it quits.
fn main() -> Result<(), TerminalError> {
    run(RunOptions::default(), |_waker| App::new())?;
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

    const WIDE: Size = Size::new(44, 4);
    const NARROW: Size = Size::new(20, 4);

    #[test]
    fn test_resize_rewraps_and_w_turns_wrapping_off() {
        let mut window = TestWindow::new(App::new(), WIDE);
        assert_eq!(window.rows()[0], TEXT.lines().next().unwrap_or_default());
        window.resize(NARROW);
        assert_eq!(
            window.rows()[..3],
            ["The quick brown fox", "jumps over the lazy", "dog."]
        );
        window.key("w");
        assert_eq!(
            window.rows()[..2],
            ["The quick brown fox", "A second line, wrapp"]
        );
    }
}
