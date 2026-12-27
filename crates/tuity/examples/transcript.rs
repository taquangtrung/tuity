//! A [`Transcript`] of 100 lines, only the visible ones built and drawn, and its [`ScrollState`]:
//! wheel, arrows, Page keys, End scroll; `q` or `C-c` quits. `cargo run --example transcript`.

use std::time::Instant;

use tuity::backend::TerminalError;
use tuity::input::Input;
use tuity::key::{Key, KeyCode, Mods};
use tuity::model::ScrollState;
use tuity::runtime::{RunOptions, run};
use tuity::style::{Role, Theme};
use tuity::text::{BlockId, Text, Version};
use tuity::ui::{Application, EventCx, Frame, Response, Widget, WidgetId};
use tuity::widgets::{Transcript, TranscriptSource};

// ========================================================================
// Constants
// ========================================================================

/// The transcript's id.
const TRANSCRIPT: WidgetId = WidgetId::new("transcript");

/// The lines in the transcript.
const LINE_COUNT: usize = 100;

/// The rows the scroll status takes.
const STATUS_ROWS: u16 = 1;

// ========================================================================
// Data Structures
// ========================================================================

/// The transcript, the only widget, so it has the keyboard, and its status.
struct App {
    /// The transcript.
    transcript: Transcript,
}

/// The lines, built on demand and lent to the transcript for each call.
struct Lines;

// ========================================================================
// App Implementations
// ========================================================================

impl Application for App {
    type Message = ();

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
        let response = self.transcript.lend(&Lines).handle(input, cx);
        let quit = [Key::char('q'), Key::new(KeyCode::Char('c'), Mods::CTRL)];
        if response.is_ignored() && matches!(input, Input::Key(key) if quit.contains(key)) {
            cx.quit();
        }
    }

    fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}

    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        let (body, status) = frame.area().split_bottom(STATUS_ROWS);
        let mut transcript = self.transcript.lend(&Lines);
        transcript.set_focused(true);
        transcript.draw(frame, body, theme);
        let scroll: &ScrollState = self.transcript.scroll();
        let text = format!("{} rows below", scroll.rows_below());
        frame.draw_str(status, &text, theme.style(Role::Dim));
    }

    /// Keeps a drag held past the edge scrolling.
    fn about_to_wait(&mut self, cx: &mut EventCx<'_>) -> Option<Instant> {
        self.transcript.lend(&Lines).about_to_wait(cx)
    }
}

// ========================================================================
// Lines Implementations
// ========================================================================

impl TranscriptSource for Lines {
    fn len(&self) -> usize {
        LINE_COUNT
    }

    fn id(&self, index: usize) -> BlockId {
        BlockId(index as u64)
    }

    fn version(&self, _index: usize) -> Version {
        Version::default()
    }

    fn build(&self, index: usize, _width: u16, _theme: &Theme) -> Text {
        Text::raw(format!("line {index}"))
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Runs the example until it quits.
fn main() -> Result<(), TerminalError> {
    let transcript = Transcript::new(TRANSCRIPT);
    run(RunOptions::default(), |_waker| App { transcript })?;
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

    const SIZE: Size = Size::new(20, 6);

    #[test]
    fn test_page_up_scrolls_a_page_back_from_the_end() {
        let transcript = Transcript::new(TRANSCRIPT);
        let mut window = TestWindow::new(App { transcript }, SIZE);
        assert_eq!(window.rows()[4..], ["line 99", "0 rows below"]);
        window.key("<pageup>");
        assert_eq!(window.rows()[4..], ["line 94", "5 rows below"]);
    }
}
