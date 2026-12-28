//! [`FilePicker`]: a file or folder chosen by looking through folders, the
//! one shown named above them. It reads the folders itself; show it in a
//! box above the app to ask for a file.
//!
//! The keys of a [`Tree`] move, open, and close. Enter or a double click
//! chooses a file, Enter a folder when those are asked for; Backspace, Left
//! on an outermost item, or a click on the name above goes to the folder
//! around the one shown; `.` shows hidden files or leaves them out, and
//! Escape cancels.

use std::path::{self, PathBuf};

use crate::geometry::Rect;
use crate::input::Input;
use crate::key::{Key, KeyCode};
use crate::style::{Role, Theme};
use crate::text::width::width;
use crate::ui::{EventCx, Frame, Response, Widget, WidgetId};

use super::file_tree::FileTree;
use super::text_field::left_press;
use super::tree::{Tree, TreeResponse, TreeSource};

// ========================================================================
// Constants
// ========================================================================

/// The rows the name of the folder shown takes.
const HEADER_ROWS: u16 = 1;

/// Drawn before that name, to say a click goes up.
const UP: &str = "▴ ";

/// Stands for the start of a name too long to show.
const CUT: char = '…';

// ========================================================================
// Data Structures
// ========================================================================

/// Asks for a file or a folder.
#[derive(Clone, Debug)]
pub struct FilePicker {
    /// The files looked through.
    files: FileTree,
    /// Where the name of the folder shown was last drawn.
    header: Rect,
    /// Its id.
    id: WidgetId,
    /// Whether a folder is asked for.
    picks_folder: bool,
    /// The rows of the files.
    tree: Tree,
}

/// What a [`FilePicker`] did with an input.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum FilePickerResponse {
    /// Escape was pressed; the app closes the picker.
    Cancelled,
    /// This file or folder was chosen; the app closes the picker.
    Chosen(PathBuf),
    /// The input was not for the picker.
    Ignored,
    /// The picker used the input, moving or showing other files.
    Used,
}

// ========================================================================
// FilePicker Implementations
// ========================================================================

impl FilePicker {
    /// A picker of a file, showing those in `folder` first.
    pub fn new(id: WidgetId, folder: impl Into<PathBuf>) -> Self {
        let folder = folder.into();
        // Whole, so that there is a way up from it.
        let folder = path::absolute(&folder).unwrap_or(folder);
        Self {
            files: FileTree::new(folder),
            header: Rect::default(),
            id,
            picks_folder: false,
            tree: Tree::new(id),
        }
    }

    /// This picker asking for a folder, showing no files.
    #[must_use]
    pub fn only_folders(mut self) -> Self {
        self.picks_folder = true;
        self.files = self.files.only_folders();
        self
    }

    /// The files looked through.
    pub fn files(&self) -> &FileTree {
        &self.files
    }

    /// The path under the cursor, or the folder shown when it is empty.
    pub fn cursor(&self) -> PathBuf {
        let under = self.tree.cursor().and_then(|node| self.files.path(node));
        under.unwrap_or_else(|| self.files.root().to_owned())
    }

    /// Shows the folder around the one shown, the cursor on the latter.
    fn go_up(&mut self) -> FilePickerResponse {
        let below = self.files.root().to_owned();
        let Some(above) = below.parent() else {
            return FilePickerResponse::Used;
        };
        self.files.set_root(above);
        let files = &self.files;
        let mut nodes = files.children(None).into_iter();
        if let Some(node) = nodes.find(|node| files.path(*node).as_ref() == Some(&below)) {
            self.tree.move_to(files, node);
        }
        FilePickerResponse::Used
    }

    /// Reacts to a key that is not the tree's to use.
    fn press(&mut self, key: Key) -> Option<FilePickerResponse> {
        if !key.mods.is_empty() {
            return None;
        }
        match key.code {
            KeyCode::Backspace => Some(self.go_up()),
            KeyCode::Char('.') => {
                self.files.show_hidden(!self.files.shows_hidden());
                Some(FilePickerResponse::Used)
            }
            KeyCode::Enter if self.picks_folder => Some(FilePickerResponse::Chosen(self.cursor())),
            KeyCode::Escape => Some(FilePickerResponse::Cancelled),
            _ => None,
        }
    }
}

impl Widget for FilePicker {
    type Response = FilePickerResponse;
    type Output = ();

    fn id(&self) -> WidgetId {
        self.id
    }

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) -> FilePickerResponse {
        match input {
            Input::Key(key) => {
                if let Some(response) = self.press(*key) {
                    return response;
                }
            }
            Input::PointerButton(button) if left_press(button, self.header).is_some() => {
                return self.go_up();
            }
            _ => {}
        }
        match self.tree.lend(&self.files).handle(input, cx) {
            TreeResponse::Activated(node) => match self.files.path(node) {
                Some(path) => FilePickerResponse::Chosen(path),
                None => FilePickerResponse::Used,
            },
            TreeResponse::Ignored if is_left(input) => self.go_up(),
            TreeResponse::Ignored => FilePickerResponse::Ignored,
            TreeResponse::Closed(_) | TreeResponse::Moved | TreeResponse::Opened(_) => {
                FilePickerResponse::Used
            }
        }
    }

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        let (header, rest) = area.split_top(HEADER_ROWS);
        self.header = header;
        let taken = frame.draw_str(header, UP, theme.style(Role::Dim));
        let (_, name) = header.split_left(taken);
        let folder = self.files.root().display().to_string();
        let folder = end_of(&folder, usize::from(name.width));
        frame.draw_str(name, &folder, theme.style(Role::Dim));
        self.tree.lend(&self.files).draw(frame, rest, theme);
        frame.focus().register_hit(self.id, header);
    }

    fn measure(&self, _width: u16, _theme: &Theme) -> usize {
        usize::from(HEADER_ROWS) + self.tree.row_count(&self.files)
    }

    fn set_focused(&mut self, focused: bool) {
        self.tree.lend(&self.files).set_focused(focused);
    }
}

// ========================================================================
// FilePickerResponse Implementations
// ========================================================================

impl Response for FilePickerResponse {
    fn is_ignored(&self) -> bool {
        *self == Self::Ignored
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Whether `input` is the Left key alone.
fn is_left(input: &Input) -> bool {
    matches!(input, Input::Key(key) if key.code == KeyCode::Left && key.mods.is_empty())
}

/// The end of `name` that fits in `room` columns, marked when cut.
fn end_of(name: &str, room: usize) -> String {
    if width(name) <= room {
        return name.to_owned();
    }
    let starts = name.char_indices().map(|(at, _)| at);
    let mut ends = starts.map(|at| &name[at..]);
    let end = ends.find(|end| width(end) < room).unwrap_or_default();
    format!("{CUT}{end}")
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use std::{env, fs, process};

    use crate::geometry::Size;
    use crate::testing::TestWindow;
    use crate::ui::Application;

    use super::*;

    /// A folder of its own for one test, removed when it ends.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let path = env::temp_dir().join(format!("tuity-pick-{name}-{}", process::id()));
            fs::create_dir_all(path.join("inner/deep")).unwrap();
            for file in ["inner/a.txt", "inner/.secret", "notes.md"] {
                fs::write(path.join(file), "").unwrap();
            }
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    struct Asking {
        last: FilePickerResponse,
        picker: FilePicker,
    }

    impl Application for Asking {
        type Message = ();

        fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
            self.last = self.picker.handle(input, cx);
            cx.request_redraw();
        }

        fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}

        fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
            let area = frame.area();
            self.picker.draw(frame, area, theme);
        }
    }

    fn window(picker: FilePicker) -> TestWindow<Asking> {
        let asking = Asking {
            last: FilePickerResponse::Ignored,
            picker,
        };
        TestWindow::new(asking, Size::new(24, 8))
    }

    /// The rows under the header that show something.
    fn rows(window: &TestWindow<Asking>) -> Vec<String> {
        let rows = window.rows().into_iter().skip(1);
        rows.map(|row| row.trim().to_owned())
            .filter(|row| !row.is_empty())
            .collect()
    }

    #[test]
    fn test_going_up_lands_on_the_folder_left() {
        let scratch = Scratch::new("up");
        let picker = FilePicker::new(WidgetId::new("p"), scratch.0.join("inner"));
        let mut window = window(picker);
        assert_eq!(rows(&window), ["▸ deep", "a.txt"]);
        window.key("DEL");
        assert_eq!(rows(&window), ["▸ inner", "notes.md"]);
        assert_eq!(window.app().picker.cursor(), scratch.0.join("inner"));
        window.key("<down>").key("RET");
        let chosen = FilePickerResponse::Chosen(scratch.0.join("notes.md"));
        assert_eq!(window.app().last, chosen);
    }

    #[test]
    fn test_left_closes_a_folder_before_it_goes_up() {
        let scratch = Scratch::new("left");
        let mut window = window(FilePicker::new(WidgetId::new("p"), &scratch.0));
        window.key("<right>").key("<left>");
        assert_eq!(rows(&window), ["▸ inner", "notes.md"]);
        window.key("<left>");
        assert_eq!(window.app().picker.cursor(), scratch.0);
    }

    #[test]
    fn test_a_folder_picker_shows_folders_and_enter_chooses_one() {
        let scratch = Scratch::new("folders");
        let picker = FilePicker::new(WidgetId::new("p"), &scratch.0).only_folders();
        let mut window = window(picker);
        assert_eq!(rows(&window), ["▸ inner"]);
        window.key("<right>").key("<down>").key("RET");
        let chosen = FilePickerResponse::Chosen(scratch.0.join("inner/deep"));
        assert_eq!(window.app().last, chosen);
    }

    #[test]
    fn test_a_dot_shows_hidden_files_and_a_long_name_keeps_its_end() {
        let scratch = Scratch::new("hidden");
        let picker = FilePicker::new(WidgetId::new("p"), scratch.0.join("inner"));
        let mut window = window(picker);
        window.key(".");
        assert_eq!(rows(&window), ["▸ deep", ".secret", "a.txt"]);
        let header = window.rows()[0].clone();
        assert!(
            header.starts_with("▴ …") && header.ends_with("inner"),
            "{header}"
        );
    }
}
