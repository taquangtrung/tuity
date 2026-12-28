//! The chat of `chat.rs` drawn inline, below the shell's prompt: replies are
//! Markdown in a `MarkdownLog`, whose blocks go to the terminal's own
//! scrollback as soon as more text can no longer change them, even while the
//! reply still streams. Only the reply's last blocks, the editor, and the
//! status line are redrawn, and the chat stays in the scrollback after the
//! app exits. Run with `cargo run --example inline_chat --features markdown`,
//! and with `-- --plain` after it for output a screen reader can follow.

use std::env;
use std::thread;
use std::time::Duration;

use tuity::backend::TerminalError;
use tuity::input::Input;
use tuity::key::{KeyCode, Mods};
use tuity::runtime::{RunOptions, Waker, run};
use tuity::style::{Role, Theme};
use tuity::text::Line;
use tuity::ui::{Application, EventCx, Frame, Response, Widget, WidgetId};
use tuity::widgets::{MarkdownLog, Segment, StatusLine, TextArea, Transcript};

// ========================================================================
// Constants
// ========================================================================

const EDITOR: WidgetId = WidgetId::new("editor");
const LOG: WidgetId = WidgetId::new("log");
const STATUS: WidgetId = WidgetId::new("status");
/// The most rows the live region takes.
const MAX_ROWS: u16 = 12;
/// Asks for output a screen reader can follow.
const PLAIN_FLAG: &str = "--plain";
/// The pause between two streamed words.
const WORD_DELAY: Duration = Duration::from_millis(40);
/// What every reply streams, as Markdown.
const REPLY: &str = "Each word arrives through a **Waker**. Once a block is finished it moves \
    to the terminal's scrollback and is never drawn again:\n\n\
    - this paragraph went first\n- then this list\n\n\
    ```rust\nlet streaming = true;\n```\n\nand the reply ends here.";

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
    /// Sends the editor's text and starts the reply, streamed through the
    /// waker; with none (in tests) the words are posted by hand.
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
            for word in REPLY.split_inclusive(' ') {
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
        self.transcript.lend(&self.log).draw(frame, log, theme);
        frame.focus().register(EDITOR, editor);
        frame.focus().focus(EDITOR);
        frame.focus().sync(&mut self.editor);
        self.editor.draw(frame, editor, theme);
        let state = if self.streaming {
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
    fn measure(&self, width: u16) -> usize {
        let editor = self.editor.measure(width, &self.theme());
        self.transcript.content_rows() + editor + 1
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

/// A chat streaming replies through `waker`; with `None` (in tests) the
/// words are posted by hand.
fn new_chat(waker: Option<Waker<String>>) -> Chat {
    Chat {
        editor: TextArea::new(EDITOR).max_rows(5),
        log: MarkdownLog::new(),
        streaming: false,
        transcript: Transcript::new(LOG),
        waker,
    }
}

fn main() -> Result<(), TerminalError> {
    let options = match env::args().any(|argument| argument == PLAIN_FLAG) {
        true => RunOptions::plain(),
        false => RunOptions::inline(MAX_ROWS),
    };
    run(options, |waker| new_chat(Some(waker))).map(drop)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use tuity::backend::{InlineOptions, InlineScreen};
    use tuity::geometry::Size;
    use tuity::testing::TestWindow;

    use super::*;

    /// Whether the live region shows a row reading `text`.
    fn shows(window: &TestWindow<Chat, InlineScreen<Vec<u8>>>, text: &str) -> bool {
        window.rows().iter().any(|row| row == text)
    }

    #[test]
    fn test_finished_blocks_reach_scrollback_while_the_reply_streams() {
        let options = InlineOptions::new(MAX_ROWS);
        let mut window = TestWindow::inline(new_chat(None), Size::new(30, 20), options);
        assert_eq!(window.frame().size().height, 2, "editor and status");
        window.type_text("hi").key("RET");
        window.send("first paragraph\n\n".into());
        assert_eq!(window.committed_rows(), 2, "the prompt and its gap");
        assert!(shows(&window, "first paragraph"));
        window.send("second\n\n".into()).send("third".into());
        assert_eq!(
            window.committed_rows(),
            4,
            "the first block left while streaming"
        );
        assert!(!shows(&window, "first paragraph"));
        assert!(shows(&window, "second") && shows(&window, "third"));
        window.send(String::new());
        assert!(
            !shows(&window, "third"),
            "the finished reply left the live region"
        );
        assert_eq!(window.frame().size().height, 2);
    }
}
