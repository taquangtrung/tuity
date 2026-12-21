//! Remapped keys on the view tier: a text field whose "kill to the end"
//! moves from `C-k` to `M-k`, leaving `C-k` free for the app to clear the
//! field, and a list moved with `j` and `k`, sent to the top by `g g` and
//! to the bottom by `G`. Tab moves between them; Escape quits.
//! Run with `cargo run --example keymap`.

use std::error::Error;
use std::sync::Arc;

use tuity::key::{Key, KeyCode, Keymap, Mods, NotationError};
use tuity::runtime::RunOptions;
use tuity::style::Theme;
use tuity::text::Line;
use tuity::ui::EventCx;
use tuity::view::controls::{list, text_field};
use tuity::view::layout::Extent;
use tuity::view::{App, Element, column, run_app, text};
use tuity::widgets::{EditAction, List, ListAction, ListSource, TextField};

// ========================================================================
// Constants
// ========================================================================

/// The rows of the list.
const FILES: [&str; 8] = [
    "Cargo.toml",
    "README.md",
    "build.rs",
    "src/lib.rs",
    "src/main.rs",
    "src/view.rs",
    "tests/keys.rs",
    "tests/view.rs",
];

// ========================================================================
// Data Structures
// ========================================================================

/// The field's text, the file the list's cursor is on, and the keymaps
/// both controls share across rebuilds.
struct Browser {
    /// The keymap of the text field.
    edit_keys: Arc<Keymap<EditAction>>,
    /// The keymap of the list.
    list_keys: Arc<Keymap<ListAction>>,
    /// The text in the field.
    name: String,
    /// Whether Escape was pressed.
    quit: bool,
    /// The row the list's cursor is on.
    row: usize,
    /// What the app did last.
    status: String,
}

/// The files, lent to the list for each call.
struct Files;

// ========================================================================
// Browser Implementations
// ========================================================================

impl Browser {
    /// The browser with its remapped keys, or an error when a key's
    /// notation does not parse.
    fn new() -> Result<Self, NotationError> {
        let mut edit_keys = TextField::default_keymap();
        edit_keys.rebind_notation("M-k", EditAction::KillToEnd)?;
        let mut list_keys = List::default_keymap();
        list_keys.bind_notation("j", ListAction::Down)?;
        list_keys.bind_notation("k", ListAction::Up)?;
        list_keys.bind_notation("g g", ListAction::Home)?;
        list_keys.bind_notation("G", ListAction::End)?;
        Ok(Self {
            edit_keys: Arc::new(edit_keys),
            list_keys: Arc::new(list_keys),
            name: String::new(),
            quit: false,
            row: 0,
            status: String::new(),
        })
    }
}

impl App for Browser {
    fn view(&self) -> Element<'_, Self> {
        column([
            text_field(&self.name)
                .placeholder("Name (C-k clears, M-k kills to the end)")
                .keymap(Arc::clone(&self.edit_keys))
                .on_change(|app: &mut Self, name| app.name = name)
                .into(),
            Element::from(
                list(&Files)
                    .keymap(Arc::clone(&self.list_keys))
                    .on_move(|app: &mut Self, row| app.row = row),
            )
            .height(Extent::Flex(1)),
            text(Line::raw(format!("{} {}", FILES[self.row], self.status))),
        ])
    }

    fn key(&mut self, key: Key, _cx: &mut EventCx<'_>) -> bool {
        match (key.code, key.mods) {
            (KeyCode::Char('k'), Mods::CTRL) => {
                self.name.clear();
                self.status = String::from("(C-k cleared the field)");
            }
            (KeyCode::Escape, _) => self.quit = true,
            _ => return false,
        }
        true
    }

    fn should_quit(&self) -> bool {
        self.quit
    }
}

// ========================================================================
// Files Implementations
// ========================================================================

impl ListSource for Files {
    fn len(&self) -> usize {
        FILES.len()
    }

    fn line(&self, index: usize, _theme: &Theme) -> Line {
        Line::raw(FILES[index])
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Runs the example until it quits.
fn main() -> Result<(), Box<dyn Error>> {
    let browser = Browser::new()?;
    run_app(RunOptions::default(), |_| browser)?;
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

    const SIZE: Size = Size::new(50, 12);

    fn window() -> TreeWindow<Browser> {
        TreeWindow::new(Browser::new().unwrap(), SIZE)
    }

    #[test]
    fn test_ctrl_k_runs_the_app_command_and_meta_k_kills_in_the_field() {
        let mut window = window();
        window.key("<tab>").type_text("draft");
        window.key("C-k");
        assert_eq!(window.app().name, "");
        assert!(window.find("C-k cleared").is_some(), "{:?}", window.rows());
        window.type_text("second").key("C-a M-k");
        assert_eq!(window.app().name, "");
    }

    #[test]
    fn test_j_and_g_g_move_the_list_cursor() {
        let mut window = window();
        window.key("<tab> <tab>").key("j j j");
        assert_eq!(window.app().row, 3);
        window.key("g g");
        assert_eq!(window.app().row, 0);
        window.key("G");
        assert_eq!(window.app().row, FILES.len() - 1);
    }
}
