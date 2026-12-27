//! A unified diff rendered into styled text: changed lines on bands to the
//! right edge, with the words that changed inside them marked.

use std::ops::Range;
use std::sync::Arc;

use super::sanitize::{SanitizeOptions, sanitize_from};
use super::styled::{Line, Prefix, Span, Text};
use super::width::width;
use crate::style::{Role, Style, Theme};

// ========================================================================
// Constants
// ========================================================================

/// The most pairs of words compared to find what changed between two
/// lines; past it, all between their common ends counts as changed.
const MAX_WORD_PAIRS: usize = 10_000;

/// Two lines are versions of one when at least one part in this many of
/// the longer is unchanged; else marking words would mark nearly all.
const MIN_COMMON_PART: usize = 3;

/// The role of file headers and of notes, such as a missing final newline.
const HEADER_ROLE: Role = Role::Dim;

/// The role of hunk headers.
const HUNK_ROLE: Role = Role::Info;

/// The role of line numbers.
const NUMBER_ROLE: Role = Role::Dim;

// ========================================================================
// Data Structures
// ========================================================================

/// How [`render_diff`] renders.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub struct DiffOptions {
    /// Whether the lines before each file's hunks, its names among them,
    /// are left out, as where the app names the file itself.
    pub hides_file_headers: bool,
    /// How lines are numbered.
    pub numbers: DiffNumbers,
}

/// How the lines of a diff are numbered.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum DiffNumbers {
    /// Not at all.
    #[default]
    Hidden,
    /// In one column: a removed line by the old file, others by the new.
    Merged,
    /// In a column for the old file and one for the new.
    Split,
}

/// One line of a diff.
struct Row<'a> {
    /// The bytes of the words changed, in a line paired with another.
    changed: Vec<Range<usize>>,
    /// What the line is.
    kind: RowKind,
    /// Its number in the new file.
    new: Option<usize>,
    /// Its number in the old file.
    old: Option<usize>,
    /// Its text, without the diff's marker.
    text: &'a str,
}

/// What a line of a diff is.
#[derive(Clone, Copy, Eq, PartialEq)]
enum RowKind {
    /// A line only the new file has.
    Added,
    /// A line both files have.
    Context,
    /// A line about the files.
    Header,
    /// Where the next lines are in the files.
    Hunk,
    /// A remark on the line above.
    Note,
    /// A line only the old file has.
    Removed,
}

/// Where in the two files a hunk has got to.
struct Position {
    /// The next line of the new file.
    new: usize,
    /// The lines of the new file the hunk still promises.
    new_left: usize,
    /// The next line of the old file.
    old: usize,
    /// The lines of the old file the hunk still promises.
    old_left: usize,
}

// ========================================================================
// DiffOptions Implementations
// ========================================================================

impl DiffOptions {
    /// These options with lines numbered as `numbers` says.
    #[must_use]
    pub fn with_numbers(mut self, numbers: DiffNumbers) -> Self {
        self.numbers = numbers;
        self
    }

    /// These options with the file headers left out.
    #[must_use]
    pub fn without_file_headers(mut self) -> Self {
        self.hides_file_headers = true;
        self
    }
}

// ========================================================================
// Position Implementations
// ========================================================================

impl Position {
    /// The start of the hunk `header` opens, as `@@ -3,7 +3,9 @@ fn main`.
    fn from_header(header: &str) -> Option<Self> {
        let (old, rest) = header.strip_prefix("@@ -")?.split_once(" +")?;
        let (new, _) = rest.split_once(" @@")?;
        let (old, old_left) = parse_range(old)?;
        let (new, new_left) = parse_range(new)?;
        Some(Self {
            new,
            new_left,
            old,
            old_left,
        })
    }

    /// Whether the hunk promises more lines.
    fn is_open(&self) -> bool {
        self.new_left > 0 || self.old_left > 0
    }

    /// Takes the next line's number in the old file.
    fn take_old(&mut self) -> usize {
        let number = self.old;
        self.old = self.old.saturating_add(1);
        self.old_left = self.old_left.saturating_sub(1);
        number
    }

    /// Takes the next line's number in the new file.
    fn take_new(&mut self) -> usize {
        let number = self.new;
        self.new = self.new.saturating_add(1);
        self.new_left = self.new_left.saturating_sub(1);
        number
    }
}

// ========================================================================
// Row Implementations
// ========================================================================

impl<'a> Row<'a> {
    /// The row `line` is, at `position` in the open hunk, which it moves.
    /// A hunk whose header miscounts its lines, as a model's may, still
    /// reads: only a file header ends it.
    fn read(line: &'a str, position: &mut Option<Position>) -> Self {
        let row = |kind, text| Row {
            changed: Vec::new(),
            kind,
            new: None,
            old: None,
            text,
        };
        if line.starts_with("@@") {
            *position = Position::from_header(line);
            return row(RowKind::Hunk, line);
        }
        let in_hunk = position.as_ref().is_some_and(Position::is_open);
        let names_file = line.starts_with("--- ") || line.starts_with("+++ ");
        if line.starts_with("diff ") || (names_file && !in_hunk) {
            *position = None;
            return row(RowKind::Header, line);
        }
        let mut row = match line.chars().next() {
            Some('+') => row(RowKind::Added, &line[1..]),
            Some('-') => row(RowKind::Removed, &line[1..]),
            Some(' ') => row(RowKind::Context, &line[1..]),
            Some('\\') => row(RowKind::Note, line),
            // A blank line whose leading space was trimmed on the way here.
            None => row(RowKind::Context, line),
            Some(_) if in_hunk => row(RowKind::Context, line),
            Some(_) => row(RowKind::Header, line),
        };
        if let Some(position) = position {
            if matches!(row.kind, RowKind::Context | RowKind::Removed) {
                row.old = Some(position.take_old());
            }
            if matches!(row.kind, RowKind::Added | RowKind::Context) {
                row.new = Some(position.take_new());
            }
        }
        row
    }

    /// The row's numbers as `numbers` lays them out, in columns
    /// `number_width` wide, a blank after each.
    fn numbers(&self, numbers: DiffNumbers, number_width: usize) -> String {
        let column = |number: Option<usize>| match number {
            Some(number) => format!("{number:>number_width$} "),
            None => " ".repeat(number_width + 1),
        };
        match numbers {
            DiffNumbers::Hidden => String::new(),
            DiffNumbers::Merged => column(self.new.or(self.old)),
            DiffNumbers::Split => column(self.old) + &column(self.new),
        }
    }

    /// The row as a line in `theme`'s styles behind `numbers`, wrapping
    /// under its own text.
    fn line(&self, numbers: String, theme: &Theme) -> Line {
        let text = theme.style(Role::Text);
        let (marker, line_style, word_style) = match self.kind {
            RowKind::Added => (
                Some(Span::styled("+", theme.style(Role::Success))),
                text.patch(theme.style(Role::Added)),
                theme.style(Role::AddedWord),
            ),
            RowKind::Context => (Some(Span::raw(" ")), text, Style::new()),
            RowKind::Header | RowKind::Note => {
                (None, text.patch(theme.style(HEADER_ROLE)), Style::new())
            }
            RowKind::Hunk => (None, text.patch(theme.style(HUNK_ROLE)), Style::new()),
            RowKind::Removed => (
                Some(Span::styled("-", theme.style(Role::Error))),
                text.patch(theme.style(Role::Removed)),
                theme.style(Role::RemovedWord),
            ),
        };
        let prefix = marker.as_ref().map(|marker| {
            let indent = " ".repeat(width(&numbers) + marker.width());
            let numbers = Span::styled(numbers, theme.style(NUMBER_ROLE));
            Prefix::new(vec![numbers], vec![Span::raw(indent)])
        });
        let mut spans = Vec::from_iter(marker);
        let mut column = 0;
        let mut push = |range: Range<usize>, style: Style| {
            if range.is_empty() {
                return;
            }
            let options = SanitizeOptions::default();
            let (clean, end) = sanitize_from(&self.text[range], column, options);
            column = end;
            spans.push(Span::styled(clean.into_owned(), style));
        };
        let mut start = 0;
        for word in &self.changed {
            push(start..word.start, Style::new());
            push(word.clone(), word_style);
            start = word.end;
        }
        push(start..self.text.len(), Style::new());
        let mut line = Line::new(spans).with_style(line_style);
        line.prefix = prefix.map(Arc::new);
        match self.kind {
            RowKind::Added | RowKind::Removed => line.with_fill(line_style),
            RowKind::Context | RowKind::Header | RowKind::Hunk | RowKind::Note => line,
        }
    }
}

// ========================================================================
// Functions
// ========================================================================

/// `diff`, in the unified format `git diff` writes, in `theme`'s styles:
/// added and removed lines on [`Role::Added`] and [`Role::Removed`] bands
/// to the right edge, and in a line changed only in part, the words that
/// changed in [`Role::AddedWord`] and [`Role::RemovedWord`].
///
/// Lines without any header, as a snippet of `+` and `-` lines, render the
/// same, unnumbered. Numbers are a prefix, so a copy leaves them out. Tabs are expanded and control characters made visible.
pub fn render_diff(diff: &str, theme: &Theme, options: DiffOptions) -> Text {
    let mut position = None;
    let mut rows: Vec<Row<'_>> = diff
        .lines()
        .map(|line| Row::read(line, &mut position))
        .collect();
    mark_changed_words(&mut rows);
    let last_number = rows
        .iter()
        .flat_map(|row| [row.old, row.new])
        .flatten()
        .max();
    let number_width = last_number.map_or(0, |number| number.to_string().len());
    let numbers = match last_number {
        Some(_) => options.numbers,
        None => DiffNumbers::Hidden,
    };
    rows.retain(|row| !(options.hides_file_headers && row.kind == RowKind::Header));
    let lines = rows
        .iter()
        .map(|row| row.line(row.numbers(numbers, number_width), theme));
    Text::new(lines.collect())
}

/// A hunk header's range, `start,count` or `start` for one line.
fn parse_range(range: &str) -> Option<(usize, usize)> {
    match range.split_once(',') {
        Some((start, count)) => Some((start.parse().ok()?, count.parse().ok()?)),
        None => Some((range.parse().ok()?, 1)),
    }
}

/// Marks the words changed in each run of removed lines followed at once
/// by a run of added ones, the first line of one against the first of the
/// other, and so on.
fn mark_changed_words(rows: &mut [Row<'_>]) {
    let mut start = 0;
    while start < rows.len() {
        let run = |from: usize, kind| {
            let same = rows[from..].iter().take_while(|row| row.kind == kind);
            from + same.count()
        };
        let removed_end = run(start, RowKind::Removed);
        let added_end = run(removed_end, RowKind::Added);
        for (old, new) in (start..removed_end).zip(removed_end..added_end) {
            let (removed, added) = changed_words(rows[old].text, rows[new].text);
            rows[old].changed = removed;
            rows[new].changed = added;
        }
        start = added_end.max(start + 1);
    }
}

/// The bytes of the words of `old` and of `new` the other lacks; none when
/// the lines have too little in common to be versions of one.
fn changed_words(old: &str, new: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let (old_words, new_words) = (split_words(old), split_words(new));
    let same = |a: &Range<usize>, b: &Range<usize>| old[a.clone()] == new[b.clone()];
    let shorter = old_words.len().min(new_words.len());
    let head = (0..shorter)
        .take_while(|at| same(&old_words[*at], &new_words[*at]))
        .count();
    let tail = (0..shorter - head)
        .take_while(|back| {
            let (a, b) = (old_words.len() - 1 - back, new_words.len() - 1 - back);
            same(&old_words[a], &new_words[b])
        })
        .count();
    let old_middle = &old_words[head..old_words.len() - tail];
    let new_middle = &new_words[head..new_words.len() - tail];
    let (old_kept, new_kept) = common_words(old_middle, new_middle, same);
    let removed = join_unkept(old_middle, &old_kept);
    let added = join_unkept(new_middle, &new_kept);

    let ink = |text: &str| text.chars().filter(|c| !c.is_whitespace()).count();
    let changed_ink = |text: &str, ranges: &[Range<usize>]| -> usize {
        ranges.iter().map(|range| ink(&text[range.clone()])).sum()
    };
    let common = ink(old) - changed_ink(old, &removed);
    if common * MIN_COMMON_PART < ink(old).max(ink(new)) {
        return (Vec::new(), Vec::new());
    }
    (removed, added)
}

/// Whether each of `old`'s and each of `new`'s words is in their longest
/// common subsequence; none is when there are too many to compare.
fn common_words(
    old: &[Range<usize>],
    new: &[Range<usize>],
    same: impl Fn(&Range<usize>, &Range<usize>) -> bool,
) -> (Vec<bool>, Vec<bool>) {
    let mut kept = (vec![false; old.len()], vec![false; new.len()]);
    if old.len().saturating_mul(new.len()) > MAX_WORD_PAIRS {
        return kept;
    }
    // `longest[a][b]` is the length of the subsequence of what is left of
    // `old` from `a` and of `new` from `b`.
    let mut longest = vec![vec![0_usize; new.len() + 1]; old.len() + 1];
    for a in (0..old.len()).rev() {
        for b in (0..new.len()).rev() {
            longest[a][b] = match same(&old[a], &new[b]) {
                true => longest[a + 1][b + 1] + 1,
                false => longest[a + 1][b].max(longest[a][b + 1]),
            };
        }
    }
    let (mut a, mut b) = (0, 0);
    while a < old.len() && b < new.len() {
        if same(&old[a], &new[b]) {
            kept.0[a] = true;
            kept.1[b] = true;
            a += 1;
            b += 1;
        } else if longest[a + 1][b] >= longest[a][b + 1] {
            a += 1;
        } else {
            b += 1;
        }
    }
    kept
}

/// The bytes of the `words` not `kept`, neighbours joined.
fn join_unkept(words: &[Range<usize>], kept: &[bool]) -> Vec<Range<usize>> {
    let mut joined: Vec<Range<usize>> = Vec::new();
    for (word, _) in words.iter().zip(kept).filter(|(_, kept)| !**kept) {
        match joined.last_mut() {
            Some(last) if last.end == word.start => last.end = word.end,
            Some(_) | None => joined.push(word.clone()),
        }
    }
    joined
}

/// The bytes of each word of `text`, each run of blanks, and each other
/// character, in order and covering it all.
fn split_words(text: &str) -> Vec<Range<usize>> {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut words: Vec<Range<usize>> = Vec::new();
    let mut previous = None;
    for (start, c) in text.char_indices() {
        let end = start + c.len_utf8();
        let joins = previous.is_some_and(|previous: char| {
            (is_word(previous) && is_word(c)) || (previous.is_whitespace() && c.is_whitespace())
        });
        match words.last_mut() {
            Some(last) if joins => last.end = end,
            Some(_) | None => words.push(start..end),
        }
        previous = Some(c);
    }
    words
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::text::{WrapMode, wrap};

    const DIFF: &str = "\
diff --git a/lib.rs b/lib.rs
index 1..2 100644
--- a/lib.rs
+++ b/lib.rs
@@ -9,3 +9,4 @@ fn main() {
 let a = 1;
-let total = sum(a, b);
+let total = product(a, b);
+-- a rule
 done
\\ No newline at end of file
";

    fn render(diff: &str) -> Text {
        render_diff(diff, &Theme::dark(), DiffOptions::default())
    }

    /// Each line of `text` as drawn, on one row.
    fn rows(text: &Text) -> Vec<String> {
        let drawn = |line: &Line| {
            let prefix = line.prefix_spans(true).iter();
            let prefix: String = prefix.map(|span| span.content.as_ref()).collect();
            prefix + &line.plain()
        };
        text.lines.iter().map(drawn).collect()
    }

    /// The text of the spans of `line` in the style of `role`.
    fn marked(line: &Line, role: Role) -> Vec<&str> {
        let style = Theme::dark().style(role);
        let spans = line.spans.iter().filter(|span| span.style == style);
        spans.map(|span| span.content.as_ref()).collect()
    }

    #[test]
    fn test_changed_lines_are_banded_and_only_their_changed_words_marked() {
        let text = render(DIFF);
        let theme = Theme::dark();
        let fills: Vec<Option<Style>> = text.lines.iter().map(|line| line.fill).collect();
        let added = Some(theme.style(Role::Added));
        assert_eq!(
            fills[5..9],
            [None, Some(theme.style(Role::Removed)), added, added]
        );
        assert!(fills[..5].iter().chain(&fills[9..]).all(Option::is_none));
        assert_eq!(marked(&text.lines[6], Role::RemovedWord), ["sum"]);
        assert_eq!(marked(&text.lines[7], Role::AddedWord), ["product"]);
        assert_eq!(text.plain() + "\n", DIFF, "no text is lost");
    }

    #[test]
    fn test_line_numbers_follow_each_file_and_leave_headers_alone() {
        let options = DiffOptions::default().with_numbers(DiffNumbers::Split);
        let text = render_diff(DIFF, &Theme::dark(), options);
        assert_eq!(
            rows(&text)[4..],
            [
                "@@ -9,3 +9,4 @@ fn main() {",
                " 9  9  let a = 1;",
                "10    -let total = sum(a, b);",
                "   10 +let total = product(a, b);",
                "   11 +-- a rule",
                "11 12  done",
                "\\ No newline at end of file",
            ]
        );
    }

    #[test]
    fn test_merged_numbers_count_removed_lines_by_the_old_file() {
        let options = DiffOptions::default()
            .with_numbers(DiffNumbers::Merged)
            .without_file_headers();
        let text = render_diff(DIFF, &Theme::dark(), options);
        assert_eq!(
            rows(&text),
            [
                "@@ -9,3 +9,4 @@ fn main() {",
                " 9  let a = 1;",
                "10 -let total = sum(a, b);",
                "10 +let total = product(a, b);",
                "11 +-- a rule",
                "12  done",
                "\\ No newline at end of file",
            ]
        );
    }

    #[test]
    fn test_wrapped_change_goes_on_under_its_own_text() {
        let options = DiffOptions::default().with_numbers(DiffNumbers::Split);
        let text = render_diff("@@ -1 +1 @@\n-one two", &Theme::dark(), options);
        let layout = wrap(&text, 9, WrapMode::Word);
        let last = layout.rows().last().unwrap();
        assert_eq!((last.prefix, last.range.clone()), (5, 5..8));
    }

    #[test]
    fn test_removed_line_that_looks_like_a_file_header_is_a_change_inside_a_hunk() {
        let text = render("@@ -1,2 +1 @@\n--- a comment\n same\n--- a/next\n+++ b/next");
        let removed = Theme::dark().style(Role::Removed);
        let fills: Vec<bool> = text.lines.iter().map(|line| line.fill.is_some()).collect();
        assert_eq!(text.lines[1].fill, Some(removed));
        assert_eq!(
            fills,
            [false, true, false, false, false],
            "then a file header"
        );
    }

    #[test]
    fn test_changes_past_a_miscounted_hunk_or_without_one_are_still_banded() {
        for diff in ["@@ -1 +1 @@\n-a\n+b\n+c\n+d", "-a\n+b\n+c\n+d"] {
            let text = render(diff);
            let banded = text.lines.iter().filter(|line| line.fill.is_some());
            assert_eq!(banded.count(), 4, "{diff:?}");
        }
    }

    #[test]
    fn test_lines_with_little_in_common_mark_no_word() {
        let text = render("-let total = sum(a, b);\n+return Err(Missing);");
        assert_eq!(marked(&text.lines[0], Role::RemovedWord), [""; 0]);
        assert_eq!(marked(&text.lines[1], Role::AddedWord), [""; 0]);
    }

    #[test]
    fn test_two_changes_in_a_line_are_marked_apart() {
        let text = render("-call(alpha, middle, omega)\n+call(beta, middle, psi)");
        assert_eq!(
            marked(&text.lines[0], Role::RemovedWord),
            ["alpha", "omega"]
        );
        assert_eq!(marked(&text.lines[1], Role::AddedWord), ["beta", "psi"]);
    }

    #[test]
    fn test_tabs_after_a_marked_word_stop_where_the_lines_columns_do() {
        let text = render("-ab\tkept words\n+abc\tkept words");
        assert_eq!(text.lines[0].plain(), "-ab  kept words");
        assert_eq!(text.lines[1].plain(), "+abc kept words");
    }

    proptest! {
        #[test]
        fn test_any_diff_renders_every_line_of_it(
            diff in "([-+ @\\\\]{0,3}[a-c é(),]{0,8}\n){0,12}",
        ) {
            let text = render(&diff);
            let lines: Vec<&str> = diff.lines().collect();
            prop_assert_eq!(text.lines.len(), lines.len());
            for (rendered, line) in text.lines.iter().zip(lines) {
                let plain = rendered.plain();
                prop_assert_eq!(plain.trim_start(), line.trim_start());
            }
        }
    }
}
