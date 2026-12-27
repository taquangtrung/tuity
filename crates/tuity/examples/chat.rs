//! A chat: a transcript, a text area, and a status line, with Markdown
//! replies streamed from a thread through a `Waker` into a `MarkdownLog`.
//! Enter sends, a drag copies, C-c quits. Run with
//! `cargo run --example chat --features markdown`.

use std::thread;
use std::time::{Duration, Instant};

use tuity::backend::TerminalError;
use tuity::input::Input;
use tuity::key::{KeyCode, Mods};
use tuity::runtime::{RunOptions, Waker, run};
use tuity::style::{Role, Theme};
use tuity::text::Line;
use tuity::ui::{Application, Effect, EventCx, Frame, Response, Widget, WidgetId};
use tuity::widgets::{MarkdownLog, Segment, StatusLine, TextArea, Transcript, TranscriptResponse};

// ========================================================================
// Constants
// ========================================================================

const EDITOR: WidgetId = WidgetId::new("editor");
const LOG: WidgetId = WidgetId::new("log");
const STATUS: WidgetId = WidgetId::new("status");
/// The pause between two streamed words.
const WORD_DELAY: Duration = Duration::from_millis(40);
/// What every reply streams after echoing the prompt, as Markdown.
const REPLY: &str = "Each word arrives through a `Waker` from another thread.\n\n\
    Only the **last blocks** are rebuilt as the reply grows, 表示 included:\n\n\
    - a paragraph\n- a list\n\n```rust\nlet chat = \"however long\";\n```";

// ========================================================================
// Data Structures
// ========================================================================

/// The chat: prompts and replies as Markdown, and whether a reply streams.
struct Chat {
    editor: TextArea,
    log: MarkdownLog,
    streaming: bool,
    transcript: Transcript,
    waker: Option<Waker<String>>,
}

// ========================================================================
// Chat Implementations
// ========================================================================

impl Chat {
    /// A chat streaming replies through `waker`; with `None` (in tests) the
    /// words are posted by hand.
    fn new(waker: Option<Waker<String>>) -> Self {
        let editor = TextArea::new(EDITOR).max_rows(5);
        let (log, streaming, transcript) = (MarkdownLog::new(), false, Transcript::new(LOG));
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
        self.log.push_reply();
        self.log.append(&quoted(&prompt));
        self.log.push_reply();
        self.streaming = true;
        let Some(waker) = self.waker.clone() else {
            return;
        };
        thread::spawn(move || {
            let reply = format!("You said {prompt:?}. {REPLY}");
            for word in reply.split_inclusive(' ') {
                thread::sleep(WORD_DELAY);
                if waker.send(word.to_owned()).is_err() {
                    return;
                }
            }
            let _ = waker.send(String::new());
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
        if !self.streaming {
            return;
        }
        match word.is_empty() {
            true => {
                self.streaming = false;
                self.log.finish();
            }
            false => self.log.append(&word),
        }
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
        let count = format!("{} messages", self.log.reply_count());
        let mut line = StatusLine::new(STATUS)
            .left(Segment::new(
                Line::styled(state, theme.style(Role::Accent)),
                2,
            ))
            .right(Segment::new(Line::raw(count), 1));
        line.draw(frame, status, theme);
    }

    /// Keeps a drag held past the edge scrolling.
    fn about_to_wait(&mut self, cx: &mut EventCx<'_>) -> Option<Instant> {
        self.transcript.lend(&self.log).about_to_wait(cx)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// `prompt` as a Markdown quote, so it stands apart from the replies.
fn quoted(prompt: &str) -> String {
    let lines: Vec<String> = prompt.lines().map(|line| format!("> {line}")).collect();
    lines.join("\n")
}

fn main() -> Result<(), TerminalError> {
    run(RunOptions::default(), |waker| Chat::new(Some(waker))).map(drop)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use tuity::geometry::{Point, Size};
    use tuity::testing::TestWindow;

    use super::*;

    #[test]
    fn test_sent_prompt_streams_a_reply_and_a_drag_copies_it() {
        let mut window = TestWindow::new(Chat::new(None), Size::new(30, 8));
        window.type_text("hi").key("RET");
        assert_eq!(window.rows()[0], "│ hi");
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
