//! [`Suggest`]: suggestions at the caret of a text input while a word that
//! starts with a [`Trigger`]'s mark is typed, as commands after `/` or
//! files after `@`, ranked by fuzzy score.
//!
//! It stands beside an editor rather than in it: offer it each input
//! first, tell it the text and caret after each, and draw it once the
//! editor has drawn. While it is open Up and Down move, Tab and Enter take
//! the suggestion, Escape closes it, and every other key is the editor's.

use std::cmp::Reverse;
use std::ops::Range;

use crate::geometry::{Point, Rect, Size};
use crate::input::Input;
use crate::key::{Key, KeyCode, Mods};
use crate::model::ListState;
use crate::model::fuzzy::{FuzzyMatch, highlight, score};
use crate::style::{Role, Theme};
use crate::text::width::width;
use crate::ui::{Frame, Response, WidgetId};

use super::popup::{Placement, Popup};
use super::text_field::{left_press, saturate};

// ========================================================================
// Constants
// ========================================================================

/// The most suggestions in sight at once.
const MOST_ROWS: u16 = 8;

/// The blank columns between a suggestion's label and its detail.
const DETAIL_GAP: u16 = 2;

/// The blank columns either side of a row.
const PAD: u16 = 1;

/// The child index of the popup's id under the widget's.
const POPUP_CHILD: usize = 0;

/// One row up and down.
const ROW_UP: isize = -1;
const ROW_DOWN: isize = 1;

// ========================================================================
// Data Structures
// ========================================================================

/// Something to put in place of the word being typed.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Suggestion {
    /// What is said about it, dimmed after the label.
    detail: String,
    /// What takes the word's place, the mark included.
    insert: String,
}

/// The suggestions offered for words starting with a mark.
#[derive(Clone, Copy, Debug)]
pub struct Trigger<'a> {
    /// Whether only a word that starts the text counts.
    at_start: bool,
    /// What is offered.
    items: &'a [Suggestion],
    /// The character such a word starts with.
    mark: char,
}

/// The suggestions open at the caret, if any.
#[derive(Clone, Debug)]
pub struct Suggest {
    /// Where the rows were last drawn, for the pointer.
    area: Rect,
    /// The start of the word Escape was pressed on, which stays closed.
    dismissed: Option<usize>,
    /// The widget's id.
    id: WidgetId,
    /// The suggestions matching the word, best first.
    matches: Vec<Match>,
    /// Whether a blank already follows the word.
    spaced: bool,
    /// The cursor and scroll over them.
    state: ListState,
    /// The bytes of the word being typed.
    word: Range<usize>,
}

/// A suggestion the word matches.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Match {
    /// How it matches.
    found: FuzzyMatch,
    /// The suggestion.
    suggestion: Suggestion,
}

/// What the suggestions did with an input.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum SuggestResponse {
    /// A suggestion was taken: put its text in place of the word.
    Accepted(Replacement),
    /// The input is the editor's.
    Ignored,
    /// The cursor moved, or the suggestions closed.
    Used,
}

/// A change to the text of the editor.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Replacement {
    /// The bytes replaced.
    pub range: Range<usize>,
    /// What goes there.
    pub text: String,
}

// ========================================================================
// Suggest Implementations
// ========================================================================

impl Suggest {
    /// Closed suggestions.
    pub fn new(id: WidgetId) -> Self {
        Self {
            area: Rect::default(),
            dismissed: None,
            id,
            matches: Vec::new(),
            spaced: false,
            state: ListState::new(0),
            word: 0..0,
        }
    }

    /// Whether any suggestion shows.
    pub fn is_open(&self) -> bool {
        !self.matches.is_empty()
    }

    /// Closes them until the text changes.
    pub fn close(&mut self) {
        self.matches.clear();
    }

    /// Looks for what `triggers` offer for the word before `caret` in
    /// `text`; call it after each change to either. A word typed out in full
    /// needs no help and closes them.
    pub fn update(&mut self, text: &str, caret: usize, triggers: &[Trigger<'_>]) {
        let Some((word, trigger)) = word_at(text, caret, triggers) else {
            self.dismissed = None;
            self.close();
            return;
        };
        if self.dismissed == Some(word.start) {
            return;
        }
        self.dismissed = None;
        let typed = &text[word.clone()];
        let is_whole = trigger.items.iter().any(|item| item.insert == typed);
        let matches = match is_whole {
            true => Vec::new(),
            false => matching(&typed[trigger.mark.len_utf8()..], trigger.items),
        };
        if word != self.word || matches != self.matches {
            self.state = ListState::new(matches.len());
        }
        self.matches = matches;
        self.spaced = text.len() > caret;
        self.word = word;
    }

    /// Offers `input` to the open suggestions, before the editor sees it.
    pub fn handle(&mut self, input: &Input) -> SuggestResponse {
        if !self.is_open() {
            return SuggestResponse::Ignored;
        }
        match input {
            Input::Key(key) => self.press_key(*key),
            Input::PointerButton(button) => match left_press(button, self.area) {
                Some(point) => {
                    let row = self.state.scroll() + usize::from(point.y);
                    self.accept(row)
                }
                None => SuggestResponse::Ignored,
            },
            Input::Wheel(wheel) if self.area.contains(wheel.position) => {
                self.state.scroll_by(isize::from(wheel.rows));
                SuggestResponse::Used
            }
            _ => SuggestResponse::Ignored,
        }
    }

    /// Draws the suggestions in a popup by the caret, last drawn at `caret`,
    /// below it or above where only there they fit. Clicks on them reach the
    /// widget `editor`.
    pub fn draw(&mut self, frame: &mut Frame<'_>, caret: Point, editor: WidgetId, theme: &Theme) {
        self.area = Rect::default();
        if !self.is_open() {
            return;
        }
        let rows = saturate(self.matches.len()).min(MOST_ROWS);
        let label = self.widest(|suggestion| &suggestion.insert);
        let detail = match self.widest(|suggestion| &suggestion.detail) {
            0 => 0,
            columns => columns.saturating_add(DETAIL_GAP),
        };
        let columns = label.saturating_add(detail).saturating_add(2 * PAD);
        let mut popup = Popup::new(
            self.id.child(POPUP_CHILD),
            Placement::Below(caret),
            Size::new(columns, rows),
        );
        self.area = popup.show(frame, theme, |frame, area| {
            self.draw_rows(frame, area, label, theme);
            frame.focus().register(editor, area);
            area
        });
    }

    /// Draws the rows in sight, the details lined up past `label` columns.
    fn draw_rows(&mut self, frame: &mut Frame<'_>, area: Rect, label: u16, theme: &Theme) {
        self.state.set_visible(usize::from(area.height));
        for (y, row) in (area.y..area.bottom()).zip(self.state.visible_rows()) {
            let Match { found, suggestion } = &self.matches[row];
            let line = Rect::new(area.x, y, area.width, 1);
            frame.patch_style(line, theme.style(Role::CodeBlock));
            let (_, rest) = line.split_left(PAD);
            let mark = usize::from(!suggestion.insert.is_empty());
            let positions: Vec<usize> = found.positions.iter().map(|at| at + mark).collect();
            let shown = highlight(
                &suggestion.insert,
                &positions,
                theme.style(Role::Text).patch(theme.style(Role::CodeBlock)),
                theme
                    .style(Role::Accent)
                    .patch(theme.style(Role::CodeBlock)),
            );
            frame.draw_line(rest, &shown);
            let (_, rest) = rest.split_left(label.saturating_add(DETAIL_GAP));
            let dim = theme.style(Role::CodeBlock).patch(theme.style(Role::Dim));
            frame.draw_str(rest, &suggestion.detail, dim);
            if row == self.state.cursor() {
                frame.patch_style(line, theme.style(Role::Selection));
            }
        }
    }

    /// The columns of the widest text `part` picks from a match.
    fn widest(&self, part: impl Fn(&Suggestion) -> &str) -> u16 {
        let widths = self
            .matches
            .iter()
            .map(|found| width(part(&found.suggestion)));
        saturate(widths.max().unwrap_or(0))
    }

    /// Carries out `key` on the open suggestions.
    fn press_key(&mut self, key: Key) -> SuggestResponse {
        let delta = match (key.code, key.mods) {
            (KeyCode::Tab | KeyCode::Enter, Mods::NONE) => return self.accept(self.state.cursor()),
            (KeyCode::Escape, Mods::NONE) => {
                self.dismissed = Some(self.word.start);
                self.close();
                return SuggestResponse::Used;
            }
            (KeyCode::Up, Mods::NONE) | (KeyCode::Char('p'), Mods::CTRL) => ROW_UP,
            (KeyCode::Down, Mods::NONE) | (KeyCode::Char('n'), Mods::CTRL) => ROW_DOWN,
            _ => return SuggestResponse::Ignored,
        };
        let last = self.matches.len() - 1;
        let row = match self.state.cursor().checked_add_signed(delta) {
            None => last,
            Some(row) if row > last => 0,
            Some(row) => row,
        };
        self.state.set_cursor(row);
        SuggestResponse::Used
    }

    /// Takes the suggestion in `row` and closes.
    fn accept(&mut self, row: usize) -> SuggestResponse {
        let Some(taken) = self.matches.get(row) else {
            return SuggestResponse::Ignored;
        };
        let mut text = taken.suggestion.insert.clone();
        if !self.spaced {
            text.push(' ');
        }
        let range = self.word.clone();
        self.close();
        SuggestResponse::Accepted(Replacement { range, text })
    }
}

// ========================================================================
// SuggestResponse Implementations
// ========================================================================

impl Response for SuggestResponse {
    fn is_ignored(&self) -> bool {
        *self == Self::Ignored
    }
}

// ========================================================================
// Suggestion Implementations
// ========================================================================

impl Suggestion {
    /// Offers `insert`, its trigger's mark included: `/help`, `@src/lib.rs`.
    pub fn new(insert: impl Into<String>) -> Self {
        Self {
            detail: String::new(),
            insert: insert.into(),
        }
    }

    /// This suggestion with `detail` said about it.
    #[must_use]
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }
}

// ========================================================================
// Trigger Implementations
// ========================================================================

impl<'a> Trigger<'a> {
    /// Offers `items` for a word starting with `mark`, anywhere.
    pub const fn new(mark: char, items: &'a [Suggestion]) -> Self {
        Self {
            at_start: false,
            items,
            mark,
        }
    }

    /// This trigger only for a word that starts the text, as a command.
    #[must_use]
    pub const fn at_start(mut self) -> Self {
        self.at_start = true;
        self
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The bytes of the word before `caret` in `text`, and the trigger it is
/// for; none when `caret` is inside a word.
fn word_at<'t, 'a>(
    text: &str,
    caret: usize,
    triggers: &'t [Trigger<'a>],
) -> Option<(Range<usize>, &'t Trigger<'a>)> {
    let (before, after) = text.split_at_checked(caret)?;
    if after.starts_with(|c: char| !c.is_whitespace()) {
        return None;
    }
    let start = before
        .rfind(char::is_whitespace)
        .and_then(|at| Some(at + before[at..].chars().next()?.len_utf8()))
        .unwrap_or(0);
    let trigger = triggers.iter().find(|trigger| {
        before[start..].starts_with(trigger.mark) && (start == 0 || !trigger.at_start)
    })?;
    Some((start..caret, trigger))
}

/// The suggestions of `items` whose text after the mark matches `query`,
/// best first; all of them, in order, while nothing is typed.
fn matching(query: &str, items: &[Suggestion]) -> Vec<Match> {
    let mut matches: Vec<Match> = items
        .iter()
        .filter_map(|suggestion| {
            let mut rest = suggestion.insert.chars();
            rest.next();
            Some(Match {
                found: score(query, rest.as_str())?,
                suggestion: suggestion.clone(),
            })
        })
        .collect();
    if !query.is_empty() {
        matches.sort_by_key(|found| Reverse(found.found.score));
    }
    matches
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    const COMMANDS: [&str; 3] = ["/clear", "/compact", "/help"];

    fn items(inserts: &[&str]) -> Vec<Suggestion> {
        inserts
            .iter()
            .map(|insert| Suggestion::new(*insert))
            .collect()
    }

    fn offered(suggest: &Suggest) -> Vec<&str> {
        let matches = suggest.matches.iter();
        matches
            .map(|found| found.suggestion.insert.as_str())
            .collect()
    }

    fn press(suggest: &mut Suggest, code: KeyCode) -> SuggestResponse {
        suggest.handle(&Input::Key(Key::new(code, Mods::NONE)))
    }

    #[test]
    fn test_a_mark_opens_and_typing_narrows_until_the_word_is_whole() {
        let items = items(&COMMANDS);
        let triggers = [Trigger::new('/', &items).at_start()];
        let mut suggest = Suggest::new(WidgetId::new("suggest"));
        suggest.update("/", 1, &triggers);
        assert_eq!(offered(&suggest), COMMANDS);
        suggest.update("/co", 3, &triggers);
        assert_eq!(offered(&suggest), ["/compact"]);
        suggest.update("/compact", 8, &triggers);
        assert!(!suggest.is_open(), "Enter now belongs to the editor");
    }

    #[test]
    fn test_only_a_word_with_the_mark_first_and_the_caret_last_counts() {
        let commands = items(&COMMANDS);
        let files = items(&["@été.rs"]);
        let triggers = [
            Trigger::new('/', &commands).at_start(),
            Trigger::new('@', &files),
        ];
        let opens = |text: &str, caret| {
            let mut suggest = Suggest::new(WidgetId::new("suggest"));
            suggest.update(text, caret, &triggers);
            suggest.is_open().then_some(suggest.word)
        };
        assert_eq!(opens("read /", 6), None, "not at the start");
        assert_eq!(opens("a@b", 3), None, "an address");
        assert_eq!(opens("/clear", 2), None, "inside a word");
        assert_eq!(opens("read\u{3000}@é", 10), Some(7..10));
        assert_eq!(opens("@ and more", 1), Some(0..1));
    }

    #[test]
    fn test_taking_one_replaces_the_word_and_moving_wraps() {
        let items = items(&COMMANDS);
        let triggers = [Trigger::new('/', &items)];
        let mut suggest = Suggest::new(WidgetId::new("suggest"));
        suggest.update("so /", 4, &triggers);
        press(&mut suggest, KeyCode::Up);
        let taken = press(&mut suggest, KeyCode::Tab);
        assert_eq!(
            taken,
            SuggestResponse::Accepted(Replacement {
                range: 3..4,
                text: "/help ".into(),
            })
        );
        assert!(press(&mut suggest, KeyCode::Enter).is_ignored());
    }

    #[test]
    fn test_escape_keeps_the_word_closed_but_not_the_next() {
        let items = items(&COMMANDS);
        let triggers = [Trigger::new('/', &items)];
        let mut suggest = Suggest::new(WidgetId::new("suggest"));
        suggest.update("/", 1, &triggers);
        assert_eq!(press(&mut suggest, KeyCode::Escape), SuggestResponse::Used);
        suggest.update("/c", 2, &triggers);
        assert!(!suggest.is_open());
        suggest.update("/c /", 4, &triggers);
        assert!(suggest.is_open());
    }

    #[test]
    fn test_an_update_with_nothing_new_keeps_the_cursor() {
        let items = items(&COMMANDS);
        let triggers = [Trigger::new('/', &items)];
        let mut suggest = Suggest::new(WidgetId::new("suggest"));
        suggest.update("/", 1, &triggers);
        press(&mut suggest, KeyCode::Down);
        suggest.update("/", 1, &triggers);
        assert_eq!(suggest.state.cursor(), 1);
    }
}
