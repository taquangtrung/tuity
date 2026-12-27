//! A chat box that suggests commands after `/` and files after `@`: type to
//! narrow, Up and Down to move, Tab or Enter to take one, Escape to close;
//! Enter sends, and `C-c` quits. The theme follows the terminal's
//! background. Run with `cargo run --example suggest`.

use std::mem;
use std::sync::LazyLock;

use tuity::backend::{TerminalError, TerminalTraits};
use tuity::key::{Key, KeyCode, Mods};
use tuity::runtime::RunOptions;
use tuity::style::Theme;
use tuity::text::Line;
use tuity::ui::EventCx;
use tuity::view::controls::text_area;
use tuity::view::{App, Element, column, run_app, text};
use tuity::widgets::{Suggestion, Trigger};

// ========================================================================
// Constants
// ========================================================================

/// The commands offered at the start of a message.
static COMMANDS: LazyLock<Vec<Suggestion>> = LazyLock::new(|| {
    vec![
        Suggestion::new("/clear").detail("forget what was sent"),
        Suggestion::new("/help").detail("say what there is"),
        Suggestion::new("/quit").detail("leave"),
    ]
});

/// The files offered anywhere.
static FILES: LazyLock<Vec<Suggestion>> = LazyLock::new(|| {
    [
        "@Cargo.toml",
        "@src/lib.rs",
        "@src/main.rs",
        "@tests/chat.rs",
    ]
    .into_iter()
    .map(Suggestion::new)
    .collect()
});

// ========================================================================
// Data Structures
// ========================================================================

/// Sends messages nowhere.
struct Chat {
    /// Whether it is over.
    done: bool,
    /// The message being written.
    draft: String,
    /// What was sent.
    sent: Vec<String>,
    /// The theme that reads on the terminal's background.
    theme: Theme,
    /// What is suggested, by mark.
    triggers: [Trigger<'static>; 2],
    /// The count of changes to the draft.
    version: u64,
}

// ========================================================================
// Chat Implementations
// ========================================================================

impl Chat {
    /// An empty chat drawn in `theme`.
    fn new(theme: Theme) -> Self {
        Self {
            done: false,
            draft: String::new(),
            sent: Vec::new(),
            theme,
            triggers: [
                Trigger::new('/', &COMMANDS).at_start(),
                Trigger::new('@', &FILES),
            ],
            version: 0,
        }
    }

    /// Sends the draft, or carries out the command it is.
    fn send(&mut self) {
        self.version += 1;
        let message = mem::take(&mut self.draft);
        match message.trim() {
            "/clear" => self.sent.clear(),
            "/help" => self.sent.push("Type / for commands, @ for files.".into()),
            "/quit" => self.done = true,
            message => self.sent.push(message.to_owned()),
        }
    }
}

impl App for Chat {
    fn view(&self) -> Element<'_, Self> {
        let draft: Element<'_, Self> = text_area(&self.draft, self.version)
            .placeholder("Type / or @")
            .suggest(&self.triggers)
            .on_change(|app: &mut Self, text| {
                app.draft = text;
                app.version += 1;
            })
            .on_submit(Self::send)
            .into();
        column([
            text(Line::raw(self.sent.join(" | "))),
            draft.id("draft").autofocus().bordered("Message"),
        ])
    }

    fn key(&mut self, key: Key, cx: &mut EventCx<'_>) -> bool {
        let quits = key == Key::new(KeyCode::Char('c'), Mods::CTRL);
        if quits {
            cx.quit();
        }
        quits
    }

    fn should_quit(&self) -> bool {
        self.done
    }

    fn theme(&self) -> Theme {
        self.theme.clone()
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Runs the example until it quits.
fn main() -> Result<(), TerminalError> {
    let theme = Theme::for_background(TerminalTraits::probe().background);
    run_app(RunOptions::default(), |_waker| Chat::new(theme))?;
    Ok(())
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use tuity::geometry::Size;
    use tuity::testing::TreeWindow;

    use super::*;

    #[test]
    fn test_a_file_and_a_command_are_completed() {
        let mut window = TreeWindow::new(Chat::new(Theme::dark()), Size::new(50, 12));
        window.type_text("read @main").key("<tab>").key("RET");
        assert_eq!(window.app().sent, ["read @src/main.rs"]);
        window.type_text("/q").key("RET").key("RET");
        assert!(window.should_quit());
    }
}
