//! The chat of `chat.rs` drawn inline, below the shell's prompt: finished
//! messages go to the terminal's own scrollback, and only the streaming
//! reply, the editor, and the status line are redrawn. They stay in the
//! scrollback after the app exits. Run with `cargo run --example inline_chat`.

use std::thread;
use std::time::Duration;

use tuirs::app::{Application, EventCx, Frame, Response, Role, Theme, Widget, WidgetId};
use tuirs::backend::{Input, TerminalError};
use tuirs::core::key::{KeyCode, Mods};
use tuirs::core::text::{BlockId, Line, Text, Version};
use tuirs::runtime::{RunOptions, Waker, run};
use tuirs::widgets::{Segment, StatusLine, TextArea, Transcript, TranscriptSource};

// ========================================================================
// Constants
// ========================================================================

const EDITOR: WidgetId = WidgetId::new("editor");
const LOG: WidgetId = WidgetId::new("log");
const STATUS: WidgetId = WidgetId::new("status");
/// The most rows the live region takes.
const MAX_ROWS: u16 = 12;
/// The pause between two streamed words.
const WORD_DELAY: Duration = Duration::from_millis(40);
/// What every reply streams.
const REPLY: &str = "Each word arrives through a Waker; once the reply ends it moves \
    to the terminal's scrollback and is never drawn again.";

// ========================================================================
// Data Structures
// ========================================================================

/// The chat.
struct Chat {
    editor: TextArea,
    log: Log,
    transcript: Transcript,
    waker: Option<Waker<String>>,
}

/// The messages, each `(text, version, from the user)`, and whether the
/// last is still streaming.
#[derive(Default)]
struct Log {
    messages: Vec<(String, u64, bool)>,
    streaming: bool,
}

// ========================================================================
// Chat Implementations
// ========================================================================

impl Chat {
    /// Sends the editor's text and starts the reply, streamed through the
    /// waker; with none (in tests) the words are posted by hand.
    fn submit(&mut self) {
        let prompt = self.editor.value().trim().to_owned();
        if prompt.is_empty() || self.log.streaming {
            return;
        }
        self.editor.set_value("");
        self.log.messages.push((prompt, 0, true));
        self.log.messages.push((String::new(), 0, false));
        self.log.streaming = true;
        let Some(waker) = self.waker.clone() else {
            return;
        };
        thread::spawn(move || {
            for word in REPLY.split_inclusive(' ') {
                thread::sleep(WORD_DELAY);
                if !waker.send(word.to_owned()) {
                    return;
                }
            }
            waker.send(String::new());
        });
    }
}

impl Application for Chat {
    type Message = String;

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
        cx.request_redraw();
        match input {
            Input::Key(key) if key.code == KeyCode::Char('c') && key.mods == Mods::CTRL => {
                cx.quit()
            }
            Input::Key(key) if key.code == KeyCode::Enter && key.mods == Mods::NONE => {
                self.submit()
            }
            _ => _ = self.editor.handle(input, cx).is_ignored(),
        }
    }

    fn update(&mut self, word: String, cx: &mut EventCx<'_>) {
        let Some(last) = self.log.messages.last_mut() else {
            return;
        };
        self.log.streaming = !word.is_empty();
        last.0.push_str(&word);
        last.1 += 1;
        cx.request_redraw();
    }

    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        let (main, status) = frame.area().split_bottom(1);
        let rows = u16::try_from(self.editor.measure(main.width, theme)).unwrap_or(1);
        let (log, editor) = main.split_bottom(rows);
        self.transcript.lend(&self.log).draw(frame, log, theme);
        frame.focus().register(EDITOR, editor);
        frame.focus().focus(EDITOR);
        frame.focus().sync(&mut self.editor);
        self.editor.draw(frame, editor, theme);
        let state = if self.log.streaming {
            "streaming"
        } else {
            "Enter sends, C-c quits"
        };
        let mut line = StatusLine::new(STATUS).left(Segment::new(
            Line::styled(state, theme.style(Role::Accent)),
            1,
        ));
        line.draw(frame, status, theme);
    }

    /// The live messages, the editor, and the status line.
    fn measure(&self, width: u16) -> u16 {
        let editor = self.editor.measure(width, &self.theme());
        let rows = self.transcript.content_rows() + editor + 1;
        u16::try_from(rows).unwrap_or(u16::MAX)
    }
}

// ========================================================================
// Log Implementations
// ========================================================================

impl TranscriptSource for Log {
    fn len(&self) -> usize {
        self.messages.len()
    }

    fn id(&self, index: usize) -> BlockId {
        BlockId(index as u64)
    }

    fn version(&self, index: usize) -> Version {
        Version(self.messages[index].1)
    }

    fn build(&self, index: usize, _width: u16, theme: &Theme) -> Text {
        let (text, _, user) = &self.messages[index];
        let style = theme.style(if *user { Role::Accent } else { Role::Text });
        Text::new(
            text.split('\n')
                .map(|line| Line::styled(line.to_owned(), style))
                .collect(),
        )
    }

    fn gap(&self, _index: usize) -> u16 {
        1
    }

    fn is_final(&self, index: usize) -> bool {
        index + 1 < self.messages.len() || !self.streaming
    }
}

// ========================================================================
// Functions
// ========================================================================

fn main() -> Result<(), TerminalError> {
    run(RunOptions::inline(MAX_ROWS), |waker| Chat {
        editor: TextArea::new(EDITOR).max_rows(5),
        log: Log::default(),
        transcript: Transcript::new(LOG),
        waker: Some(waker),
    })
    .map(drop)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use tuirs::backend::InlineOptions;
    use tuirs::core::geometry::Size;
    use tuirs::testing::TestWindow;

    use super::*;

    #[test]
    fn test_finished_reply_moves_to_scrollback_and_the_live_region_shrinks() {
        let chat = Chat {
            editor: TextArea::new(EDITOR).max_rows(5),
            log: Log::default(),
            transcript: Transcript::new(LOG),
            waker: None,
        };
        let options = InlineOptions { max_rows: MAX_ROWS };
        let mut window = TestWindow::inline(chat, Size::new(30, 20), options);
        assert_eq!(window.frame().size().height, 2, "editor and status");
        window.type_text("hi").key("RET").send("hello ".into());
        let output = String::from_utf8(window.take_output()).unwrap();
        assert!(
            output.contains("hi"),
            "the prompt was committed: {output:?}"
        );
        assert_eq!(window.rows()[0], "hello");
        window.send("world".into()).send(String::new());
        let output = String::from_utf8(window.take_output()).unwrap();
        assert!(output.contains("hello world"), "{output:?}");
        assert_eq!(window.committed_rows(), 4, "two messages, each with a gap");
        assert_eq!(window.frame().size().height, 2);
    }
}
