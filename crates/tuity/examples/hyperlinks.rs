//! A [`Transcript`] of notes with linked spans, drawn as OSC 8 hyperlinks
//! where the terminal supports them. A click on a link reports its URL
//! through [`Transcript::link_at`] in the status line; nothing is opened.
//! `q` or `C-c` quits. Run with `cargo run --example hyperlinks`.

use tuity::backend::TerminalError;
use tuity::input::Input;
use tuity::key::{Key, KeyCode, Mods};
use tuity::runtime::{RunOptions, run};
use tuity::style::{Role, Theme};
use tuity::text::{BlockId, Span, Text, Version};
use tuity::ui::{Application, EventCx, Frame, Response, Widget, WidgetId};
use tuity::widgets::{Transcript, TranscriptResponse, TranscriptSource};

// ========================================================================
// Constants
// ========================================================================

/// The transcript's id.
const TRANSCRIPT: WidgetId = WidgetId::new("transcript");

/// Each note: the text before its link, the link's text, and its URL.
const NOTES: [(&str, &str, &str); 3] = [
    ("The API is on ", "docs.rs", "https://docs.rs/tuity"),
    (
        "The source is on ",
        "GitHub",
        "https://github.com/taquangtrung/tuity",
    ),
    (
        "Releases are on ",
        "crates.io",
        "https://crates.io/crates/tuity",
    ),
];

/// The rows the status takes.
const STATUS_ROWS: u16 = 1;

/// The status before any click.
const HINT: &str = "Click a link to see its URL.";

// ========================================================================
// Data Structures
// ========================================================================

/// The transcript and what the last click landed on.
struct App {
    /// What the status line shows.
    status: String,
    /// The transcript.
    transcript: Transcript,
}

/// The notes, lent to the transcript for each call.
struct Notes;

// ========================================================================
// App Implementations
// ========================================================================

impl Application for App {
    type Message = ();

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
        let response = self.transcript.lend(&Notes).handle(input, cx);
        if let TranscriptResponse::Clicked(hit) = response {
            self.status = match self.transcript.link_at(hit) {
                Some(url) => format!("Link: {url}"),
                None => String::from("Not a link."),
            };
            cx.request_redraw();
        }
        let quit = [Key::char('q'), Key::new(KeyCode::Char('c'), Mods::CTRL)];
        if response.is_ignored() && matches!(input, Input::Key(key) if quit.contains(key)) {
            cx.quit();
        }
    }

    fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}

    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        let (body, status) = frame.area().split_bottom(STATUS_ROWS);
        self.transcript.lend(&Notes).draw(frame, body, theme);
        frame.draw_str(status, &self.status, theme.style(Role::Dim));
    }
}

// ========================================================================
// Notes Implementations
// ========================================================================

impl TranscriptSource for Notes {
    fn len(&self) -> usize {
        NOTES.len()
    }

    fn id(&self, index: usize) -> BlockId {
        BlockId(index as u64)
    }

    fn version(&self, _index: usize) -> Version {
        Version::default()
    }

    fn build(&self, index: usize, _width: u16, _theme: &Theme) -> Text {
        let (before, label, url) = NOTES[index];
        Text::from_spans([Span::raw(before), Span::link(label, url), Span::raw(".")])
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The example before any click.
fn app() -> App {
    App {
        status: String::from(HINT),
        transcript: Transcript::new(TRANSCRIPT),
    }
}

/// Runs the example until it quits.
fn main() -> Result<(), TerminalError> {
    run(RunOptions::default(), |_waker| app())?;
    Ok(())
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use std::time::Duration;

    use tuity::geometry::Size;
    use tuity::testing::TestWindow;

    use super::*;

    const SIZE: Size = Size::new(50, 6);

    #[test]
    fn test_clicking_a_link_shows_its_url_and_plain_text_does_not() {
        let mut window = TestWindow::new(app(), SIZE);
        let link = window.find("GitHub").unwrap();
        window.click(link);
        assert_eq!(
            window.rows()[5],
            "Link: https://github.com/taquangtrung/tuity"
        );
        let plain = window.find("source").unwrap();
        window.advance(Duration::from_secs(1)).click(plain);
        assert_eq!(window.rows()[5], "Not a link.");
    }
}
