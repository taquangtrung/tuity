//! [`FileTree`]: a folder as a [`TreeSource`], each folder in it read the
//! first time it opens, folders before files, by name.

use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::style::{Role, Theme};
use crate::text::{Line, Span};

use super::tree::TreeSource;

// ========================================================================
// Constants
// ========================================================================

/// What a hidden file's name starts with.
const HIDDEN_MARK: char = '.';

/// What follows the name of a folder that could not be read.
const UNREADABLE: &str = " (cannot read)";

// ========================================================================
// Data Structures
// ========================================================================

/// The files under a folder, for a [`Tree`](super::Tree) to show.
#[derive(Clone, Debug)]
pub struct FileTree {
    /// What was read so far.
    found: RefCell<Found>,
    /// Whether only folders show.
    only_folders: bool,
    /// The folder shown.
    root: PathBuf,
    /// Whether hidden files show.
    shows_hidden: bool,
    /// Counts the times what is on disk was looked at afresh.
    version: u64,
}

/// The files met so far, numbered in the order they were.
#[derive(Clone, Debug, Default)]
struct Found {
    /// What was read of each folder, by its number, `None` for the root.
    folders: HashMap<Option<usize>, Folder>,
    /// Each file, by number.
    files: Vec<File>,
    /// The number of each path.
    numbers: HashMap<PathBuf, usize>,
}

/// A folder's files, or that they could not be read.
#[derive(Clone, Debug)]
enum Folder {
    /// The numbers of the files, in order.
    Read(Vec<usize>),
    /// Reading failed.
    Unreadable,
}

/// A file or folder.
#[derive(Clone, Debug)]
struct File {
    /// Whether it is a folder, or a link to one.
    is_folder: bool,
    /// Where it is.
    path: PathBuf,
}

// ========================================================================
// FileTree Implementations
// ========================================================================

impl FileTree {
    /// The files under `root`, hidden ones left out.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            found: RefCell::default(),
            only_folders: false,
            root: root.into(),
            shows_hidden: false,
            version: 0,
        }
    }

    /// This tree showing folders only.
    #[must_use]
    pub fn with_only_folders(mut self) -> Self {
        self.only_folders = true;
        self
    }

    /// Shows the files under `root` instead. The files met before keep their
    /// numbers.
    pub fn set_root(&mut self, root: impl Into<PathBuf>) {
        self.root = root.into();
        self.refresh();
    }

    /// Whether hidden files show.
    pub fn shows_hidden(&self) -> bool {
        self.shows_hidden
    }

    /// The folder shown.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Where item `node` of the tree is, if there is such an item.
    pub fn path(&self, node: usize) -> Option<PathBuf> {
        let found = self.found.borrow();
        found.files.get(node).map(|file| file.path.clone())
    }

    /// Shows hidden files or leaves them out.
    pub fn show_hidden(&mut self, show: bool) {
        self.shows_hidden = show;
        self.refresh();
    }

    /// Reads the open folders again when next drawn, for files that came or
    /// went; what is open stays open.
    pub fn refresh(&mut self) {
        self.found.get_mut().folders.clear();
        self.version += 1;
    }

    /// Reads `folder`, numbering the files in it.
    fn read(&self, folder: &Path) -> Folder {
        let Ok(entries) = fs::read_dir(folder) else {
            return Folder::Unreadable;
        };
        let mut files: Vec<File> = entries
            .filter_map(|entry| {
                let path = entry.ok()?.path();
                Some(File {
                    is_folder: path.is_dir(),
                    path,
                })
            })
            .filter(|file| file.is_folder || !self.only_folders)
            .filter(|file| self.shows_hidden || !file.name().starts_with(HIDDEN_MARK))
            .collect();
        files.sort_by_cached_key(|file| {
            let name = file.name();
            (Reverse(file.is_folder), name.to_lowercase(), name)
        });
        let mut found = self.found.borrow_mut();
        Folder::Read(files.into_iter().map(|file| found.number(file)).collect())
    }
}

impl TreeSource for FileTree {
    fn children(&self, node: Option<usize>) -> Vec<usize> {
        let folder = match node {
            Some(node) => self.path(node).unwrap_or_default(),
            None => self.root.clone(),
        };
        if !self.found.borrow().folders.contains_key(&node) {
            let read = self.read(&folder);
            self.found.borrow_mut().folders.insert(node, read);
        }
        match self.found.borrow().folders.get(&node) {
            Some(Folder::Read(files)) => files.clone(),
            Some(Folder::Unreadable) | None => Vec::new(),
        }
    }

    fn is_branch(&self, node: usize) -> bool {
        let found = self.found.borrow();
        found.files.get(node).is_some_and(|file| file.is_folder)
    }

    fn line(&self, node: usize, theme: &Theme) -> Line {
        let found = self.found.borrow();
        let Some(file) = found.files.get(node) else {
            return Line::default();
        };
        let style = match file.is_folder {
            true => theme.style(Role::Accent),
            false => theme.style(Role::Text),
        };
        let mut line = Line::new(vec![Span::styled(file.name(), style)]);
        if let Some(Folder::Unreadable) = found.folders.get(&Some(node)) {
            line.push(Span::styled(UNREADABLE, theme.style(Role::Error)));
        }
        line
    }

    fn version(&self) -> u64 {
        self.version
    }
}

// ========================================================================
// File Implementations
// ========================================================================

impl File {
    /// Its name, for showing.
    fn name(&self) -> String {
        let name = self.path.file_name().unwrap_or_default();
        name.to_string_lossy().into_owned()
    }
}

// ========================================================================
// Found Implementations
// ========================================================================

impl Found {
    /// The number of `file`: the one its path had before, or a new one.
    fn number(&mut self, file: File) -> usize {
        if let Some(number) = self.numbers.get(&file.path).copied() {
            self.files[number] = file;
            return number;
        }
        let number = self.files.len();
        self.numbers.insert(file.path.clone(), number);
        self.files.push(file);
        number
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use std::env;
    use std::process;

    use super::*;

    /// A folder of its own for one test, removed when it ends.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let path = env::temp_dir().join(format!("tuity-{name}-{}", process::id()));
            fs::create_dir_all(path.join("src")).unwrap();
            for file in ["b.txt", "A.txt", ".hidden", "src/lib.rs"] {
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

    fn names(files: &FileTree, node: Option<usize>) -> Vec<String> {
        let theme = Theme::default();
        let nodes = files.children(node).into_iter();
        nodes.map(|node| files.line(node, &theme).plain()).collect()
    }

    #[test]
    fn test_folders_come_first_and_hidden_files_only_when_asked() {
        let scratch = Scratch::new("order");
        let mut files = FileTree::new(&scratch.0);
        assert_eq!(names(&files, None), ["src", "A.txt", "b.txt"]);
        files.show_hidden(true);
        assert_eq!(names(&files, None), ["src", ".hidden", "A.txt", "b.txt"]);
    }

    #[test]
    fn test_a_refresh_finds_new_files_and_keeps_the_numbers() {
        let scratch = Scratch::new("refresh");
        let mut files = FileTree::new(&scratch.0);
        let before = files.children(None);
        assert_eq!(names(&files, Some(before[0])), ["lib.rs"]);
        fs::write(scratch.0.join("a0.txt"), "").unwrap();
        files.refresh();
        let after = files.children(None);
        assert_eq!(names(&files, None), ["src", "A.txt", "a0.txt", "b.txt"]);
        assert_eq!([after[0], after[1], after[3]], before[..]);
        assert_eq!(files.path(after[2]), Some(scratch.0.join("a0.txt")));
    }

    #[test]
    fn test_a_folder_that_is_gone_says_so() {
        let scratch = Scratch::new("gone");
        let files = FileTree::new(&scratch.0);
        let src = files.children(None)[0];
        fs::remove_dir_all(scratch.0.join("src")).unwrap();
        assert!(files.children(Some(src)).is_empty());
        let line = files.line(src, &Theme::default());
        assert_eq!(line.plain(), "src (cannot read)");
    }
}
