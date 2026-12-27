//! A file browser: a [`FileTree`](tuity::widgets::FileTree) beside the start
//! of the chosen file, with a line between them to drag. The arrows move,
//! open, and close, Enter shows a file, `.` shows hidden files, `r` reads
//! the folders again, F12 inspects the screen, and `q` quits. Run with
//! `cargo run --example files -- [folder]`.

use std::env;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

use tuity::backend::{MouseMode, TerminalError};
use tuity::key::{Key, KeyCode};
use tuity::runtime::RunOptions;
use tuity::text::{SanitizeOptions, Text, sanitize};
use tuity::ui::EventCx;
use tuity::view::controls::{splitter, tree};
use tuity::view::layout::Extent;
use tuity::view::{App, Element, row, run_app, scroll, text};
use tuity::widgets::{FileTree, Panes};

// ========================================================================
// Constants
// ========================================================================

/// The columns the tree starts with, and the fewest and most it takes.
const SIDE: u16 = 30;
const LEAST_SIDE: u16 = 12;
const MOST_SIDE: u16 = 80;

/// The lines and bytes of a file shown, at most.
const SHOWN_LINES: usize = 500;
const SHOWN_BYTES: u64 = 64 * 1024;

// ========================================================================
// Data Structures
// ========================================================================

/// Shows files.
struct Browser {
    /// The files.
    files: FileTree,
    /// Whether hidden files show.
    hidden: bool,
    /// Whether the inspector shows.
    inspecting: bool,
    /// The start of the file chosen, or why it cannot be shown.
    page: String,
    /// The columns the tree takes.
    side: u16,
}

// ========================================================================
// Browser Implementations
// ========================================================================

impl Browser {
    /// The files under `root`, none chosen.
    fn new(root: PathBuf) -> Self {
        Self {
            files: FileTree::new(root),
            hidden: false,
            inspecting: false,
            page: "Choose a file.".into(),
            side: SIDE,
        }
    }

    /// Shows the start of file `node` of the tree.
    fn show(&mut self, node: usize) {
        if let Some(path) = self.files.path(node) {
            let start = read_start(&path).unwrap_or_else(|error| error.to_string());
            self.page = sanitize(&start, SanitizeOptions::default()).into_owned();
        }
    }
}

impl App for Browser {
    fn view(&self) -> Element<'_, Self> {
        let files: Element<'_, Self> = tree(&self.files).on_activate(Self::show).into();
        let line = splitter(Panes::SideBySide).on_move(|app: &mut Self, cells| {
            app.side = app
                .side
                .saturating_add_signed(cells)
                .clamp(LEAST_SIDE, MOST_SIDE);
        });
        row([
            files
                .id("files")
                .autofocus()
                .width(Extent::Cells(self.side)),
            line.into(),
            scroll(text(Text::raw(self.page.clone())))
                .width(Extent::Flex(1))
                .id("page"),
        ])
    }

    fn key(&mut self, key: Key, cx: &mut EventCx<'_>) -> bool {
        match key.code {
            KeyCode::F(12) => self.inspecting = !self.inspecting,
            KeyCode::Char('q') => cx.quit(),
            KeyCode::Char('r') => self.files.refresh(),
            KeyCode::Char('.') => {
                self.hidden = !self.hidden;
                self.files.show_hidden(self.hidden);
            }
            _ => return false,
        }
        true
    }

    fn is_inspecting(&self) -> bool {
        self.inspecting
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The first lines of the file at `path`, bytes that are no text replaced.
fn read_start(path: &Path) -> io::Result<String> {
    let mut bytes = Vec::new();
    let mut lines = BufReader::new(File::open(path)?.take(SHOWN_BYTES));
    for _ in 0..SHOWN_LINES {
        if lines.read_until(b'\n', &mut bytes)? == 0 {
            break;
        }
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Runs the example until it quits.
fn main() -> Result<(), TerminalError> {
    let root = env::args_os().nth(1).unwrap_or_else(|| ".".into());
    let options = RunOptions::default().with_mouse(MouseMode::AllMotion);
    run_app(options, |_waker| Browser::new(root.into()))?;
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
    fn test_opening_folders_leads_to_a_file_and_shows_it() {
        let root = env!("CARGO_MANIFEST_DIR").into();
        let mut window = TreeWindow::new(Browser::new(root), Size::new(80, 40));
        window
            .click_on("src")
            .key("<right>")
            .click_on("geometry.rs");
        window.key("RET");
        assert!(window.find("//! ").is_some(), "{:?}", window.rows());
    }
}
