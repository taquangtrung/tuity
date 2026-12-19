//! A chat: a transcript, a text area, and a status line, with replies
//! streamed from a thread through a `Waker`. Enter sends, a drag copies,
//! C-c quits. Run with `cargo run --example chat`.

use std::thread;
use std::time::Duration;

use tuirs::app::{Application, Effect, EventCx, Frame, Response, Role, Theme, Widget, WidgetId};
use tuirs::backend::{Input, TerminalError};
use tuirs::core::key::{KeyCode, Mods};
use tuirs::core::text::{BlockId, Line, Text, Version};
use tuirs::runtime::{RunOptions, Waker, run};
use tuirs::widgets::{
    Segment, StatusLine, TextArea, Transcript, TranscriptResponse, TranscriptSource,
};

// ========================================================================
// Constants
// ========================================================================

const EDITOR: WidgetId = WidgetId::new("editor");
const LOG: WidgetId = WidgetId::new("log");
const STATUS: WidgetId = WidgetId::new("status");
/// The pause between two streamed words.
const WORD_DELAY: Duration = Duration::from_millis(40);
/// What every reply streams after echoing the prompt.
const REPLY: &str = "Each word arrives through a Waker from another thread; \
    only this block is rewrapped as it grows, 表示 included, however long the chat.";

// ========================================================================
// Data Structures
// ========================================================================

/// The chat.
struct Chat {
    editor: TextArea,
    log: Log,
    streaming: bool,
    transcript: Transcript,
    waker: Option<Waker<String>>,
}

/// The messages, each `(text, version, from the user)`.
#[derive(Default)]
struct Log(Vec<(String, u64, bool)>);

// ========================================================================
// Chat Implementations
// ========================================================================

impl Chat {
    /// A chat streaming replies through `waker`; with `None` (in tests) the
    /// words are posted by hand.
    fn new(waker: Option<Waker<String>>) -> Self {
        let editor = TextArea::new(EDITOR).max_rows(5);
        let (log, streaming, transcript) = (Log::default(), false, Transcript::new(LOG));
        Self {
            editor,
            log,
            streaming,
            transcript,
            waker,
        }
    }

    /// Sends the editor's text and starts the reply.
    fn submit(&mut self) {
        let prompt = self.editor.value().trim().to_owned();
        if prompt.is_empty() || self.streaming {
            return;
        }
        self.editor.set_value("");
        self.log.0.push((prompt.clone(), 0, true));
        self.log.0.push((String::new(), 0, false));
        self.streaming = true;
        let Some(waker) = self.waker.clone() else {
            return;
        };
        thread::spawn(move || {
            let reply = format!("You said {prompt:?}. {REPLY}");
            for word in reply.split_inclusive(' ') {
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
        if let Input::Key(key) = input {
            match (key.code, key.mods) {
                (KeyCode::Char('c'), Mods::CTRL) => return cx.quit(),
                (KeyCode::Enter, Mods::NONE) if cx.focus().focused() == Some(EDITOR) => {
                    return self.submit();
                }
                _ => {}
            }
        }
        let (transcript, log, editor) = (&mut self.transcript, &self.log, &mut self.editor);
        let mut copied = None;
        cx.dispatch(input, |id, input, cx| match id == EDITOR {
            true => !editor.handle(input, cx).is_ignored(),
            false => {
                let response = transcript.lend(log).handle(input, cx);
                let released = matches!(input, Input::PointerButton(button) if !button.pressed);
                if released && response == TranscriptResponse::SelectionChanged {
                    copied = transcript.selected_text(log);
                }
                !response.is_ignored()
            }
        });
        copied
            .into_iter()
            .for_each(|text| cx.push(Effect::Copy(text)));
    }

    fn update(&mut self, word: String, cx: &mut EventCx<'_>) {
        let (Some(last), true) = (self.log.0.last_mut(), self.streaming) else {
            return;
        };
        self.streaming = !word.is_empty();
        last.0.push_str(&word);
        last.1 += 1;
        cx.request_redraw();
    }

    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        let (main, status) = frame.area().split_bottom(1);
        let rows = u16::try_from(self.editor.measure(main.width, theme)).unwrap_or(1);
        let (log, editor) = main.split_bottom(rows);
        let mut transcript = self.transcript.lend(&self.log);
        frame.focus().sync(&mut transcript);
        transcript.draw(frame, log, theme);
        if frame.focus().focused().is_none() {
            frame.focus().register(EDITOR, editor);
            frame.focus().focus(EDITOR);
        }
        frame.focus().sync(&mut self.editor);
        self.editor.draw(frame, editor, theme);
        let state = if self.streaming {
            "streaming"
        } else {
            "Enter sends, C-c quits"
        };
        let count = format!("{} messages", self.log.0.len());
        let mut line = StatusLine::new(STATUS)
            .left(Segment::new(
                Line::styled(state, theme.style(Role::Accent)),
                2,
            ))
            .right(Segment::new(Line::raw(count), 1));
        line.draw(frame, status, theme);
    }
}

// ========================================================================
// Log Implementations
// ========================================================================

impl TranscriptSource for Log {
    fn len(&self) -> usize {
        self.0.len()
    }

    fn id(&self, index: usize) -> BlockId {
        BlockId(index as u64)
    }

    fn version(&self, index: usize) -> Version {
        Version(self.0[index].1)
    }

    fn build(&self, index: usize, _width: u16, theme: &Theme) -> Text {
        let (text, _, user) = &self.0[index];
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
}

// ========================================================================
// Functions
// ========================================================================

fn main() -> Result<(), TerminalError> {
    run(RunOptions::default(), |waker| Chat::new(Some(waker))).map(drop)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use tuirs::core::geometry::{Point, Size};
    use tuirs::testing::TestWindow;

    use super::*;

    #[test]
    fn test_sent_prompt_streams_a_reply_and_a_drag_copies_it() {
        let mut window = TestWindow::new(Chat::new(None), Size::new(30, 8));
        window.type_text("hi").key("RET");
        assert_eq!(window.rows()[0], "hi");
        assert!(window.rows()[7].starts_with("streaming"));
        window
            .send("hello ".into())
            .send("world".into())
            .send(String::new());
        assert_eq!(window.rows()[2], "hello world");
        window.drag(Point::new(0, 2), Point::new(5, 2));
        assert_eq!(window.effects(), [Effect::Copy("hello".into())]);
    }
}
