//! [`Picker`]: a query field over a list of the app's items, filtered and
//! ranked by fuzzy score as the query is typed; the app lends it the items
//! as a [`PickerSource`] for each call.

use std::cmp::Reverse;

use tuirs_core::fuzzy::{highlight, score};
use tuirs_core::geometry::Rect;
use tuirs_core::key::{KeyCode, Mods};
use tuirs_core::list::ListState;

use super::text_field::{TextField, TextResponse, left_press};
use crate::app::{EventCx, Frame, Lent, Response, Role, Theme, Widget, WidgetId};
use crate::backend::Input;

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
    /// The cursor and scroll over the matches.
    list: ListState,
    /// The area the list was last drawn into, for the pointer.
    list_area: Rect,
    /// The source indices matching the query, best first.
    matches: Vec<usize>,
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
            list: ListState::new(0),
            list_area: Rect::default(),
            matches: Vec::new(),
        }
    }

    /// This picker lent `source`, the items it picks from, for one call.
    pub fn lend<'a, S: PickerSource>(&'a mut self, source: &'a S) -> Lent<'a, Self, &'a S> {
        Lent::new(self, source)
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
            Input::Key(key) => {
                let plain = key.mods.is_empty();
                let ctrl = key.mods == Mods::CTRL;
                match key.code {
                    KeyCode::Escape if plain => PickerResponse::Cancelled,
                    KeyCode::Enter if plain => self
                        .matches
                        .get(self.list.cursor())
                        .map_or(PickerResponse::Ignored, |&index| {
                            PickerResponse::Chosen(index)
                        }),
                    KeyCode::Up if plain => self.move_cursor(ROW_UP),
                    KeyCode::Char('p') if ctrl => self.move_cursor(ROW_UP),
                    KeyCode::Down if plain => self.move_cursor(ROW_DOWN),
                    KeyCode::Char('n') if ctrl => self.move_cursor(ROW_DOWN),
                    KeyCode::PageUp if plain => {
                        self.list.page(PAGE_UP);
                        PickerResponse::Used
                    }
                    KeyCode::PageDown if plain => {
                        self.list.page(PAGE_DOWN);
                        PickerResponse::Used
                    }
                    _ => self.edit_query(source, input, cx),
                }
            }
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
            Input::Wheel(wheel) if self.list_area.contains(wheel.position) => {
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
        let query = self.field.value();
        let rows = self.list.visible_rows();
        for (y, row) in (list_area.y..list_area.bottom()).zip(rows) {
            let index = self.matches[row];
            let label = source.label(index);
            let positions = score(query, label).map(|found| found.positions);
            let line = highlight(
                label,
                &positions.unwrap_or_default(),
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

    /// Moves the cursor `delta` rows.
    fn move_cursor(&mut self, delta: isize) -> PickerResponse {
        self.list.move_cursor(delta);
        PickerResponse::Used
    }

    /// Matches the query against `source` again, best first and in source
    /// order among equals, keeping the cursor on the item it was on when
    /// that item still matches and putting it on the best match otherwise.
    fn refilter<S: PickerSource>(&mut self, source: &S) {
        let current = self.matches.get(self.list.cursor()).copied();
        let query = self.field.value();
        let mut scored: Vec<(i32, usize)> = (0..source.len())
            .filter_map(|index| score(query, source.label(index)).map(|found| (found.score, index)))
            .collect();
        scored.sort_by_key(|&(points, index)| (Reverse(points), index));
        self.matches = scored.into_iter().map(|(_, index)| index).collect();
        self.list.set_count(self.matches.len());
        let row = current
            .and_then(|item| self.matches.iter().position(|&index| index == item))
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
        let query = self.widget.query();
        let matching = (0..self.model.len())
            .filter(|&index| score(query, self.model.label(index)).is_some())
            .count();
        usize::from(QUERY_ROWS) + matching
    }

    fn set_focused(&mut self, focused: bool) {
        self.widget.field.set_focused(focused);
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
    use std::time::Instant;

    use tuirs_core::geometry::{Point, Size};
    use tuirs_core::key::Key;

    use super::*;
    use crate::app::{EventState, FocusTree};
    use crate::testing::draw_widget;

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
}
