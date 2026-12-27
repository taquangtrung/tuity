//! Highlighted code outside Markdown. `text_area` draws one key typed into
//! an area of 10, 200, and 2,000 lines of Rust, at its last line (`end`) and
//! its first (`start`), or a new line begun at its top (`newline`), against
//! the same key in a `plain` area. `diff` renders a diff of 100 and 2,000
//! lines, as one hunk or as many: `plain`, and `highlighted` as when only
//! the width changed, so each hunk was highlighted before.

use std::fmt::Write;
use std::hint::black_box;
use std::sync::Arc;

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use tuity::geometry::Size;
use tuity::style::Theme;
use tuity::testing::draw_widget;
use tuity::text::{DiffOptions, SyntaxHighlighter, render_diff, render_diff_highlighted};
use tuity::ui::WidgetId;
use tuity::widgets::TextArea;

// ========================================================================
// Constants
// ========================================================================

/// The size the text area is drawn at.
const SIZE: Size = Size::new(100, 20);

/// The lines of the values typed into.
const AREA_LINES: [usize; 3] = [10, 200, 2_000];

/// The changed functions of the diffs, of five lines each.
const DIFF_CHANGES: [usize; 2] = [20, 400];

/// The changes in one hunk of a diff of many.
const HUNK_CHANGES: usize = 4;

/// The language of the code.
const LANGUAGE: &str = "rust";

/// The most lines typed above the code, more than the texts a highlighter
/// remembers, so none is met again before it is forgotten.
const NEW_LINES: usize = 40;

// ========================================================================
// Data Structures
// ========================================================================

/// Where a key is typed.
#[derive(Clone, Copy, Debug)]
enum Place {
    /// At the end of the last line.
    End,
    /// As a new line above the first.
    Newline,
    /// At the start of the first line.
    Start,
}

// ========================================================================
// Functions
// ========================================================================

/// `lines` lines of code, no two the same.
fn code_of(lines: usize) -> String {
    let line =
        |index| format!("let a{index} = source.lines().filter(|line| line.len() > {index});");
    (0..lines).map(line).collect::<Vec<_>>().join("\n")
}

/// `code` after the `key`th key typed at `place`, a text not seen before.
fn typed(code: &str, place: Place, key: usize) -> String {
    match place {
        Place::End => format!("{code} {key}"),
        Place::Newline => "\n".repeat(key % NEW_LINES) + code,
        Place::Start => format!("{key} {code}"),
    }
}

/// A diff of `changes` functions, a hunk for every `per_hunk` of them.
fn diff_of(changes: usize, per_hunk: usize) -> String {
    let mut diff = String::from("--- a/lib.rs\n+++ b/lib.rs\n");
    for change in 0..changes {
        if change % per_hunk == 0 {
            let line = change * per_hunk + 1;
            let _ = writeln!(diff, "@@ -{line},9 +{line},9 @@");
        }
        let _ = write!(
            diff,
            " /// Step {change}.\n fn step_{change}(source: &str) -> usize {{\n\
             -    source.lines().count()\n+    source.lines().count() + {change}\n }}\n"
        );
    }
    diff
}

/// Types a key into text areas and draws them, plain and highlighted.
fn text_area(criterion: &mut Criterion) {
    let theme = Theme::dark();
    let highlighter = Arc::new(SyntaxHighlighter::new());
    let mut group = criterion.benchmark_group("text_area");
    for lines in AREA_LINES {
        let code = code_of(lines);
        for (name, place, is_highlighted) in [
            ("plain", Place::End, false),
            ("end", Place::End, true),
            ("start", Place::Start, true),
            ("newline", Place::Newline, true),
        ] {
            let mut area = TextArea::new(WidgetId::new("area")).max_rows(SIZE.height);
            if is_highlighted {
                area = area.highlight(Arc::clone(&highlighter), LANGUAGE);
            }
            let mut key = 0;
            group.bench_function(BenchmarkId::new(name, lines), |bench| {
                bench.iter(|| {
                    key += 1;
                    area.set_value(&typed(&code, place, key));
                    black_box(draw_widget(&mut area, SIZE, &theme));
                });
            });
        }
    }
    group.finish();
}

/// Renders diffs of one hunk and of many, plain and highlighted.
fn diff(criterion: &mut Criterion) {
    let theme = Theme::dark();
    let options = DiffOptions::default();
    let mut group = criterion.benchmark_group("diff");
    for changes in DIFF_CHANGES {
        for (hunks, per_hunk) in [("one_hunk", changes), ("hunks", HUNK_CHANGES)] {
            let diff = diff_of(changes, per_hunk);
            let highlighter = SyntaxHighlighter::new();
            let plain = BenchmarkId::new(format!("plain/{hunks}"), changes);
            group.bench_function(plain, |bench| {
                bench.iter(|| black_box(render_diff(&diff, &theme, options)));
            });
            let highlighted = BenchmarkId::new(format!("highlighted/{hunks}"), changes);
            group.bench_function(highlighted, |bench| {
                bench.iter(|| {
                    let text = render_diff_highlighted(&diff, None, &theme, options, &highlighter);
                    black_box(text)
                });
            });
        }
    }
    group.finish();
}

criterion_group!(benches, text_area, diff);
criterion_main!(benches);
