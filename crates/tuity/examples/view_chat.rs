//! The chat of `chat.rs` on the view tier: the app holds only its state,
//! and `view` describes the transcript, the editor, and the status line
//! from it on every frame. A prompt of `log` answers with a long output,
//! folded until it is clicked, or Enter is pressed after Shift+Tab.
//! Run with `cargo run --example view_chat`.

use std::thread;
use std::time::Duration;

use tuity::backend::TerminalError;
use tuity::key::{Key, KeyCode, Mods};
use tuity::runtime::{RunOptions, Waker};
use tuity::style::{Role, Theme};
use tuity::text::{BlockId, Line, Text, Version};
use tuity::ui::EventCx;
use tuity::view::controls::{status_line, text_area, transcript};
use tuity::view::layout::Extent;
use tuity::view::{App, Element, Update, column, run_app};
use tuity::widgets::{Segment, TranscriptSource};

// ========================================================================
// Constants
// ========================================================================

/// The pause between two streamed words.
const WORD_DELAY: Duration = Duration::from_millis(40);
/// What every reply streams.
const REPLY: &str = "Each word arrives as an Update through the Waker, and the \
    view is rebuilt from the new state.";

/// The prompt answered with a long output.
const LOG_PROMPT: &str = "log";
/// The lines of that output.
const LOG_LINES: usize = 24;
/// The lines a long message shows while folded.
const FOLDED_LINES: usize = 3;

// ========================================================================
// Data Structures
// ========================================================================

/// The chat.
struct Chat {
    /// The editor's text.
    draft: String,
    /// The count of the app's own changes to the draft.
    draft_version: u64,
    log: Log,
    quit: bool,
    waker: Option<Waker<Update<Chat>>>,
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
    fn new(waker: Option<Waker<Update<Self>>>) -> Self {
        Self {
            draft: String::new(),
            draft_version: 0,
            log: Log::default(),
            quit: false,
            waker,
        }
    }

    /// Sends the draft and starts the reply, streamed through the waker;
    /// with none (in tests) the words are delivered by hand.
    fn submit(&mut self) {
        let prompt = self.draft.trim().to_owned();
        if prompt.is_empty() || self.log.streaming {
            return;
        }
        self.draft.clear();
        self.draft_version += 1;
        self.log.messages.push((prompt.clone(), 0, true));
        if prompt == LOG_PROMPT {
            let lines: Vec<String> = (1..=LOG_LINES)
                .map(|step| format!("step {step} of {LOG_LINES} done"))
                .collect();
            self.log.messages.push((lines.join("\n"), 0, false));
            return;
        }
        self.log.messages.push((String::new(), 0, false));
        self.log.streaming = true;
        let Some(waker) = self.waker.clone() else {
            return;
        };
        thread::spawn(move || {
            let reply = format!("You said {prompt:?}. {REPLY}");
            for word in reply.split_inclusive(' ') {
                thread::sleep(WORD_DELAY);
                let word = word.to_owned();
                if waker
                    .send(Box::new(move |chat: &mut Self| chat.log.append(&word)))
                    .is_err()
                {
                    return;
                }
            }
            let _ = waker.send(Box::new(|chat: &mut Self| chat.log.streaming = false));
        });
    }
}

impl App for Chat {
    fn view(&self) -> Element<'_, Self> {
        let state = match self.log.streaming {
            true => "streaming",
            false => "Enter sends, C-c quits",
        };
        let count = format!("{} messages", self.log.messages.len());
        let theme = self.theme();
        column([
            Element::from(transcript(&self.log).copy_on_select()).height(Extent::Flex(1)),
            Element::from(
                text_area(&self.draft, self.draft_version)
                    .on_change(|chat: &mut Self, draft| chat.draft = draft)
                    .on_submit(Self::submit),
            )
            .autofocus(),
            status_line()
                .left(Segment::new(
                    Line::styled(state, theme.style(Role::Accent)),
                    2,
                ))
                .right(Segment::new(Line::raw(count), 1))
                .into(),
        ])
    }

    fn key(&mut self, key: Key, _cx: &mut EventCx<'_>) -> bool {
        self.quit |= key.code == KeyCode::Char('c') && key.mods == Mods::CTRL;
        self.quit
    }

    fn should_quit(&self) -> bool {
        self.quit
    }
}

// ========================================================================
// Log Implementations
// ========================================================================

impl Log {
    /// Adds `word` to the streaming reply.
    fn append(&mut self, word: &str) {
        if let (Some(last), true) = (self.messages.last_mut(), self.streaming) {
            last.0.push_str(word);
            last.1 += 1;
        }
    }
}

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

    fn fold_lines(&self, _index: usize) -> Option<usize> {
        Some(FOLDED_LINES)
    }
}

// ========================================================================
// Functions
// ========================================================================

fn main() -> Result<(), TerminalError> {
    run_app(RunOptions::default(), |waker| Chat::new(Some(waker))).map(drop)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use tuity::geometry::{Point, Size};
    use tuity::testing::TreeWindow;
    use tuity::ui::Effect;

    use super::*;

    #[test]
    fn test_sent_prompt_streams_a_reply_and_a_drag_copies_it() {
        let mut window = TreeWindow::new(Chat::new(None), Size::new(30, 8));
        window.type_text("hi").key("RET");
        assert_eq!(window.rows()[0], "hi");
        assert!(window.rows()[7].starts_with("streaming"));
        window
            .deliver(|chat| chat.log.append("hello "))
            .deliver(|chat| chat.log.append("world"))
            .deliver(|chat| chat.log.streaming = false);
        assert_eq!(window.rows()[2], "hello world");
        assert!(window.rows()[7].starts_with("Enter sends"));
        window.window().drag(Point::new(0, 2), Point::new(5, 2));
        assert_eq!(window.effects(), [Effect::Copy("hello".into())]);
    }

    #[test]
    fn test_a_long_output_is_folded_until_enter_in_the_transcript() {
        let mut window = TreeWindow::new(Chat::new(None), Size::new(30, 40));
        window.type_text(LOG_PROMPT).key("RET");
        assert!(window.find("▸ 21 more lines").is_some());
        window.key("S-<tab> RET");
        assert!(window.find("step 24 of 24 done").is_some());
    }
}
