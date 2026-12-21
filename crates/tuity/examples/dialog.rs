//! A modal dialog on the view tier: the app's state says whether it is
//! shown, `overlay_if` draws it above the screen, and while it is up Tab
//! stays inside it. Run with `cargo run --example dialog`.

use tuity::backend::TerminalError;
use tuity::geometry::Size;
use tuity::key::{Key, KeyCode, Mods};
use tuity::runtime::RunOptions;
use tuity::text::Line;
use tuity::ui::EventCx;
use tuity::view::controls::{button, text_field};
use tuity::view::layout::Edges;
use tuity::view::{App, Element, column, layer, row, run_app, text};

// ========================================================================
// Constants
// ========================================================================

/// The size of the dialog, border included.
const DIALOG: Size = Size::new(36, 6);

// ========================================================================
// Data Structures
// ========================================================================

/// A note that asks before it is thrown away.
#[derive(Default)]
struct Notes {
    /// Whether the dialog is up.
    confirming: bool,
    note: String,
    quit: bool,
}

// ========================================================================
// Notes Implementations
// ========================================================================

impl App for Notes {
    fn view(&self) -> Element<'_, Self> {
        let dialog = column([
            text(Line::raw("Throw the note away?")),
            row([
                button("Discard")
                    .on_press(|notes: &mut Self| {
                        notes.note.clear();
                        notes.confirming = false;
                    })
                    .into(),
                button("Keep")
                    .on_press(|notes: &mut Self| notes.confirming = false)
                    .into(),
            ])
            .gap(2),
        ])
        .gap(1)
        .padding(Edges {
            left: 1,
            right: 1,
            ..Edges::default()
        })
        .bordered("Confirm");
        column([
            text(Line::raw("Esc asks to discard, C-c quits")),
            Element::from(
                text_field(&self.note).on_change(|notes: &mut Self, note| notes.note = note),
            )
            .autofocus(),
        ])
        .gap(1)
        .overlay_if(self.confirming, layer(dialog, DIALOG).modal())
    }

    fn key(&mut self, key: Key, _cx: &mut EventCx<'_>) -> bool {
        match key.code {
            KeyCode::Escape => self.confirming = !self.note.is_empty(),
            KeyCode::Char('c') if key.mods == Mods::CTRL => self.quit = true,
            _ => return false,
        }
        true
    }

    fn should_quit(&self) -> bool {
        self.quit
    }
}

// ========================================================================
// Functions
// ========================================================================

fn main() -> Result<(), TerminalError> {
    run_app(RunOptions::default(), |_| Notes::default()).map(drop)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use tuity::testing::TreeWindow;

    use super::*;

    #[test]
    fn test_dialog_traps_tab_and_discard_clears_the_note() {
        let mut window = TreeWindow::new(Notes::default(), Size::new(40, 10));
        window.type_text("draft").key("<escape>");
        assert!(
            window.find("Throw the note away?").is_some(),
            "{:?}",
            window.rows()
        );
        window.key("<tab>").key("<tab>").key("<tab>").type_text("x");
        assert_eq!(window.app().note, "draft", "Tab stayed in the dialog");
        window.click_on("Keep");
        assert!(window.find("Throw").is_none());
        window.type_text("!").key("<escape>").click_on("Discard");
        assert_eq!(window.app().note, "");
        assert!(window.find("Throw").is_none());
    }
}
