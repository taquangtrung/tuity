//! [`TextField`]: a one-line editor over a [`LineEdit`], scrolled sideways
//! to keep the caret in sight, and [`TextResponse`], what it and the
//! [`TextArea`](super::TextArea) answer.

use std::borrow::Cow;

use tuirs_core::cell::{Cursor, CursorShape};
use tuirs_core::geometry::{Point, Rect};
use tuirs_core::key::{Key, KeyCode, Mods};
use tuirs_core::line_edit::{Edit, LineEdit};
use tuirs_core::text::width::{clusters, width};

use crate::app::{EventCx, Frame, Response, Role, Theme, Widget, WidgetId};
use crate::backend::{ButtonInput, Input, PointerButton};

// ========================================================================
// Constants
// ========================================================================

/// What a masked field draws for each cluster: one cell wide.
const MASK: &str = "\u{2022}";

/// The rows a text field takes.
const FIELD_ROWS: u16 = 1;

// ========================================================================
// Data Structures
// ========================================================================

/// A one-line text input. The app owns the value: it arrives by
/// [`TextField::set_value`] and every change leaves as
/// [`TextResponse::Changed`]; only the caret, selection, and scroll stay.
#[derive(Clone, Debug)]
pub struct TextField {
    /// The area last drawn into, for placing the caret on a click.
    area: Rect,
    /// The text, caret, and selection.
    edit: LineEdit,
    /// Whether the field has the keyboard.
    focused: bool,
    /// The field's id.
    id: WidgetId,
    /// Whether each cluster is drawn as a bullet, as for a password.
    mask: bool,
    /// The first cell of the text in sight.
    scroll: usize,
}

/// What a text field or text area did with an input.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum TextResponse {
    /// The value changed; read it with `value`.
    Changed,
    /// The input was not for the editor.
    Ignored,
    /// Only the caret or the selection moved.
    Moved,
    /// Enter was pressed in a text field.
    Submitted,
}

// ========================================================================
// TextField Implementations
// ========================================================================

impl TextField {
    /// An empty field.
    pub fn new(id: WidgetId) -> Self {
        Self {
            area: Rect::default(),
            edit: LineEdit::with_text(""),
            focused: false,
            id,
            mask: false,
            scroll: 0,
        }
    }

    /// This field drawing each cluster as a bullet when `mask`.
    pub fn masked(mut self, mask: bool) -> Self {
        self.mask = mask;
        self
    }

    /// Sets the value from the app, keeping the caret where it was when it
    /// still fits and pulling it back to the end when it does not.
    pub fn set_value(&mut self, value: &str) {
        replace_value(&mut self.edit, value);
    }

    /// The value.
    pub fn value(&self) -> &str {
        self.edit.text()
    }

    /// Draws the field into the top row of `area` without registering it
    /// as a tab stop, for a widget the field is part of.
    pub(super) fn render(&mut self, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        let row = Rect::new(area.x, area.y, area.width, area.height.min(FIELD_ROWS));
        self.area = row;
        let style = theme.style(Role::Text);
        frame.fill(row, style);
        let cells = usize::from(row.width);
        let caret = self.column(self.edit.caret());
        let shown = self.shown();
        let scroll = scroll_to_caret(self.scroll, caret, width(&shown), cells);
        let (start, pad) = first_cluster_at(&shown, scroll);
        let text_area = Rect::new(row.x + saturate(pad), row.y, row.width, row.height);
        frame.draw_str(text_area, &shown[start..], style);
        self.scroll = scroll;
        if let Some(range) = self.edit.selection() {
            let from = self.column(range.start).max(scroll) - scroll;
            let to = self
                .column(range.end)
                .min(scroll + cells)
                .saturating_sub(scroll);
            let selected = Rect::new(
                row.x + saturate(from),
                row.y,
                saturate(to.saturating_sub(from)),
                row.height,
            );
            frame.patch_style(selected, theme.style(Role::Selection));
        }
        if self.focused {
            frame.set_cursor(Some(Cursor {
                position: Point::new(row.x + saturate(caret - scroll), row.y),
                shape: CursorShape::Bar,
            }));
        }
    }

    /// The text as drawn: bullets when masked.
    fn shown(&self) -> Cow<'_, str> {
        match self.mask {
            true => Cow::Owned(MASK.repeat(clusters(self.edit.text()).count())),
            false => Cow::Borrowed(self.edit.text()),
        }
    }

    /// The cell column, from the text's start, of byte offset `offset`.
    fn column(&self, offset: usize) -> usize {
        let before = &self.edit.text()[..offset];
        match self.mask {
            true => clusters(before).count(),
            false => width(before),
        }
    }

    /// The byte offset drawn at cell column `column` from the text's start.
    fn offset_at(&self, column: usize) -> usize {
        let text = self.edit.text();
        match self.mask {
            true => clusters(text)
                .nth(column)
                .map_or(text.len(), |cluster| cluster.offset),
            false => self.edit.offset_at_cells(column),
        }
    }
}

impl Widget for TextField {
    type Response = TextResponse;
    type Output = ();

    fn id(&self) -> WidgetId {
        self.id
    }

    fn handle(&mut self, input: &Input, _cx: &mut EventCx<'_>) -> TextResponse {
        match input {
            Input::Key(key) if key.code == KeyCode::Enter && key.mods.is_empty() => {
                TextResponse::Submitted
            }
            Input::Key(key) => {
                edit_key(&mut self.edit, *key).map_or(TextResponse::Ignored, response_of)
            }
            Input::Paste(text) => response_of(self.edit.insert(text)),
            Input::PointerButton(button) => match left_press(button, self.area) {
                Some(point) => {
                    let offset = self.offset_at(self.scroll + usize::from(point.x));
                    response_of(self.edit.move_to(offset, false))
                }
                None => TextResponse::Ignored,
            },
            Input::FocusGained
            | Input::FocusLost
            | Input::PointerMoved(_)
            | Input::Resized(_)
            | Input::Wheel(_) => TextResponse::Ignored,
        }
    }

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        frame.focus().register(self.id, area);
        self.render(frame, area, theme);
    }

    fn measure(&self, _width: u16, _theme: &Theme) -> usize {
        usize::from(FIELD_ROWS)
    }

    fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    fn is_focused(&self) -> bool {
        self.focused
    }
}

// ========================================================================
// TextResponse Implementations
// ========================================================================

impl Response for TextResponse {
    fn is_ignored(&self) -> bool {
        *self == Self::Ignored
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Carries out on `edit` the editing `key` both editors share, or `None`
/// when it is not one of them.
pub(super) fn edit_key(edit: &mut LineEdit, key: Key) -> Option<Edit> {
    let mods = key.mods;
    let plain = mods.is_empty();
    let shift = mods == Mods::SHIFT;
    let ctrl = mods == Mods::CTRL;
    let alt = mods == Mods::ALT;
    let caret = edit.caret();
    let done = match key.code {
        KeyCode::Char(c) if plain || shift => edit.type_char(c),
        KeyCode::Char('a') if ctrl => edit.move_to(edit.line_start(caret), false),
        KeyCode::Char('b') if ctrl => edit.move_left(false),
        KeyCode::Char('d') if ctrl => edit.delete_forward(),
        KeyCode::Char('e') if ctrl => edit.move_to(edit.line_end(caret), false),
        KeyCode::Char('f') if ctrl => edit.move_right(false),
        KeyCode::Char('h') if ctrl => edit.delete_backward(),
        KeyCode::Char('k') if ctrl => edit.kill_to_end(),
        KeyCode::Char('u') if ctrl => edit.kill_to_start(),
        KeyCode::Char('w') if ctrl => edit.kill_word_backward(),
        KeyCode::Char('y') if ctrl => edit.yank(),
        KeyCode::Char('z') if ctrl => edit.undo(),
        KeyCode::Char('z') if mods == Mods::CTRL | Mods::SHIFT => edit.redo(),
        KeyCode::Char('b') if alt => edit.move_word_left(false),
        KeyCode::Char('d') if alt => edit.kill_word_forward(),
        KeyCode::Char('f') if alt => edit.move_word_right(false),
        KeyCode::Char('y') if alt => edit.yank_pop(),
        KeyCode::Backspace if plain => edit.delete_backward(),
        KeyCode::Backspace if ctrl || alt => edit.kill_word_backward(),
        KeyCode::Delete if plain => edit.delete_forward(),
        KeyCode::Home if plain || shift => edit.move_to(edit.line_start(caret), shift),
        KeyCode::End if plain || shift => edit.move_to(edit.line_end(caret), shift),
        KeyCode::Left if plain || shift => edit.move_left(shift),
        KeyCode::Right if plain || shift => edit.move_right(shift),
        KeyCode::Left if ctrl => edit.move_word_left(false),
        KeyCode::Right if ctrl => edit.move_word_right(false),
        _ => return None,
    };
    Some(done)
}

/// What an editor answers for the edit `done`.
pub(super) fn response_of(done: Edit) -> TextResponse {
    match done {
        Edit::Changed => TextResponse::Changed,
        Edit::Moved => TextResponse::Moved,
    }
}

/// Replaces the text of `edit` with `value`, the app's: a caret at the
/// end stays at the end, any other stays where it was when it still fits
/// and goes to the end otherwise. The same value leaves `edit` alone, undo
/// included.
pub(super) fn replace_value(edit: &mut LineEdit, value: &str) {
    if edit.text() == value {
        return;
    }
    let caret = match edit.caret() == edit.text().len() {
        true => usize::MAX,
        false => edit.caret(),
    };
    edit.set_text(value);
    let text = edit.text();
    let mut caret = caret.min(text.len());
    while !text.is_char_boundary(caret) {
        caret -= 1;
    }
    edit.move_to(caret, false);
}

/// Where a left press of `button` inside `area` landed, relative to the
/// area's top left; `None` for any other button input.
pub(super) fn left_press(button: &ButtonInput, area: Rect) -> Option<Point> {
    let pressed = button.pressed && button.button == PointerButton::Left;
    (pressed && area.contains(button.position))
        .then(|| Point::new(button.position.x - area.x, button.position.y - area.y))
}

/// `value` as a cell count, held to what a `u16` holds.
pub(super) fn saturate(value: usize) -> u16 {
    u16::try_from(value).unwrap_or(u16::MAX)
}

/// The first cell (or row) in sight of `cells` when the caret is on cell
/// `caret` and can go as far as cell `last`: `scroll`, moved just enough
/// to bring the caret in sight, and back so no cell past `last` shows.
pub(super) fn scroll_to_caret(scroll: usize, caret: usize, last: usize, cells: usize) -> usize {
    if cells == 0 {
        return 0;
    }
    let scroll = scroll.min((last + 1).saturating_sub(cells));
    match (caret < scroll, caret >= scroll + cells) {
        (true, _) => caret,
        (false, true) => caret + 1 - cells,
        (false, false) => scroll,
    }
}

/// The byte offset of the first cluster of `text` starting at or past
/// cell `cells`, and the blank cells before it (one when a wide cluster
/// straddles `cells`).
fn first_cluster_at(text: &str, cells: usize) -> (usize, usize) {
    let mut column = 0;
    for cluster in clusters(text) {
        if column >= cells {
            return (cluster.offset, column - cells);
        }
        column += cluster.width;
    }
    (text.len(), 0)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use tuirs_core::geometry::{Point, Size};
    use tuirs_core::key::{Key, Mods};

    use super::*;
    use crate::app::{EventState, FocusTree};
    use crate::backend::{ButtonInput, PointerButton};
    use crate::testing::draw_widget;

    fn send(field: &mut TextField, input: Input) -> TextResponse {
        let mut state = EventState::new(Instant::now(), Size::new(80, 24));
        let mut focus = FocusTree::new();
        let mut cx = EventCx::new(&mut state, &mut focus);
        field.handle(&input, &mut cx)
    }

    fn key(field: &mut TextField, notation: &str) -> TextResponse {
        send(field, Input::Key(notation.parse::<Key>().unwrap()))
    }

    fn cursor_at(field: &mut TextField, size: Size) -> Option<Point> {
        let buffer = draw_widget(field, size, &Theme::default());
        buffer.cursor().map(|cursor| cursor.position)
    }

    #[test]
    fn test_caret_cell_is_right_after_a_wide_cluster() {
        let mut field = TextField::new(WidgetId::new("field"));
        field.set_focused(true);
        field.set_value("a日b");
        key(&mut field, "<left>");
        assert_eq!(
            cursor_at(&mut field, Size::new(10, 1)),
            Some(Point::new(3, 0))
        );
    }

    #[test]
    fn test_masked_caret_counts_one_bullet_per_cluster() {
        let mut field = TextField::new(WidgetId::new("field")).masked(true);
        field.set_focused(true);
        field.set_value("日本");
        assert_eq!(
            cursor_at(&mut field, Size::new(10, 1)),
            Some(Point::new(2, 0))
        );
    }

    #[test]
    fn test_caret_is_hidden_without_focus() {
        let mut field = TextField::new(WidgetId::new("field"));
        field.set_value("abc");
        assert_eq!(cursor_at(&mut field, Size::new(10, 1)), None);
    }

    #[test]
    fn test_long_text_scrolls_so_the_caret_stays_in_sight() {
        let mut field = TextField::new(WidgetId::new("field"));
        field.set_focused(true);
        field.set_value("abcdefghij");
        let buffer = draw_widget(&mut field, Size::new(5, 1), &Theme::default());
        assert_eq!(buffer.cursor().map(|c| c.position), Some(Point::new(4, 0)));
        assert_eq!(buffer.row_text(0), "ghij ");
    }

    #[test]
    fn test_paste_with_newlines_strips_them_in_a_field() {
        let mut field = TextField::new(WidgetId::new("field"));
        let response = send(&mut field, Input::Paste("a\nb".to_owned()));
        assert_eq!(response, TextResponse::Changed);
        assert_eq!(field.value(), "ab");
    }

    #[test]
    fn test_enter_submits() {
        let mut field = TextField::new(WidgetId::new("field"));
        assert_eq!(key(&mut field, "<cr>"), TextResponse::Submitted);
    }

    #[test]
    fn test_value_prop_change_from_the_app_resets_the_caret_into_range() {
        let mut field = TextField::new(WidgetId::new("field"));
        field.set_focused(true);
        field.set_value("abcdefghij");
        draw_widget(&mut field, Size::new(5, 1), &Theme::default());
        field.set_value("ab");
        let buffer = draw_widget(&mut field, Size::new(5, 1), &Theme::default());
        assert_eq!(buffer.cursor().map(|c| c.position), Some(Point::new(2, 0)));
        assert_eq!(buffer.row_text(0), "ab   ");
    }

    #[test]
    fn test_value_prop_change_keeps_a_caret_that_still_fits() {
        let mut field = TextField::new(WidgetId::new("field"));
        field.set_value("hello");
        key(&mut field, "<home>");
        key(&mut field, "<right>");
        field.set_value("hey");
        key(&mut field, "X");
        assert_eq!(field.value(), "hXey");
    }

    #[test]
    fn test_click_places_the_caret_under_the_pointer() {
        let mut field = TextField::new(WidgetId::new("field"));
        field.set_value("日本語");
        draw_widget(&mut field, Size::new(10, 1), &Theme::default());
        let click = Input::PointerButton(ButtonInput {
            button: PointerButton::Left,
            mods: Mods::NONE,
            position: Point::new(3, 0),
            pressed: true,
        });
        assert_eq!(send(&mut field, click), TextResponse::Moved);
        key(&mut field, "X");
        assert_eq!(field.value(), "日X本語");
    }

    #[test]
    fn test_kill_word_then_undo_restores_the_text() {
        let mut field = TextField::new(WidgetId::new("field"));
        field.set_value("one two");
        assert_eq!(key(&mut field, "C-w"), TextResponse::Changed);
        assert_eq!(field.value(), "one ");
        key(&mut field, "C-z");
        assert_eq!(field.value(), "one two");
    }
}
