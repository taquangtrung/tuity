//! A [`Transcript`] of Markdown replies streamed from a thread through a `Waker` into a
//! [`MarkdownLog`]: headings, lists, quotes, code, tables, and links. The log shows each
//! top-level Markdown block as its own transcript block, so a token rebuilds only the blocks it
//! may change, however long the reply. Code is framed, a diff shown on bands, and math in plain
//! characters. With the `syntax` feature, code and diffs are highlighted. Resize to see lists and quotes wrap under their markers; `q`
//! or `C-c` quits. `cargo run --example markdown --features syntax`.

#[cfg(feature = "syntax")]
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use tuity::backend::TerminalError;
use tuity::input::Input;
use tuity::key::{Key, KeyCode, Mods};
use tuity::runtime::{RunOptions, Waker, run};
use tuity::style::Theme;
use tuity::text::MarkdownOptions;
#[cfg(feature = "syntax")]
use tuity::text::SyntaxHighlighter;
use tuity::ui::{Application, EventCx, Frame, Response, Widget, WidgetId};
use tuity::widgets::{MarkdownLog, Transcript};

// ========================================================================
// Constants
// ========================================================================

/// The transcript's id.
const TRANSCRIPT: WidgetId = WidgetId::new("transcript");

/// The bytes a reply streams at a time.
const CHUNK_BYTES: usize = 6;

/// The pause between two chunks.
const CHUNK_DELAY: Duration = Duration::from_millis(15);

/// The replies, as a model might write them.
const REPLIES: [&str; 3] = [
    "# Plan\n\nTwo steps, **in order**:\n\n1. Read `src/main.rs`.\n2. Add a test for the parser, \
     then run it with `cargo test`.\n\n> The parser must never panic, whatever the input.",
    "Here is the change:\n\n```rust\nfn parse(input: &str) -> Option<u32> {\n    \
     input.trim().parse().ok()\n}\n```\n\n```diff\n--- a/src/main.rs\n+++ b/src/main.rs\n-    input.parse().ok()\n+    \
     input.trim().parse().ok()\n```\n\n- [x] parser\n- [ ] docs",
    "| step | status |\n|------|:------:|\n| read | done |\n| test | open |\n\nSee \
     [the guide](https://github.com/taquangtrung/tuity) for more[^1].\n\n[^1]: Parsing takes $O(n)$ steps.",
];

// ========================================================================
// Data Structures
// ========================================================================

/// The transcript, the only widget, so it has the keyboard, and the replies.
struct App {
    /// The replies streamed so far, lent to the transcript for each call.
    log: MarkdownLog,
    /// The transcript.
    transcript: Transcript,
}

/// What the streaming thread sends.
enum Streamed {
    /// The next piece of the current reply.
    Chunk(String),
    /// The start of a new reply.
    Reply,
}

// ========================================================================
// App Implementations
// ========================================================================

impl Application for App {
    type Message = Streamed;

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
        let response = self.transcript.lend(&self.log).handle(input, cx);
        let quit = [Key::char('q'), Key::new(KeyCode::Char('c'), Mods::CTRL)];
        if response.is_ignored() && matches!(input, Input::Key(key) if quit.contains(key)) {
            cx.quit();
        }
    }

    fn update(&mut self, message: Streamed, cx: &mut EventCx<'_>) {
        match message {
            Streamed::Chunk(chunk) => self.log.append(&chunk),
            Streamed::Reply => self.log.push_reply(),
        }
        cx.request_redraw();
    }

    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        let mut transcript = self.transcript.lend(&self.log);
        transcript.set_focused(true);
        transcript.draw(frame, frame.area(), theme);
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Streams every reply through `waker`, a chunk at a time.
fn stream_replies(waker: Waker<Streamed>) {
    for reply in REPLIES {
        if waker.send(Streamed::Reply).is_err() {
            return;
        }
        let mut rest = reply;
        while !rest.is_empty() {
            let mut cut = CHUNK_BYTES.min(rest.len());
            while !rest.is_char_boundary(cut) {
                cut += 1;
            }
            let (chunk, after) = rest.split_at(cut);
            thread::sleep(CHUNK_DELAY);
            if waker.send(Streamed::Chunk(chunk.to_owned())).is_err() {
                return;
            }
            rest = after;
        }
    }
}

/// An empty log with the options for a chat, highlighting code with the
/// `syntax` feature.
fn new_log() -> MarkdownLog {
    let log = MarkdownLog::new().with_options(MarkdownOptions::chat());
    #[cfg(feature = "syntax")]
    let log = log.with_highlighter(Arc::new(SyntaxHighlighter::new()));
    log
}

/// Runs the example until it quits.
fn main() -> Result<(), TerminalError> {
    run(RunOptions::default(), |waker| {
        thread::spawn(move || stream_replies(waker));
        App {
            log: new_log(),
            transcript: Transcript::new(TRANSCRIPT),
        }
    })?;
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

    const SIZE: Size = Size::new(24, 40);

    #[test]
    fn test_streamed_replies_render_markdown_wrapped_to_the_window() {
        let app = App {
            log: MarkdownLog::new(),
            transcript: Transcript::new(TRANSCRIPT),
        };
        let mut window = TestWindow::new(app, SIZE);
        for reply in REPLIES {
            window.send(Streamed::Reply);
            for chunk in reply.as_bytes().chunks(CHUNK_BYTES) {
                let chunk = std::str::from_utf8(chunk).expect("ASCII replies");
                window.send(Streamed::Chunk(chunk.to_owned()));
            }
        }
        let rows = window.rows();
        let wrapped_item = ["2. Add a test for the", "   parser, then run it"];
        assert!(
            rows.windows(2).any(|pair| pair == wrapped_item),
            "{rows:#?}"
        );
        assert!(rows.contains(&"step │ status".to_owned()), "{rows:#?}");
        assert!(
            rows.contains(&"│ The parser must never".to_owned()),
            "{rows:#?}"
        );
    }
}
