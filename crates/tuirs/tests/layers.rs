//! The layering rules of tuirs's modules, checked on the source: a module
//! may import only from its own layer and the layers below it, only
//! `backend` names crossterm, and `tuirs-core` names no terminal crate.
//! Tests inside a module may use anything.
//!
//! The layers, lowest first, are the top-level folders of `src`: `backend`,
//! `app`, `widgets`, `runtime`, `testing`, `view`. A layer that does not
//! exist yet is simply absent.

use std::fs;
use std::path::{Path, PathBuf};

// ========================================================================
// Constants
// ========================================================================

/// The layers of `src`, lowest first.
const LAYERS: [&str; 6] = ["backend", "app", "widgets", "runtime", "testing", "view"];

/// The only layer that may name crossterm.
const TERMINAL_LAYER: &str = "backend";

/// The terminal crates, as their paths are written in code.
const TERMINAL_CRATES: [&str; 4] = ["crossterm::", "ratatui::", "termion::", "termwiz::"];

/// What opens the tests of a module, after which anything goes.
const TESTS_START: &str = "mod tests {";

// ========================================================================
// Data Structures
// ========================================================================

/// One source file of a crate.
struct Source {
    /// Its code before its tests, comments left out.
    code: String,
    /// Its module path from the crate root (`backend`, `input`).
    module: Vec<String>,
    /// Its path under `src`, with `/` separators.
    relative: String,
}

// ========================================================================
// Source Implementations
// ========================================================================

impl Source {
    /// The layer the file sits in, or `None` for a file at the top.
    fn layer(&self) -> Option<usize> {
        let top = self.module.first()?;
        LAYERS.iter().position(|layer| layer == top)
    }

    /// The top-level modules the file's code imports from, by `crate::`
    /// and `super::` paths.
    fn imported_tops(&self) -> Vec<String> {
        let mut tops = Vec::new();
        let paths = self
            .code
            .match_indices("super::")
            .chain(self.code.match_indices("crate::"));
        for (start, _) in paths {
            if is_inside_path(&self.code, start) {
                continue;
            }
            let path: Vec<&str> = self.code[start..]
                .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == ':'))
                .next()
                .unwrap_or_default()
                .split("::")
                .filter(|segment| !segment.is_empty())
                .collect();
            if let Some(top) = absolute_top(&self.module, &path) {
                tops.push(top);
            }
        }
        tops
    }

    /// Whether the code names one of `crates`.
    fn names_any(&self, crates: &[&str]) -> bool {
        crates.iter().any(|name| {
            self.code
                .match_indices(name)
                .any(|(start, _)| !is_inside_path(&self.code, start))
        })
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Whether the match at `start` continues a longer identifier or path.
fn is_inside_path(code: &str, start: usize) -> bool {
    let before = code[..start].chars().next_back();
    before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == ':')
}

/// The top-level module a path written in `module` lands in, if the path
/// is relative to the crate.
fn absolute_top(module: &[String], path: &[&str]) -> Option<String> {
    let mut base: Vec<String> = module.to_vec();
    let mut rest = path;
    match rest.first() {
        Some(&"crate") => {
            base.clear();
            rest = &rest[1..];
        }
        Some(&"super") => {
            while rest.first() == Some(&"super") {
                base.pop()?;
                rest = &rest[1..];
            }
        }
        Some(_) | None => return None,
    }
    match base.first() {
        Some(top) => Some(top.clone()),
        None => rest.first().map(|segment| (*segment).to_owned()),
    }
}

/// Every `.rs` file under `dir`, recursively.
fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).expect("a readable source folder") {
        let path = entry.expect("a readable entry").path();
        if path.is_dir() {
            files.extend(rust_files(&path));
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
    files
}

/// The sources of the `src` folder of the crate at `crate_dir`.
fn sources(crate_dir: &Path) -> Vec<Source> {
    let src = crate_dir.join("src");
    rust_files(&src)
        .into_iter()
        .map(|path| {
            let relative = path
                .strip_prefix(&src)
                .expect("under src")
                .to_string_lossy()
                .replace('\\', "/");
            let mut module: Vec<String> = relative
                .trim_end_matches(".rs")
                .split('/')
                .map(str::to_owned)
                .collect();
            if module
                .last()
                .is_some_and(|last| last == "mod" || last == "lib")
            {
                module.pop();
            }
            let text = fs::read_to_string(&path).expect("a readable source");
            let before_tests = text.split(TESTS_START).next().unwrap_or_default();
            let code = before_tests
                .lines()
                .filter(|line| !line.trim_start().starts_with("//"))
                .collect::<Vec<_>>()
                .join("\n");
            Source {
                code,
                module,
                relative,
            }
        })
        .collect()
}

/// The `tuirs` crate's folder.
fn tuirs_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

// ========================================================================
// Tests
// ========================================================================

#[test]
fn test_modules_import_only_lower_layers() {
    let mut violations = Vec::new();
    for source in sources(&tuirs_dir()) {
        let Some(layer) = source.layer() else {
            continue;
        };
        for top in source.imported_tops() {
            let imported = LAYERS.iter().position(|candidate| *candidate == top);
            if imported.is_some_and(|imported| imported > layer) {
                violations.push(format!("{} imports from {top}", source.relative));
            }
        }
    }
    assert!(violations.is_empty(), "{violations:#?}");
}

#[test]
fn test_crossterm_is_named_only_under_backend() {
    let violations: Vec<String> = sources(&tuirs_dir())
        .into_iter()
        .filter(|source| source.names_any(&["crossterm::"]))
        .filter(|source| {
            source
                .module
                .first()
                .is_none_or(|top| top != TERMINAL_LAYER)
        })
        .map(|source| source.relative)
        .collect();
    assert!(violations.is_empty(), "{violations:#?}");
}

#[test]
fn test_tuirs_core_names_no_terminal_crate() {
    let core_dir = tuirs_dir().join("../tuirs-core");
    let violations: Vec<String> = sources(&core_dir)
        .into_iter()
        .filter(|source| source.names_any(&TERMINAL_CRATES))
        .map(|source| source.relative)
        .collect();
    assert!(violations.is_empty(), "{violations:#?}");
    let manifest = fs::read_to_string(core_dir.join("Cargo.toml")).expect("a readable manifest");
    for name in TERMINAL_CRATES {
        let crate_name = name.trim_end_matches("::");
        assert!(
            !manifest.contains(crate_name),
            "tuirs-core depends on {crate_name}"
        );
    }
}

#[test]
fn test_the_rules_catch_a_violation() {
    let module = vec!["backend".to_owned(), "input".to_owned()];
    assert_eq!(
        absolute_top(&module, &["crate", "widgets", "Picker"]),
        Some("widgets".into())
    );
    assert_eq!(
        absolute_top(&module, &["super", "error"]),
        Some("backend".into())
    );
    let source = Source {
        code: "use crossterm::event;".into(),
        module: vec!["app".into()],
        relative: "app/mod.rs".into(),
    };
    assert!(source.names_any(&["crossterm::"]));
}
