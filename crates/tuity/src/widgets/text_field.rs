//! [`TextField`]: a one-line editor over a [`LineEdit`], scrolled sideways
//! to keep the caret in sight, and [`TextResponse`], what it and the
//! [`TextArea`](super::TextArea) answer.

use std::borrow::Cow;
use std::ops::Range;
use std::sync::{Arc, LazyLock};

use crate::cell::{Cursor, CursorShape};
use crate::geometry::{Point, Rect};
use crate::key::{Key, KeyCode, Keymap, Mods, Resolution};
use crate::model::{Case, Edit, LineEdit};
use crate::style::{Role, Theme};
use crate::text::width::{clusters, width};

use crate::input::{ButtonInput, Input, PointerButton, PointerMove};
use crate::ui::{Effect, EventCx, Frame, Response, Widget, WidgetId};

use super::actions::EditAction;
use super::bindings::Bindings;

// ========================================================================
// Constants
// ========================================================================

/// What a masked field draws for each cluster: one cell wide.
const MASK: &str = "\u{2022}";

/// The rows a text field takes.
const FIELD_ROWS: u16 = 1;

/// The click count of a double click, which selects a word.
pub(super) const DOUBLE_CLICK: u8 = 2;

/// The click count of a single click, which places the caret.
const SINGLE_CLICK: u8 = 1;

/// The keymap a field without one of its own uses.
static DEFAULT_KEYMAP: LazyLock<Keymap<EditAction>> = LazyLock::new(TextField::default_keymap);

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
    /// The cell the caret was last drawn in, if it showed.
    caret_cell: Option<Point>,
    /// Whether a left press in the field is held, so moves select.
    dragging: bool,
    /// The text, caret, and selection.
    edit: LineEdit,
    /// Whether the field has the keyboard.
    focused: bool,
    /// The field's id.
    id: WidgetId,
    /// The app's keymap, or [`TextField::default_keymap`], and the
    /// sequence begun on it.
    keys: Bindings<EditAction>,
    /// Whether each cluster is drawn as a bullet, as for a password.
    mask: bool,
    /// The hint drawn in [`Role::Placeholder`] while the value is empty.
    placeholder: String,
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
    /// The key bound to [`EditAction::Submit`] was pressed: Enter, in a
    /// text field. The value may have changed with it, as the characters
    /// of a sequence the key broke off are typed first; compare `value` with
    /// the app's copy.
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
            caret_cell: None,
            dragging: false,
            edit: LineEdit::with_text(""),
            focused: false,
            id,
            keys: Bindings::new(),
            mask: false,
            placeholder: String::new(),
            scroll: 0,
        }
    }

    /// This field showing `hint` in [`Role::Placeholder`] while its value
    /// is empty, as "Search..." in a search box.
    #[must_use]
    pub fn placeholder(mut self, hint: impl Into<String>) -> Self {
        self.placeholder = hint.into();
        self
    }

    /// Shows `hint` while the value is empty from now on, as
    /// [`TextField::placeholder`] does.
    pub fn set_placeholder(&mut self, hint: &str) {
        if self.placeholder != hint {
            hint.clone_into(&mut self.placeholder);
        }
    }

    /// The keys a field binds unless given a keymap, and Enter to submit.
    /// A copy, for the app to change and hand to [`TextField::keymap`].
    ///
    /// - Moves: the arrows, Home, End, `C-a`, `C-e`, `C-b`, `C-f`, and by
    ///   word `C-<left>`, `C-<right>`, `M-b`, `M-f`; Shift with an arrow,
    ///   Home, or End selects.
    /// - Deletes: Backspace, Delete, `C-h`, `C-d`.
    /// - Kills: `C-k`, `C-u`, `C-w`, `C-<bs>`, `M-<bs>`, `M-d`; yanks:
    ///   `C-y`, `M-y`.
    /// - Undo `C-z`, redo `C-S-z`.
    pub fn default_keymap() -> Keymap<EditAction> {
        let submit = (Key::new(KeyCode::Enter, Mods::NONE), EditAction::Submit);
        edit_bindings().into_iter().chain([submit]).collect()
    }

    /// This field running the actions `keymap` binds instead of those of
    /// [`TextField::default_keymap`].
    #[must_use]
    pub fn keymap(mut self, keymap: Arc<Keymap<EditAction>>) -> Self {
        self.set_keymap(Some(keymap));
        self
    }

    /// Runs the actions `keymap` binds from now on, or those of
    /// [`TextField::default_keymap`] when `None`. A keymap other than the
    /// one the field runs forgets any sequence begun on it.
    pub fn set_keymap(&mut self, keymap: Option<Arc<Keymap<EditAction>>>) {
        self.keys.set(keymap);
    }

    /// This field drawing each cluster as a bullet when `mask`, as for a
    /// password; a masked field's kills stay out of the kill ring, so no
    /// other field can yank the secret.
    #[must_use]
    pub fn masked(mut self, mask: bool) -> Self {
        self.set_masked(mask);
        self
    }

    /// Draws each cluster as a bullet from now on when `mask`, and keeps
    /// the kills out of the kill ring, as [`TextField::masked`] does.
    pub fn set_masked(&mut self, mask: bool) {
        self.mask = mask;
        self.edit.set_secret(mask);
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

    /// The byte offset of the caret in the value.
    pub fn caret(&self) -> usize {
        self.edit.caret()
    }

    /// The cell the caret was last drawn in, or `None` when it did not
    /// show, as without the keyboard.
    pub fn caret_cell(&self) -> Option<Point> {
        self.caret_cell
    }

    /// Puts `text` in place of the bytes `range` of the value, the caret
    /// after it, as one change the user can undo.
    ///
    /// # Panics
    ///
    /// When `range` is not on character boundaries of the value.
    pub fn replace(&mut self, range: Range<usize>, text: &str) {
        self.edit.move_to(range.start, false);
        self.edit.move_to(range.end, true);
        self.edit.insert(text);
    }

    /// Draws the field into the top row of `area` without registering it
    /// as a tab stop, for a widget the field is part of.
    pub(super) fn render(&mut self, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        let row = Rect::new(area.x, area.y, area.width, area.height.min(FIELD_ROWS));
        self.area = row;
        let style = theme.style(Role::Text);
        frame.fill(row, style);
        if self.edit.text().is_empty() {
            frame.draw_str(row, &self.placeholder, theme.style(Role::Placeholder));
        }
        let cells = usize::from(row.width);
        let caret = self.column(self.edit.caret());
        let shown = self.shown();
        let scroll = scroll_to_caret(self.scroll, caret, width(&shown), cells);
        let (start, pad) = first_cluster_at(&shown, scroll);
        let pad = saturate(pad);
        let text_area = Rect::new(
            row.x + pad,
            row.y,
            row.width.saturating_sub(pad),
            row.height,
        );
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
        self.caret_cell = self
            .focused
            .then(|| Point::new(row.x + saturate(caret - scroll), row.y));
        if let Some(position) = self.caret_cell {
            frame.set_cursor(Some(Cursor {
                position,
                shape: CursorShape::Bar,
            }));
        }
    }

    /// Carries out the action `key` is bound to, or types it when it is a
    /// character bound to nothing. A key beginning a bound sequence waits
    /// for the next; when the sequence fails, its characters are typed.
    fn press_key(&mut self, key: Key, cx: &mut EventCx<'_>) -> TextResponse {
        let press = self.keys.press(&DEFAULT_KEYMAP, key);
        let typed = type_keys(&mut self.edit, &press.abandoned);
        let done = match press.resolution {
            Resolution::Matched(EditAction::Submit) => return TextResponse::Submitted,
            Resolution::Matched(action) => run_edit(&mut self.edit, action, cx),
            Resolution::Cancelled | Resolution::Pending => Some(Edit::Moved),
            Resolution::NoMatch => type_key(&mut self.edit, key),
        };
        with_typed(typed, done.map_or(TextResponse::Ignored, response_of))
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

    /// Places the caret for a left press of `button`, the `clicks`th of a
    /// multi-click: a word on a double click (everything when masked, so
    /// no word boundary shows), everything on a triple.
    fn press(&mut self, button: &ButtonInput, clicks: u8) -> TextResponse {
        let Some(point) = left_press(button, self.area) else {
            self.dragging = false;
            return TextResponse::Ignored;
        };
        self.dragging = true;
        let offset = self.offset_at(self.scroll + usize::from(point.x));
        let whole = 0..self.value().len();
        let done = match clicks {
            DOUBLE_CLICK if self.mask => self.edit.select_all(),
            _ => select_by_clicks(&mut self.edit, offset, clicks, button, whole),
        };
        response_of(done)
    }

    /// Extends the selection to the cell under a left drag `moved`; past
    /// either edge, to one cell beyond what is in sight, so the field
    /// scrolls after the caret.
    fn drag(&mut self, moved: &PointerMove) -> TextResponse {
        let Some(position) = left_drag(moved, self.dragging) else {
            return TextResponse::Ignored;
        };
        let column = drag_cell(position.x, self.area.x, self.area.width, self.scroll);
        response_of(self.edit.move_to(self.offset_at(column), true))
    }
}

impl Widget for TextField {
    type Response = TextResponse;
    type Output = ();

    fn id(&self) -> WidgetId {
        self.id
    }

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) -> TextResponse {
        let response = match input {
            Input::Key(key) => self.press_key(*key, cx),
            Input::Paste(text) => response_of(self.edit.insert(text)),
            Input::PointerButton(button) => self.press(button, cx.click_count()),
            Input::PointerMoved(moved) => self.drag(moved),
            Input::FocusGained | Input::FocusLost | Input::Resized(_) | Input::Wheel(_) => {
                TextResponse::Ignored
            }
        };
        if !response.is_ignored() {
            cx.request_redraw();
        }
        response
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
        self.keys.set_focused(focused);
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

/// The keys both editors bind by default, as readline and most desktop
/// fields do.
pub(super) fn edit_bindings() -> [(Key, EditAction); 30] {
    let ctrl = |c| Key::new(KeyCode::Char(c), Mods::CTRL);
    let alt = |c| Key::new(KeyCode::Char(c), Mods::ALT);
    let plain = |code| Key::new(code, Mods::NONE);
    let shift = |code| Key::new(code, Mods::SHIFT);
    let ctrl_key = |code| Key::new(code, Mods::CTRL);
    [
        (ctrl('a'), EditAction::LineStart),
        (ctrl('b'), EditAction::MoveLeft),
        (ctrl('d'), EditAction::DeleteForward),
        (ctrl('e'), EditAction::LineEnd),
        (ctrl('f'), EditAction::MoveRight),
        (ctrl('h'), EditAction::DeleteBackward),
        (ctrl('k'), EditAction::KillToEnd),
        (ctrl('u'), EditAction::KillToStart),
        (ctrl('w'), EditAction::KillWordBackward),
        (ctrl('y'), EditAction::Yank),
        (ctrl('z'), EditAction::Undo),
        (
            Key::new(KeyCode::Char('z'), Mods::CTRL | Mods::SHIFT),
            EditAction::Redo,
        ),
        (alt('b'), EditAction::MoveWordLeft),
        (alt('d'), EditAction::KillWordForward),
        (alt('f'), EditAction::MoveWordRight),
        (alt('y'), EditAction::YankPop),
        (plain(KeyCode::Backspace), EditAction::DeleteBackward),
        (ctrl_key(KeyCode::Backspace), EditAction::KillWordBackward),
        (
            Key::new(KeyCode::Backspace, Mods::ALT),
            EditAction::KillWordBackward,
        ),
        (plain(KeyCode::Delete), EditAction::DeleteForward),
        (plain(KeyCode::Home), EditAction::LineStart),
        (shift(KeyCode::Home), EditAction::SelectLineStart),
        (plain(KeyCode::End), EditAction::LineEnd),
        (shift(KeyCode::End), EditAction::SelectLineEnd),
        (plain(KeyCode::Left), EditAction::MoveLeft),
        (shift(KeyCode::Left), EditAction::SelectLeft),
        (plain(KeyCode::Right), EditAction::MoveRight),
        (shift(KeyCode::Right), EditAction::SelectRight),
        (ctrl_key(KeyCode::Left), EditAction::MoveWordLeft),
        (ctrl_key(KeyCode::Right), EditAction::MoveWordRight),
    ]
}

/// Carries out on `edit` the editing `action` both editors share, or
/// `None` for one only an editor of its own carries out (submitting, a new
/// line, a row move) and for a copy with nothing to copy. A copy goes to
/// the clipboard through `cx`.
pub(super) fn run_edit(
    edit: &mut LineEdit,
    action: EditAction,
    cx: &mut EventCx<'_>,
) -> Option<Edit> {
    let marking = edit.is_marking();
    let caret = edit.caret();
    let done = match action {
        EditAction::CapitalizeWord => edit.change_case(Case::Capitalize),
        EditAction::CopyRegion => {
            let copied = edit.copy_region()?;
            cx.push(Effect::Copy(copied));
            Edit::Moved
        }
        EditAction::DeleteBackward => edit.delete_backward(),
        EditAction::DeleteForward => edit.delete_forward(),
        EditAction::DropRegion => edit.drop_region().then_some(Edit::Moved)?,
        EditAction::ExchangeMark => edit.exchange_mark(),
        EditAction::KillToEnd => edit.kill_to_end(),
        EditAction::KillToStart => edit.kill_to_start(),
        EditAction::KillWordBackward => edit.kill_word_backward(),
        EditAction::KillWordForward => edit.kill_word_forward(),
        EditAction::LineEnd => edit.move_to(edit.line_end(caret), marking),
        EditAction::LineStart => edit.move_to(edit.line_start(caret), marking),
        EditAction::LowercaseWord => edit.change_case(Case::Lower),
        EditAction::MoveLeft => edit.move_left(marking),
        EditAction::MoveRight => edit.move_right(marking),
        EditAction::MoveWordLeft => edit.move_word_left(marking),
        EditAction::MoveWordRight => edit.move_word_right(marking),
        EditAction::Redo => edit.redo(),
        EditAction::SelectAll => edit.select_all(),
        EditAction::SelectLeft => edit.move_left(true),
        EditAction::SelectLineEnd => edit.move_to(edit.line_end(caret), true),
        EditAction::SelectLineStart => edit.move_to(edit.line_start(caret), true),
        EditAction::SelectRight => edit.move_right(true),
        EditAction::SelectWordLeft => edit.move_word_left(true),
        EditAction::SelectWordRight => edit.move_word_right(true),
        EditAction::SetMark => edit.set_mark(),
        EditAction::TransposeChars => edit.transpose_chars(),
        EditAction::TransposeWords => edit.transpose_words(),
        EditAction::Undo => edit.undo(),
        EditAction::UppercaseWord => edit.change_case(Case::Upper),
        EditAction::Yank => edit.yank(),
        EditAction::YankPop => edit.yank_pop(),
        EditAction::MoveDown
        | EditAction::MoveUp
        | EditAction::Newline
        | EditAction::SelectDown
        | EditAction::SelectUp
        | EditAction::Submit => return None,
    };
    Some(done)
}

/// Types `key` into `edit` when it is a character with no modifier but
/// Shift, or `None`.
pub(super) fn type_key(edit: &mut LineEdit, key: Key) -> Option<Edit> {
    match key.code {
        KeyCode::Char(c) if key.mods.is_empty() || key.mods == Mods::SHIFT => {
            Some(edit.type_char(c))
        }
        _ => None,
    }
}

/// Types the characters among `keys`, in order, as keys bound to nothing
/// are typed; whether any was.
pub(super) fn type_keys(edit: &mut LineEdit, keys: &[Key]) -> bool {
    let mut typed = false;
    for key in keys {
        typed |= type_key(edit, *key).is_some();
    }
    typed
}

/// What an editor answers for a key with the `response` of its own, after
/// characters of an abandoned sequence were `typed` before it.
pub(super) fn with_typed(typed: bool, response: TextResponse) -> TextResponse {
    match response {
        TextResponse::Ignored | TextResponse::Moved if typed => TextResponse::Changed,
        TextResponse::Changed
        | TextResponse::Ignored
        | TextResponse::Moved
        | TextResponse::Submitted => response,
    }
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

/// Where a left drag `moved` points, when a left press is held (`held`);
/// `None` for any other move.
pub(super) fn left_drag(moved: &PointerMove, held: bool) -> Option<Point> {
    (held && moved.button == Some(PointerButton::Left)).then_some(moved.position)
}

/// The cell, counted from the first of the text, a drag at screen cell
/// `position` points to along an axis whose `cells` in sight start at
/// screen cell `start` and text cell `scroll`: one before the first in
/// sight when before `start`, one past the last when past the end.
pub(super) fn drag_cell(position: u16, start: u16, cells: u16, scroll: usize) -> usize {
    match position.checked_sub(start) {
        None => scroll.saturating_sub(1),
        Some(cell) => scroll + usize::from(cell.min(cells)),
    }
}

/// Carries out on `edit` a left press of `button` at byte offset `offset`,
/// the `clicks`th of a multi-click: a single click places the caret (Shift
/// extends the selection), a double selects the word there, a triple
/// selects `line`.
pub(super) fn select_by_clicks(
    edit: &mut LineEdit,
    offset: usize,
    clicks: u8,
    button: &ButtonInput,
    line: Range<usize>,
) -> Edit {
    match clicks {
        0 | SINGLE_CLICK => edit.move_to(offset, button.mods == Mods::SHIFT),
        DOUBLE_CLICK => edit.select_word_at(offset),
        _ => {
            edit.move_to(line.start, false);
            edit.move_to(line.end, true)
        }
    }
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

    use crate::cell::CellBuffer;
    use crate::geometry::{Point, Size};
    use crate::key::{Key, Mods};

    use super::*;
    use crate::input::{ButtonInput, PointerButton, PointerMove};
    use crate::testing::draw_widget;
    use crate::ui::{EventState, FocusTree, Overlay};

    fn send(field: &mut TextField, input: Input) -> TextResponse {
        send_clicks(field, input, 1)
    }

    fn send_clicks(field: &mut TextField, input: Input, clicks: u8) -> TextResponse {
        let mut state = EventState::new(Instant::now(), Size::new(80, 24));
        state.click_count = clicks;
        let mut focus = FocusTree::new();
        let mut cx = EventCx::new(&mut state, &mut focus);
        field.handle(&input, &mut cx)
    }

    fn press(x: u16, mods: Mods) -> Input {
        Input::PointerButton(ButtonInput {
            button: PointerButton::Left,
            mods,
            position: Point::new(x, 0),
            pressed: true,
        })
    }

    fn drag(x: u16) -> Input {
        Input::PointerMoved(PointerMove {
            button: Some(PointerButton::Left),
            mods: Mods::NONE,
            position: Point::new(x, 0),
        })
    }

    fn drawn_field(value: &str, width: u16) -> TextField {
        let mut field = TextField::new(WidgetId::new("field"));
        field.set_value(value);
        draw_widget(&mut field, Size::new(width, 1), &Theme::default());
        field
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
    fn test_wide_cluster_cut_at_the_right_edge_leaves_the_neighbour_alone() {
        let mut buffer = CellBuffer::new(Size::new(8, 1));
        let mut overlay = Overlay::new();
        let mut focus = FocusTree::new();
        let mut frame = Frame::new(&mut buffer, &mut overlay, &mut focus, Instant::now());
        let theme = Theme::default();
        frame.draw_str(Rect::new(4, 0, 4, 1), "xxxx", theme.style(Role::Text));
        let mut field = TextField::new(WidgetId::new("field"));
        field.set_value("中中中中中");
        key(&mut field, "<left>");
        field.draw(&mut frame, Rect::new(0, 0, 4, 1), &theme);
        frame.finish();
        assert_eq!(buffer.row_text(0), " 中 xxxx");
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
    fn test_placeholder_shows_while_empty_and_goes_when_text_is_typed() {
        let mut field = TextField::new(WidgetId::new("field")).placeholder("Search");
        field.set_focused(true);
        let theme = Theme::default();
        let buffer = draw_widget(&mut field, Size::new(8, 1), &theme);
        assert_eq!(buffer.row_text(0), "Search  ");
        let hint = buffer.get(Point::new(0, 0)).expect("in the buffer");
        assert_eq!(hint.style, theme.style(Role::Placeholder));
        key(&mut field, "x");
        let buffer = draw_widget(&mut field, Size::new(8, 1), &theme);
        assert_eq!(buffer.row_text(0), "x       ");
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
    fn test_kills_in_a_masked_field_never_reach_another_field() {
        let mut password = TextField::new(WidgetId::new("password")).masked(true);
        password.set_value("hunter2 secret");
        key(&mut password, "C-w");
        key(&mut password, "C-u");
        password.set_value("hunter2");
        key(&mut password, "<home>");
        key(&mut password, "C-k");
        assert_eq!(password.value(), "");
        let mut field = TextField::new(WidgetId::new("field"));
        key(&mut field, "C-y");
        assert_eq!(field.value(), "");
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

    #[test]
    fn test_drag_selects_from_the_press_to_the_pointer() {
        let mut field = drawn_field("hello world", 20);
        send(&mut field, press(1, Mods::NONE));
        assert_eq!(send(&mut field, drag(4)), TextResponse::Moved);
        assert_eq!(field.edit.selected_text(), Some("ell"));
    }

    #[test]
    fn test_move_without_a_held_press_selects_nothing() {
        let mut field = drawn_field("hello world", 20);
        assert_eq!(send(&mut field, drag(4)), TextResponse::Ignored);
        assert_eq!(field.edit.selection(), None);
    }

    #[test]
    fn test_drag_past_the_left_edge_reaches_one_cell_before_the_sight() {
        let mut field = drawn_field("abcdefghij", 5);
        field.area.x = 1;
        send(&mut field, press(5, Mods::NONE));
        send(&mut field, drag(0));
        assert_eq!(field.edit.selected_text(), Some("fghij"));
    }

    #[test]
    fn test_double_click_selects_the_word_under_the_pointer() {
        let mut field = drawn_field("one two", 20);
        send_clicks(&mut field, press(5, Mods::NONE), 2);
        assert_eq!(field.edit.selected_text(), Some("two"));
    }

    #[test]
    fn test_triple_click_selects_everything() {
        let mut field = drawn_field("one two", 20);
        send_clicks(&mut field, press(5, Mods::NONE), 3);
        assert_eq!(field.edit.selected_text(), Some("one two"));
    }

    #[test]
    fn test_shift_click_extends_the_selection_from_the_caret() {
        let mut field = drawn_field("hello world", 20);
        send(&mut field, press(1, Mods::NONE));
        send(&mut field, press(4, Mods::SHIFT));
        assert_eq!(field.edit.selected_text(), Some("ell"));
    }

    #[test]
    fn test_masked_double_click_selects_everything() {
        let mut field = TextField::new(WidgetId::new("field")).masked(true);
        field.set_value("one two");
        draw_widget(&mut field, Size::new(20, 1), &Theme::default());
        send_clicks(&mut field, press(5, Mods::NONE), 2);
        assert_eq!(field.edit.selected_text(), Some("one two"));
    }

    fn remapped(change: impl FnOnce(&mut Keymap<EditAction>)) -> TextField {
        let mut keymap = TextField::default_keymap();
        change(&mut keymap);
        TextField::new(WidgetId::new("field")).keymap(Arc::new(keymap))
    }

    #[test]
    fn test_rebinding_moves_an_action_off_its_old_key() {
        let mut field = remapped(|keymap| {
            keymap
                .rebind_notation("M-k", EditAction::KillToEnd)
                .unwrap();
        });
        field.set_value("hello");
        key(&mut field, "<home>");
        assert_eq!(key(&mut field, "C-k"), TextResponse::Ignored);
        assert_eq!(field.value(), "hello");
        assert_eq!(key(&mut field, "M-k"), TextResponse::Changed);
        assert_eq!(field.value(), "");
    }

    #[test]
    fn test_an_unbound_key_is_left_unused_for_the_app() {
        let mut field = remapped(|keymap| {
            keymap.unbind_notation("C-a").unwrap();
        });
        field.set_value("hello");
        assert_eq!(key(&mut field, "C-a"), TextResponse::Ignored);
        assert_eq!(key(&mut field, "C-e"), TextResponse::Moved);
    }

    #[test]
    fn test_a_bound_character_runs_its_action_instead_of_typing() {
        let mut field = remapped(|keymap| {
            keymap.bind_notation("C-a", EditAction::SelectAll).unwrap();
            keymap
                .bind_notation("~", EditAction::UppercaseWord)
                .unwrap();
        });
        field.set_value("one two");
        key(&mut field, "C-a");
        assert_eq!(field.edit.selected_text(), Some("one two"));
        key(&mut field, "<home>");
        assert_eq!(key(&mut field, "~"), TextResponse::Changed);
        assert_eq!(field.value(), "ONE two");
    }

    #[test]
    fn test_a_failed_sequence_types_its_characters_in_order() {
        let mut field = remapped(|keymap| {
            keymap.bind_notation("j k", EditAction::SelectAll).unwrap();
        });
        assert_eq!(key(&mut field, "j"), TextResponse::Moved);
        assert_eq!(field.value(), "", "a prefix waits for the next key");
        assert_eq!(key(&mut field, "x"), TextResponse::Changed);
        assert_eq!(field.value(), "jx");
        key(&mut field, "j");
        key(&mut field, "j");
        assert_eq!(field.value(), "jxj", "the second j waits in turn");
        key(&mut field, "k");
        assert_eq!(field.edit.selected_text(), Some("jxj"));
    }

    #[test]
    fn test_a_submit_breaking_off_a_sequence_types_it_first() {
        let mut field = remapped(|keymap| {
            keymap.bind_notation("j k", EditAction::SelectAll).unwrap();
        });
        field.set_value("a");
        key(&mut field, "j");
        assert_eq!(key(&mut field, "<cr>"), TextResponse::Submitted);
        assert_eq!(field.value(), "aj");
    }

    #[test]
    fn test_losing_focus_forgets_a_begun_sequence() {
        let mut field = remapped(|keymap| {
            keymap.bind_notation("j k", EditAction::SelectAll).unwrap();
        });
        field.set_value("abc");
        key(&mut field, "j");
        field.set_focused(false);
        field.set_focused(true);
        assert_eq!(key(&mut field, "k"), TextResponse::Changed);
        assert_eq!(field.value(), "abck");
        assert_eq!(field.edit.selected_text(), None);
    }

    #[test]
    fn test_marked_motions_select_and_copying_sends_the_region_to_the_clipboard() {
        let mut field = remapped(|keymap| {
            keymap
                .bind_notation("C-<space>", EditAction::SetMark)
                .unwrap();
            keymap.bind_notation("M-w", EditAction::CopyRegion).unwrap();
        });
        field.set_value("one two");
        key(&mut field, "<home>");
        key(&mut field, "C-<space>");
        key(&mut field, "M-f");
        assert_eq!(field.edit.selected_text(), Some("one"));
        let mut state = EventState::new(Instant::now(), Size::new(80, 24));
        let mut focus = FocusTree::new();
        let mut cx = EventCx::new(&mut state, &mut focus);
        let copy = Input::Key("M-w".parse().unwrap());
        assert_eq!(field.handle(&copy, &mut cx), TextResponse::Moved);
        assert_eq!(state.effects, [Effect::Copy("one".into())]);
        assert_eq!(field.edit.selection(), None);
    }
}
