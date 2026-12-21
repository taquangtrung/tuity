//! [`Picker`]: a query field over a list of the app's items, filtered and
//! ranked by fuzzy score as the query is typed; the app lends it the items
//! as a [`PickerSource`] for each call.

use std::cmp::Reverse;
use std::sync::{Arc, LazyLock};

use crate::geometry::Rect;
use crate::key::{Key, KeyCode, Keymap, Mods, Resolution};
use crate::model::ListState;
use crate::model::fuzzy::{highlight, score};
use crate::style::{Role, Theme};

use super::actions::{EditAction, ListAction};
use super::bindings::Bindings;
use super::text_field::{TextField, TextResponse, left_press};
use crate::backend::Input;
use crate::ui::{EventCx, Frame, Lent, Response, Widget, WidgetId};

// ========================================================================
// Constants
// ========================================================================

/// The rows the query field takes above the list.
const QUERY_ROWS: u16 = 1;

/// The child index of the query field's id under the picker's.
const QUERY_CHILD: usize = 0;

/// The blank cells between a row's label and its detail.
const DETAIL_GAP: u16 = 2;

/// One row up.
const ROW_UP: isize = -1;

/// One row down.
const ROW_DOWN: isize = 1;

/// One page up.
const PAGE_UP: isize = -1;

/// One page down.
const PAGE_DOWN: isize = 1;

/// The keymap a picker without one of its own uses.
static DEFAULT_KEYMAP: LazyLock<Keymap<ListAction>> = LazyLock::new(Picker::default_keymap);

// ========================================================================
// Data Structures
// ========================================================================

/// A fuzzy picker: a query field and the source items matching it, best
/// first, with a cursor on one. Enter reports the source index of the item
/// under the cursor.
#[derive(Clone, Debug)]
pub struct Picker {
    /// The query field.
    field: TextField,
    /// The picker's id.
    id: WidgetId,
    /// The app's keymap for the list, or [`Picker::default_keymap`], and
    /// the sequence begun on it.
    keys: Bindings<ListAction>,
    /// The cursor and scroll over the matches.
    list: ListState,
    /// The area the list was last drawn into, for the pointer.
    list_area: Rect,
    /// The source items matching the query, best first.
    matches: Vec<Match>,
    /// What the matches were filtered from, or `None` before the first
    /// filtering.
    filtered: Option<FilterKey>,
}

/// What a picker's matches were last filtered from: when the query, the
/// source's generation, and its length are all the same, the matches still
/// hold and are not scored again.
#[derive(Clone, Debug, Eq, PartialEq)]
struct FilterKey {
    /// The source's [`PickerSource::generation`].
    generation: u64,
    /// The source's length.
    len: usize,
    /// The query.
    query: String,
}

/// A source item matching a picker's query.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Match {
    /// Its source index.
    index: usize,
    /// Its matched characters, for highlighting.
    positions: Vec<usize>,
}

/// What a picker did with an input.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum PickerResponse {
    /// Escape was pressed.
    Cancelled,
    /// Enter chose the source item at this index.
    Chosen(usize),
    /// The input was not for the picker.
    Ignored,
    /// The query changed or the cursor moved.
    Used,
}

// ========================================================================
// Traits
// ========================================================================

/// The items a [`Picker`] chooses from, by index.
pub trait PickerSource {
    /// How many items there are.
    fn len(&self) -> usize;

    /// Whether there are no items.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The text the query is matched against and the row shows.
    fn label(&self, index: usize) -> &str;

    /// Dim text shown after the label, or `None`.
    fn detail(&self, _index: usize) -> Option<&str> {
        None
    }

    /// A number that changes whenever the labels change. The picker keeps
    /// its matches until the query, this, or [`len`](Self::len) changes,
    /// so any change that keeps the length, an item changed in place or
    /// one removed as another is added, must return a new generation, say
    /// by counting its changes. The default, always 0, suits only a source
    /// that is append-only or whose every change alters its length.
    fn generation(&self) -> u64 {
        0
    }
}

// ========================================================================
// Picker Implementations
// ========================================================================

impl Picker {
    /// A picker with an empty query.
    pub fn new(id: WidgetId) -> Self {
        Self {
            field: TextField::new(id.child(QUERY_CHILD)),
            id,
            keys: Bindings::new(),
            list: ListState::new(0),
            list_area: Rect::default(),
            matches: Vec::new(),
            filtered: None,
        }
    }

    /// The list keys a picker binds unless given a keymap: Up and `C-p`,
    /// Down and `C-n`, PageUp, PageDown, Enter to choose, and Escape to
    /// cancel. Every other key goes to the query field. A copy, for the
    /// app to change and hand to [`Picker::keymap`].
    pub fn default_keymap() -> Keymap<ListAction> {
        let plain = |code| Key::new(code, Mods::NONE);
        let ctrl = |c| Key::new(KeyCode::Char(c), Mods::CTRL);
        Keymap::from_iter([
            (plain(KeyCode::Escape), ListAction::Cancel),
            (plain(KeyCode::Enter), ListAction::Choose),
            (plain(KeyCode::Up), ListAction::Up),
            (ctrl('p'), ListAction::Up),
            (plain(KeyCode::Down), ListAction::Down),
            (ctrl('n'), ListAction::Down),
            (plain(KeyCode::PageUp), ListAction::PageUp),
            (plain(KeyCode::PageDown), ListAction::PageDown),
        ])
    }

    /// This picker running the list actions `keymap` binds instead of those
    /// of [`Picker::default_keymap`].
    #[must_use]
    pub fn keymap(mut self, keymap: Arc<Keymap<ListAction>>) -> Self {
        self.set_keymap(Some(keymap));
        self
    }

    /// Runs the list actions `keymap` binds from now on, or those of
    /// [`Picker::default_keymap`] when `None`. A keymap other than the one
    /// the picker runs forgets any sequence begun on it.
    pub fn set_keymap(&mut self, keymap: Option<Arc<Keymap<ListAction>>>) {
        self.keys.set(keymap);
    }

    /// This picker's query field running the actions `keymap` binds, as
    /// [`TextField::keymap`] does; the list's keys come first.
    #[must_use]
    pub fn query_keymap(mut self, keymap: Arc<Keymap<EditAction>>) -> Self {
        self.set_query_keymap(Some(keymap));
        self
    }

    /// Runs the query actions `keymap` binds from now on, or those of
    /// [`TextField::default_keymap`] when `None`.
    pub fn set_query_keymap(&mut self, keymap: Option<Arc<Keymap<EditAction>>>) {
        self.field.set_keymap(keymap);
    }

    /// This picker lent `source`, the items it picks from, for one call.
    pub fn lend<'a, S: PickerSource>(&'a mut self, source: &'a S) -> Lent<'a, Self, &'a S> {
        Lent::new(self, source)
    }

    /// The rows it needs over `source`: the query row and a row per item
    /// matching the query.
    pub fn rows(&self, source: &impl PickerSource) -> usize {
        let matching = match self.filtered.as_ref() == Some(&self.filter_key(source)) {
            true => self.matches.len(),
            false => (0..source.len())
                .filter(|&index| score(self.query(), source.label(index)).is_some())
                .count(),
        };
        usize::from(QUERY_ROWS) + matching
    }

    /// The query typed.
    pub fn query(&self) -> &str {
        self.field.value()
    }

    /// Reacts to `input` over the items of `source`.
    fn handle_with<S: PickerSource>(
        &mut self,
        source: &S,
        input: &Input,
        cx: &mut EventCx<'_>,
    ) -> PickerResponse {
        self.refilter(source);
        match input {
            Input::Key(key) => self.press_key(source, *key, cx),
            Input::PointerButton(button) => match left_press(button, self.list_area) {
                Some(point) => {
                    let row = self.list.scroll() + usize::from(point.y);
                    match row < self.matches.len() {
                        true => {
                            self.list.set_cursor(row);
                            PickerResponse::Used
                        }
                        false => PickerResponse::Ignored,
                    }
                }
                None => self.edit_query(source, input, cx),
            },
            Input::Wheel(wheel) if wheel.rows != 0 && self.list_area.contains(wheel.position) => {
                self.list.scroll_by(isize::from(wheel.rows));
                PickerResponse::Used
            }
            Input::Paste(_) => self.edit_query(source, input, cx),
            Input::FocusGained
            | Input::FocusLost
            | Input::PointerMoved(_)
            | Input::Resized(_)
            | Input::Wheel(_) => PickerResponse::Ignored,
        }
    }

    /// Draws the query and the matches of `source` into `area`.
    fn draw_with<S: PickerSource>(
        &mut self,
        source: &S,
        frame: &mut Frame<'_>,
        area: Rect,
        theme: &Theme,
    ) {
        self.refilter(source);
        frame.focus().register(self.id, area);
        let (query_area, list_area) = area.split_top(QUERY_ROWS);
        self.field.render(frame, query_area, theme);
        self.list_area = list_area;
        self.list.set_visible(usize::from(list_area.height));
        let style = theme.style(Role::Text);
        frame.fill(list_area, style);
        let rows = self.list.visible_rows();
        for (y, row) in (list_area.y..list_area.bottom()).zip(rows) {
            let found = &self.matches[row];
            let index = found.index;
            let line = highlight(
                source.label(index),
                &found.positions,
                style,
                theme.style(Role::Accent),
            );
            let row_area = Rect::new(list_area.x, y, list_area.width, 1);
            let used = frame.draw_line(row_area, &line);
            if let Some(detail) = source.detail(index) {
                let x = list_area.x + used + DETAIL_GAP;
                let width = list_area.right().saturating_sub(x);
                frame.draw_str(Rect::new(x, y, width, 1), detail, theme.style(Role::Dim));
            }
            if row == self.list.cursor() {
                frame.patch_style(row_area, theme.style(Role::Selection));
            }
        }
    }

    /// Hands `input` to the query field, filtering again when the query
    /// changed.
    fn edit_query<S: PickerSource>(
        &mut self,
        source: &S,
        input: &Input,
        cx: &mut EventCx<'_>,
    ) -> PickerResponse {
        match self.field.handle(input, cx) {
            TextResponse::Changed => {
                self.refilter(source);
                PickerResponse::Used
            }
            TextResponse::Moved => PickerResponse::Used,
            TextResponse::Ignored | TextResponse::Submitted => PickerResponse::Ignored,
        }
    }

    /// Carries out the list action `key` is bound to, or hands the key to
    /// the query field when it is bound to nothing. A key beginning a bound
    /// sequence waits for the next; when the sequence fails, its keys go to
    /// the query field in order.
    fn press_key<S: PickerSource>(
        &mut self,
        source: &S,
        key: Key,
        cx: &mut EventCx<'_>,
    ) -> PickerResponse {
        let press = self.keys.press(&DEFAULT_KEYMAP, key);
        let mut replayed = PickerResponse::Ignored;
        for earlier in press.abandoned {
            if self.edit_query(source, &Input::Key(earlier), cx) == PickerResponse::Used {
                replayed = PickerResponse::Used;
            }
        }
        let response = match press.resolution {
            Resolution::Matched(action) => self.run_list(action),
            Resolution::Cancelled | Resolution::Pending => PickerResponse::Used,
            Resolution::NoMatch => self.edit_query(source, &Input::Key(key), cx),
        };
        match response {
            PickerResponse::Ignored => replayed,
            PickerResponse::Cancelled | PickerResponse::Chosen(_) | PickerResponse::Used => {
                response
            }
        }
    }

    /// Carries out the list `action`.
    fn run_list(&mut self, action: ListAction) -> PickerResponse {
        match action {
            ListAction::Cancel => return PickerResponse::Cancelled,
            ListAction::Choose => {
                return self
                    .matches
                    .get(self.list.cursor())
                    .map_or(PickerResponse::Ignored, |found| {
                        PickerResponse::Chosen(found.index)
                    });
            }
            ListAction::Down => self.list.move_cursor(ROW_DOWN),
            ListAction::End => self.list.set_cursor(usize::MAX),
            ListAction::Home => self.list.set_cursor(0),
            ListAction::PageDown => self.list.page(PAGE_DOWN),
            ListAction::PageUp => self.list.page(PAGE_UP),
            ListAction::Up => self.list.move_cursor(ROW_UP),
        }
        PickerResponse::Used
    }

    /// What the matches of `source` for the query would be filtered from.
    fn filter_key<S: PickerSource>(&self, source: &S) -> FilterKey {
        FilterKey {
            generation: source.generation(),
            len: source.len(),
            query: self.query().to_owned(),
        }
    }

    /// Matches the query against `source` again, best first and in source
    /// order among equals, keeping the cursor on the item it was on when
    /// that item still matches and putting it on the best match otherwise.
    /// Does nothing when neither the query nor the source changed since the
    /// last time.
    fn refilter<S: PickerSource>(&mut self, source: &S) {
        let key = self.filter_key(source);
        if self.filtered.as_ref() == Some(&key) {
            return;
        }
        let current = self
            .matches
            .get(self.list.cursor())
            .map(|found| found.index);
        let mut scored: Vec<(i32, Match)> = (0..source.len())
            .filter_map(|index| {
                score(&key.query, source.label(index)).map(|found| {
                    let positions = found.positions;
                    (found.score, Match { index, positions })
                })
            })
            .collect();
        scored.sort_by_key(|(points, found)| (Reverse(*points), found.index));
        self.matches = scored.into_iter().map(|(_, found)| found).collect();
        self.filtered = Some(key);
        self.list.set_count(self.matches.len());
        let row = current
            .and_then(|item| self.matches.iter().position(|found| found.index == item))
            .unwrap_or_default();
        self.list.set_cursor(row);
    }
}

impl<S: PickerSource> Widget for Lent<'_, Picker, &S> {
    type Response = PickerResponse;
    type Output = ();

    fn id(&self) -> WidgetId {
        self.widget.id
    }

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) -> PickerResponse {
        self.widget.handle_with(self.model, input, cx)
    }

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        self.widget.draw_with(self.model, frame, area, theme);
    }

    fn measure(&self, _width: u16, _theme: &Theme) -> usize {
        self.widget.rows(self.model)
    }

    fn set_focused(&mut self, focused: bool) {
        self.widget.field.set_focused(focused);
        self.widget.keys.set_focused(focused);
    }

    fn is_focused(&self) -> bool {
        self.widget.field.is_focused()
    }
}

// ========================================================================
// PickerResponse Implementations
// ========================================================================

impl Response for PickerResponse {
    fn is_ignored(&self) -> bool {
        *self == Self::Ignored
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::time::Instant;

    use crate::geometry::{Point, Size};
    use crate::key::Key;

    use super::*;
    use crate::testing::draw_widget;
    use crate::ui::{EventState, FocusTree};

    /// Items named by fixed strings.
    struct Names(Vec<&'static str>);

    impl PickerSource for Names {
        fn len(&self) -> usize {
            self.0.len()
        }

        fn label(&self, index: usize) -> &str {
            self.0[index]
        }
    }

    /// Items named by fixed strings that count the labels read and report
    /// a generation the test sets.
    struct Counted {
        /// The generation reported.
        generation: Cell<u64>,
        /// The labels read so far.
        reads: Cell<usize>,
        /// The labels.
        names: Vec<&'static str>,
    }

    impl PickerSource for Counted {
        fn len(&self) -> usize {
            self.names.len()
        }

        fn label(&self, index: usize) -> &str {
            self.reads.set(self.reads.get() + 1);
            self.names[index]
        }

        fn generation(&self) -> u64 {
            self.generation.get()
        }
    }

    /// The labels `source` reads for one draw of `picker` in `size`.
    fn reads_for_draw(picker: &mut Picker, source: &Counted, size: Size) -> usize {
        source.reads.set(0);
        draw_widget(&mut picker.lend(source), size, &Theme::default());
        source.reads.get()
    }

    fn key(picker: &mut Picker, source: &Names, notation: &str) -> PickerResponse {
        let mut state = EventState::new(Instant::now(), Size::new(80, 24));
        let mut focus = FocusTree::new();
        let mut cx = EventCx::new(&mut state, &mut focus);
        let input = Input::Key(notation.parse::<Key>().unwrap());
        picker.lend(source).handle(&input, &mut cx)
    }

    fn type_query(picker: &mut Picker, source: &Names, query: &str) {
        for c in query.chars() {
            key(picker, source, &c.to_string());
        }
    }

    fn rows(picker: &mut Picker, source: &Names, size: Size) -> Vec<String> {
        let buffer = draw_widget(&mut picker.lend(source), size, &Theme::default());
        (0..size.height)
            .map(|y| buffer.row_text(y).trim_end().to_owned())
            .collect()
    }

    #[test]
    fn test_typing_filters_and_ranks_rows_by_fuzzy_score() {
        let source = Names(vec!["xaxbxc", "abc", "zzz"]);
        let mut picker = Picker::new(WidgetId::new("picker"));
        type_query(&mut picker, &source, "abc");
        let shown = rows(&mut picker, &source, Size::new(10, 4));
        assert_eq!(shown, ["abc", "abc", "xaxbxc", ""]);
    }

    #[test]
    fn test_matched_characters_are_drawn_in_the_accent_style() {
        let theme = Theme::default();
        let source = Names(vec!["ab", "xb"]);
        let mut picker = Picker::new(WidgetId::new("picker"));
        type_query(&mut picker, &source, "b");
        let buffer = draw_widget(&mut picker.lend(&source), Size::new(10, 3), &theme);
        let style = |x| buffer.get(Point::new(x, 2)).unwrap().style;
        assert_eq!(style(1), theme.style(Role::Accent));
        assert_eq!(style(0), theme.style(Role::Text));
    }

    #[test]
    fn test_a_match_on_an_accented_letter_keeps_its_combining_mark() {
        let source = Names(vec!["cafe\u{301}x"]);
        let mut picker = Picker::new(WidgetId::new("picker"));
        type_query(&mut picker, &source, "e");
        let shown = rows(&mut picker, &source, Size::new(10, 2));
        assert_eq!(shown, ["e", "cafe\u{301}x"]);
    }

    #[test]
    fn test_cursor_stays_on_the_same_item_when_the_filter_narrows_around_it() {
        let source = Names(vec!["kiwi", "lemon", "melon", "lime"]);
        let mut picker = Picker::new(WidgetId::new("picker"));
        rows(&mut picker, &source, Size::new(10, 5));
        key(&mut picker, &source, "<down>");
        key(&mut picker, &source, "<down>");
        type_query(&mut picker, &source, "m");
        assert_eq!(rows(&mut picker, &source, Size::new(10, 5))[1], "melon");
        assert_eq!(key(&mut picker, &source, "<cr>"), PickerResponse::Chosen(2));
    }

    #[test]
    fn test_enter_reports_the_chosen_source_index_not_the_filtered_row() {
        let source = Names(vec!["zeta", "alpha"]);
        let mut picker = Picker::new(WidgetId::new("picker"));
        type_query(&mut picker, &source, "alp");
        assert_eq!(key(&mut picker, &source, "<cr>"), PickerResponse::Chosen(1));
    }

    #[test]
    fn test_escape_cancels_instead_of_editing_the_query() {
        let source = Names(vec!["zeta"]);
        let mut picker = Picker::new(WidgetId::new("picker"));
        assert_eq!(
            key(&mut picker, &source, "<esc>"),
            PickerResponse::Cancelled
        );
    }

    #[test]
    fn test_a_second_draw_with_nothing_changed_reads_only_the_drawn_labels() {
        let source = Counted {
            generation: Cell::new(0),
            reads: Cell::new(0),
            names: vec!["apple", "apricot", "banana", "avocado", "cherry"],
        };
        let mut picker = Picker::new(WidgetId::new("picker"));
        let size = Size::new(10, 3);
        let drawn = usize::from(size.height - QUERY_ROWS);
        let all = source.names.len();
        assert_eq!(reads_for_draw(&mut picker, &source, size), all + drawn);
        assert_eq!(reads_for_draw(&mut picker, &source, size), drawn);
        source.generation.set(1);
        assert_eq!(
            reads_for_draw(&mut picker, &source, size),
            all + drawn,
            "a new generation filters again"
        );
    }

    #[test]
    fn test_a_source_changing_length_without_a_generation_is_filtered_again() {
        let mut picker = Picker::new(WidgetId::new("picker"));
        let size = Size::new(10, 4);
        assert_eq!(rows(&mut picker, &Names(vec!["a"]), size)[1], "a");
        let grown = Names(vec!["a", "b"]);
        assert_eq!(rows(&mut picker, &grown, size)[2], "b");
        assert_eq!(picker.lend(&grown).measure(10, &Theme::default()), 3);
    }

    #[test]
    fn test_rebinding_down_off_ctrl_n_leaves_it_to_the_query() {
        let source = Names(vec!["one", "two"]);
        let mut keymap = Picker::default_keymap();
        keymap.rebind_notation("M-j", ListAction::Down).unwrap();
        keymap.bind_notation("<home>", ListAction::Home).unwrap();
        let mut picker = Picker::new(WidgetId::new("picker")).keymap(Arc::new(keymap));
        rows(&mut picker, &source, Size::new(10, 3));
        assert_eq!(key(&mut picker, &source, "C-n"), PickerResponse::Ignored);
        assert_eq!(key(&mut picker, &source, "<down>"), PickerResponse::Ignored);
        assert_eq!(key(&mut picker, &source, "M-j"), PickerResponse::Used);
        assert_eq!(key(&mut picker, &source, "<cr>"), PickerResponse::Chosen(1));
        key(&mut picker, &source, "<home>");
        assert_eq!(key(&mut picker, &source, "<cr>"), PickerResponse::Chosen(0));
    }
}
