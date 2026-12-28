//! The terminal lent to another program: `e` edits the note in `$EDITOR`
//! and shows what was saved, `C-z` stops the app until the shell's `fg`,
//! and `q` quits.
//! Run with `cargo run --example suspend`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs, io, process};

use tuity::backend::TerminalError;
use tuity::input::Input;
use tuity::key::{KeyCode, Mods};
use tuity::runtime::{RunOptions, Waker, run};
use tuity::style::{Role, Theme};
use tuity::ui::{Application, EventCx, Frame};

// ========================================================================
// Constants
// ========================================================================

/// The editor run when `$EDITOR` is unset.
const DEFAULT_EDITOR: &str = "vi";

/// The keys, shown on the last row.
const HELP: &str = "e edit, C-z stop, q quit";

// ========================================================================
// Data Structures
// ========================================================================

/// A note, and the way back from the editor.
struct App {
    /// The note as last saved, or what went wrong.
    note: String,
    /// Where the note is while it is edited.
    path: PathBuf,
    /// Reports what the editor left.
    waker: Waker<String>,
}

// ========================================================================
// App Implementations
// ========================================================================

impl Application for App {
    type Message = String;

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
        let Input::Key(key) = input else { return };
        match (key.code, key.mods) {
            (KeyCode::Char('e'), Mods::NONE) => {
                let (note, path) = (self.note.clone(), self.path.clone());
                let waker = self.waker.clone();
                cx.suspend(move || {
                    let edited = edit(&note, &path);
                    // The loop outlives the work it waits for.
                    let _ = waker.send(edited.unwrap_or_else(|error| error.to_string()));
                });
            }
            #[cfg(unix)]
            (KeyCode::Char('z'), Mods::CTRL) => cx.suspend(|| {
                // A process that cannot be stopped goes on.
                let _ = tuity::backend::stop_process();
            }),
            (KeyCode::Char('q'), Mods::NONE) => cx.quit(),
            _ => {}
        }
    }

    fn update(&mut self, note: String, cx: &mut EventCx<'_>) {
        self.note = note;
        cx.request_redraw();
    }

    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        let (note, help) = frame.area().split_bottom(1);
        frame.draw_str(note, self.note.trim_end(), theme.style(Role::Text));
        frame.draw_str(help, HELP, theme.style(Role::Dim));
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Lets the user edit `note` in the file at `path`, and returns it as saved.
fn edit(note: &str, path: &Path) -> io::Result<String> {
    fs::write(path, note)?;
    let editor = env::var_os("EDITOR").unwrap_or_else(|| DEFAULT_EDITOR.into());
    Command::new(editor).arg(path).status()?;
    let edited = fs::read_to_string(path)?;
    fs::remove_file(path)?;
    Ok(edited)
}

/// Runs the example until it quits.
fn main() -> Result<(), TerminalError> {
    let path = env::temp_dir().join(format!("tuity-note-{}.txt", process::id()));
    run(RunOptions::default(), |waker| App {
        note: String::from("A note to edit"),
        path,
        waker,
    })?;
    Ok(())
}
