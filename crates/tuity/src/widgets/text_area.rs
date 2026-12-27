//! [`TextArea`]: a multi-line editor over a [`LineEdit`], wrapped at the
//! cell, growing to its most rows and then scrolling to keep the caret in
//! sight.

use std::ops::Range;
use std::sync::{Arc, LazyLock};

use crate::cell::{Cursor, CursorShape};
use crate::geometry::{Point, Rect};
use crate::key::{Key, KeyCode, Keymap, Mods, Resolution};
use crate::model::LineEdit;
use crate::style::{Role, Style, Theme};
use crate::text::width::width;
use crate::text::{LayoutRow, RowCol, Text, TextLayout, WrapMode, wrap};
#[cfg(feature = "syntax-core")]
use crate::text::{Reuse, SyntaxHighlighter};

use super::actions::EditAction;
use super::bindings::Bindings;
use super::text_field::{
    TextResponse, drag_cell, edit_bindings, left_drag, left_press, replace_value, response_of,
    run_edit, saturate, scroll_to_caret, select_by_clicks, type_key, type_keys, with_typed,
};
use crate::input::{ButtonInput, Input, PointerMove};
use crate::ui::{EventCx, Frame, Response, Widget, WidgetId};

// ========================================================================
// Constants
// ========================================================================

/// The rows a text area grows to unless [`TextArea::max_rows`] says
/// otherwise.
const DEFAULT_MAX_ROWS: u16 = 8;

/// The cells kept free at the right edge for the caret past a full row.
const CARET_CELLS: u16 = 1;

/// The fewest cells a row wraps to, however narrow the area.
const MIN_WRAP: u16 = 1;

/// What ends a line of the value.
const LINE_FEED: char = '\n';

/// One visual row up.
const ROW_UP: isize = -1;

/// One visual row down.
const ROW_DOWN: isize = 1;

/// The keymap a text area without one of its own uses.
static DEFAULT_KEYMAP: LazyLock<Keymap<EditAction>> = LazyLock::new(TextArea::default_keymap);

// ========================================================================
// Data Structures
// ========================================================================

/// A text input of several lines. The app owns the value: it arrives by
/// [`TextArea::set_value`] and every change leaves as
/// [`TextResponse::Changed`]; only the caret, selection, and scroll stay.
#[derive(Clone, Debug)]
pub struct TextArea {
    /// The area last drawn into, for the pointer and vertical moves.
    area: Rect,
    /// The cell the caret was last drawn in, if it showed.
    caret_cell: Option<Point>,
    /// Whether a left press in the area is held, so moves select.
    dragging: bool,
    /// The text, caret, and selection.
    edit: LineEdit,
    /// Whether the area has the keyboard.
    focused: bool,
    /// What highlights the value, and the language it is in, if set.
    #[cfg(feature = "syntax-core")]
    highlighting: Option<(Arc<SyntaxHighlighter>, String)>,
    /// The area's id.
    id: WidgetId,
    /// The app's keymap, or [`TextArea::default_keymap`], and the
    /// sequence begun on it.
    keys: Bindings<EditAction>,
    /// The most rows the area grows to before it scrolls.
    max_rows: u16,
    /// The hint drawn in [`Role::Placeholder`] while the value is empty.
    placeholder: String,
    /// The first visual row in sight.
    scroll: usize,
}

// ========================================================================
// TextArea Implementations
// ========================================================================

impl TextArea {
    /// An empty text area.
    pub fn new(id: WidgetId) -> Self {
        Self {
            area: Rect::default(),
            caret_cell: None,
            dragging: false,
            edit: LineEdit::multiline(""),
            focused: false,
            #[cfg(feature = "syntax-core")]
            highlighting: None,
            id,
            keys: Bindings::new(),
            max_rows: DEFAULT_MAX_ROWS,
            placeholder: String::new(),
            scroll: 0,
        }
    }

    /// This area showing `hint` on its first row in [`Role::Placeholder`]
    /// while its value is empty, as "Write a message..." in a chat box.
    #[must_use]
    pub fn placeholder(mut self, hint: impl Into<String>) -> Self {
        self.placeholder = hint.into();
        self
    }

    /// Shows `hint` while the value is empty from now on, as
    /// [`TextArea::placeholder`] does.
    pub fn set_placeholder(&mut self, hint: &str) {
        if self.placeholder != hint {
            hint.clone_into(&mut self.placeholder);
        }
    }

    /// The keys a text area binds unless given a keymap: those of
    /// [`TextField::default_keymap`](super::TextField::default_keymap) but
    /// Enter, which breaks the line, and Up and Down, which move a row
    /// (with Shift, selecting). A copy, for the app to change and hand to
    /// [`TextArea::keymap`].
    pub fn default_keymap() -> Keymap<EditAction> {
        let rows = [
            (Key::new(KeyCode::Enter, Mods::NONE), EditAction::Newline),
            (Key::new(KeyCode::Up, Mods::NONE), EditAction::MoveUp),
            (Key::new(KeyCode::Up, Mods::SHIFT), EditAction::SelectUp),
            (Key::new(KeyCode::Down, Mods::NONE), EditAction::MoveDown),
            (Key::new(KeyCode::Down, Mods::SHIFT), EditAction::SelectDown),
        ];
        edit_bindings().into_iter().chain(rows).collect()
    }

    /// This area running the actions `keymap` binds instead of those of
    /// [`TextArea::default_keymap`].
    #[must_use]
    pub fn keymap(mut self, keymap: Arc<Keymap<EditAction>>) -> Self {
        self.set_keymap(Some(keymap));
        self
    }

    /// Runs the actions `keymap` binds from now on, or those of
    /// [`TextArea::default_keymap`] when `None`. A keymap other than the
    /// one the area runs forgets any sequence begun on it.
    pub fn set_keymap(&mut self, keymap: Option<Arc<Keymap<EditAction>>>) {
        self.keys.set(keymap);
    }

    /// This area growing to at most `rows` rows before it scrolls.
    #[must_use]
    pub fn max_rows(mut self, rows: u16) -> Self {
        self.set_max_rows(rows);
        self
    }

    /// Grows to at most `rows` rows from now on, as [`TextArea::max_rows`]
    /// does.
    pub fn set_max_rows(&mut self, rows: u16) {
        self.max_rows = rows;
    }

    /// This area with its value highlighted as `language` (an id, alias, or
    /// file extension) by `highlighter`: `markdown` in a chat box. A
    /// language with no grammar draws plain.
    #[cfg(feature = "syntax-core")]
    #[must_use]
    pub fn highlight(mut self, highlighter: Arc<SyntaxHighlighter>, language: &str) -> Self {
        self.set_highlighting(Some((highlighter, language)));
        self
    }

    /// Highlights the value from now on, as [`TextArea::highlight`] does, or
    /// draws it plain when `None`.
    #[cfg(feature = "syntax-core")]
    pub fn set_highlighting(&mut self, highlighting: Option<(Arc<SyntaxHighlighter>, &str)>) {
        self.highlighting =
            highlighting.map(|(highlighter, language)| (highlighter, language.to_owned()));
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

    /// Gives up the sequence begun, typing its characters as a failed
    /// sequence's are, for a key the app takes before the area sees it;
    /// whether the value changed.
    pub(crate) fn type_pending(&mut self) -> bool {
        let pending = self.keys.take_pending();
        type_keys(&mut self.edit, &pending)
    }

    /// Carries out the action `key` is bound to, or types it when it is a
    /// character bound to nothing. A key beginning a bound sequence waits
    /// for the next; when the sequence fails, its characters are typed.
    fn press_key(&mut self, key: Key, cx: &mut EventCx<'_>) -> TextResponse {
        let press = self.keys.press(&DEFAULT_KEYMAP, key);
        let typed = type_keys(&mut self.edit, &press.abandoned);
        let marking = self.edit.is_marking();
        let response = match press.resolution {
            Resolution::Matched(EditAction::MoveDown) => self.move_rows(ROW_DOWN, marking),
            Resolution::Matched(EditAction::MoveUp) => self.move_rows(ROW_UP, marking),
            Resolution::Matched(EditAction::Newline) => response_of(self.edit.insert_newline()),
            Resolution::Matched(EditAction::SelectDown) => self.move_rows(ROW_DOWN, true),
            Resolution::Matched(EditAction::SelectUp) => self.move_rows(ROW_UP, true),
            Resolution::Matched(EditAction::Submit) => TextResponse::Submitted,
            Resolution::Matched(action) => {
                run_edit(&mut self.edit, action, cx).map_or(TextResponse::Ignored, response_of)
            }
            Resolution::Cancelled | Resolution::Pending => TextResponse::Moved,
            Resolution::NoMatch => {
                type_key(&mut self.edit, key).map_or(TextResponse::Ignored, response_of)
            }
        };
        with_typed(typed, response)
    }

    /// The value as text, and its visual rows in an area `cells` wide.
    fn layout(&self, cells: u16) -> (Text, TextLayout) {
        let text = Text::raw(self.edit.text().to_owned());
        let wrap_width = cells.saturating_sub(CARET_CELLS).max(MIN_WRAP);
        let layout = wrap(&text, wrap_width, WrapMode::Character);
        (text, layout)
    }

    /// The visual row and column of the caret in `layout`.
    fn caret_position(&self, text: &Text, layout: &TextLayout) -> RowCol {
        let caret = self.edit.caret();
        let line = self.edit.text()[..caret].matches(LINE_FEED).count();
        let offset = caret - self.edit.line_start(caret);
        layout.position_of(text, line, offset).unwrap_or_default()
    }

    /// The byte offset drawn at `position` in `layout`: on a row that
    /// wraps, a column past its text is its last cluster, so the caret
    /// stays on that row; below the last row, the text's end.
    fn offset_at(&self, text: &Text, layout: &TextLayout, position: RowCol) -> usize {
        let rows = layout.rows();
        let Some(row) = rows.get(position.row) else {
            return self.edit.text().len();
        };
        let wraps = rows
            .get(position.row + 1)
            .is_some_and(|next| next.line == row.line);
        let col = match wraps {
            true => position.col.min(row.width.saturating_sub(1)),
            false => position.col,
        };
        layout
            .offset_at(
                text,
                RowCol {
                    col,
                    row: position.row,
                },
            )
            .map_or(self.edit.text().len(), |found| {
                line_start(self.edit.text(), found.line) + found.offset
            })
    }

    /// Lays the highlighting over the `rows` drawn from the top of `area`,
    /// whose text is in `lines`, the value's.
    #[cfg(feature = "syntax-core")]
    fn draw_highlighting(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        lines: &[&str],
        rows: &[LayoutRow],
        theme: &Theme,
    ) {
        let (Some((highlighter, language)), Some(first), Some(last)) =
            (&self.highlighting, rows.first(), rows.last())
        else {
            return;
        };
        let wanted = first.line..last.line + 1;
        let Some(styled) = highlighter.styled_ranges(language, lines, Reuse::Edited, wanted, theme)
        else {
            return;
        };
        for (y, row) in (area.y..).zip(rows) {
            for (piece, style) in &styled[row.line - first.line] {
                let bytes = piece.start.max(row.range.start)..piece.end.min(row.range.end);
                patch_cells(
                    frame,
                    Point::new(area.x, y),
                    lines[row.line],
                    row,
                    bytes,
                    *style,
                );
            }
        }
    }

    /// Moves the caret `delta` visual rows, extending the selection when
    /// `extend`; [`TextResponse::Ignored`] past the first or last row.
    fn move_rows(&mut self, delta: isize, extend: bool) -> TextResponse {
        let (text, layout) = self.layout(self.area.width);
        let caret = self.caret_position(&text, &layout);
        let target = caret
            .row
            .checked_add_signed(delta)
            .filter(|&row| row < layout.row_count());
        let Some(row) = target else {
            return TextResponse::Ignored;
        };
        let offset = self.offset_at(
            &text,
            &layout,
            RowCol {
                col: caret.col,
                row,
            },
        );
        response_of(self.edit.move_to(offset, extend))
    }

    /// The byte offset drawn at `position`, a visual row and column, in
    /// the area as last drawn.
    fn offset_under(&self, position: RowCol) -> usize {
        let (text, layout) = self.layout(self.area.width);
        self.offset_at(&text, &layout, position)
    }

    /// Places the caret for a left press of `button`, the `clicks`th of a
    /// multi-click: a word on a double click, the logical line under the
    /// pointer on a triple.
    fn press(&mut self, button: &ButtonInput, clicks: u8) -> TextResponse {
        let Some(point) = left_press(button, self.area) else {
            self.dragging = false;
            return TextResponse::Ignored;
        };
        self.dragging = true;
        let offset = self.offset_under(RowCol {
            col: point.x,
            row: self.scroll + usize::from(point.y),
        });
        let line = self.edit.line_start(offset)..self.edit.line_end(offset);
        response_of(select_by_clicks(
            &mut self.edit,
            offset,
            clicks,
            button,
            line,
        ))
    }

    /// Extends the selection to the cell under a left drag `moved`; above
    /// or below the rows in sight, to the row just past them, so the area
    /// scrolls after the caret.
    fn drag(&mut self, moved: &PointerMove) -> TextResponse {
        let Some(position) = left_drag(moved, self.dragging) else {
            return TextResponse::Ignored;
        };
        let area = self.area;
        let offset = self.offset_under(RowCol {
            col: position.x.saturating_sub(area.x),
            row: drag_cell(position.y, area.y, area.height, self.scroll),
        });
        response_of(self.edit.move_to(offset, true))
    }
}

impl Widget for TextArea {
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
        self.area = area;
        let style = theme.style(Role::Text);
        frame.fill(area, style);
        if self.edit.text().is_empty() {
            let first_row = Rect::new(area.x, area.y, area.width, area.height.min(1));
            frame.draw_str(first_row, &self.placeholder, theme.style(Role::Placeholder));
        }
        let (text, layout) = self.layout(area.width);
        let caret = self.caret_position(&text, &layout);
        let height = usize::from(area.height);
        let last = layout.row_count().saturating_sub(1);
        self.scroll = scroll_to_caret(self.scroll, caret.row, last, height);
        let value = self.edit.text();
        let lines: Vec<&str> = value.split(LINE_FEED).collect();
        let rows = &layout.rows()[self.scroll.min(layout.row_count())..];
        let rows = &rows[..rows.len().min(height)];
        for (y, row) in (area.y..).zip(rows) {
            let row_area = Rect::new(area.x, y, area.width, 1);
            frame.draw_str(row_area, &lines[row.line][row.range.clone()], style);
        }
        #[cfg(feature = "syntax-core")]
        self.draw_highlighting(frame, area, &lines, rows, theme);
        for (y, row) in (area.y..).zip(rows) {
            let Some(selection) = self.edit.selection() else {
                continue;
            };
            let start = line_start(value, row.line);
            let from = selection.start.max(start + row.range.start) - start;
            let to = selection
                .end
                .min(start + row.range.end)
                .saturating_sub(start);
            let selected = theme.style(Role::Selection);
            let left = Point::new(area.x, y);
            patch_cells(frame, left, lines[row.line], row, from..to, selected);
        }
        let visible = caret.row >= self.scroll && caret.row - self.scroll < height;
        self.caret_cell = (self.focused && visible).then(|| {
            Point::new(
                area.x + caret.col,
                area.y + saturate(caret.row - self.scroll),
            )
        });
        if let Some(position) = self.caret_cell {
            frame.set_cursor(Some(Cursor {
                position,
                shape: CursorShape::Bar,
            }));
        }
    }

    fn measure(&self, width: u16, _theme: &Theme) -> usize {
        let (_, layout) = self.layout(width);
        layout.row_count().max(1).min(usize::from(self.max_rows))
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
// Functions
// ========================================================================

/// Lays `style` over the cells of the bytes `range` of `line`, drawn as `row`
/// from the cell `left`; an empty range lays nothing.
fn patch_cells(
    frame: &mut Frame<'_>,
    left: Point,
    line: &str,
    row: &LayoutRow,
    range: Range<usize>,
    style: Style,
) {
    if range.start < range.end {
        let x = left.x + saturate(width(&line[row.range.start..range.start]));
        let cells = saturate(width(&line[range]));
        frame.patch_style(Rect::new(x, left.y, cells, 1), style);
    }
}

/// The byte offset in `value` where its line `line` starts.
fn line_start(value: &str, line: usize) -> usize {
    value
        .split(LINE_FEED)
        .take(line)
        .map(|text| text.len() + LINE_FEED.len_utf8())
        .sum()
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use crate::geometry::{Point, Size};
    use crate::key::{Key, Mods};

    use super::*;
    use crate::input::{ButtonInput, PointerButton, PointerMove};
    use crate::testing::draw_widget;
    use crate::ui::{EventState, FocusTree};

    fn send(area: &mut TextArea, input: Input) -> TextResponse {
        send_clicks(area, input, 1)
    }

    fn send_clicks(area: &mut TextArea, input: Input, clicks: u8) -> TextResponse {
        let mut state = EventState::new(Instant::now(), Size::new(80, 24));
        state.click_count = clicks;
        let mut focus = FocusTree::new();
        let mut cx = EventCx::new(&mut state, &mut focus);
        area.handle(&input, &mut cx)
    }

    fn press(position: Point, mods: Mods) -> Input {
        Input::PointerButton(ButtonInput {
            button: PointerButton::Left,
            mods,
            position,
            pressed: true,
        })
    }

    fn drawn_area(value: &str) -> TextArea {
        let mut area = TextArea::new(WidgetId::new("area"));
        area.set_value(value);
        draw_widget(&mut area, Size::new(10, 3), &Theme::default());
        area
    }

    fn key(area: &mut TextArea, notation: &str) -> TextResponse {
        send(area, Input::Key(notation.parse::<Key>().unwrap()))
    }

    #[test]
    fn test_click_on_a_wrapped_row_places_the_caret_at_that_byte_offset() {
        let mut area = TextArea::new(WidgetId::new("area"));
        area.set_value("abcdefghij");
        draw_widget(&mut area, Size::new(6, 3), &Theme::default());
        let click = Input::PointerButton(ButtonInput {
            button: PointerButton::Left,
            mods: Mods::NONE,
            position: Point::new(2, 1),
            pressed: true,
        });
        assert_eq!(send(&mut area, click), TextResponse::Moved);
        key(&mut area, "X");
        assert_eq!(area.value(), "abcdefgXhij");
    }

    #[test]
    fn test_text_area_grows_to_max_rows_then_scrolls() {
        let theme = Theme::default();
        let mut area = TextArea::new(WidgetId::new("area")).max_rows(3);
        area.set_focused(true);
        area.set_value("1");
        assert_eq!(area.measure(10, &theme), 1);
        area.set_value("1\n2");
        assert_eq!(area.measure(10, &theme), 2);
        area.set_value("1\n2\n3\n4\n5");
        assert_eq!(area.measure(10, &theme), 3);
        let buffer = draw_widget(&mut area, Size::new(10, 3), &theme);
        let rows: Vec<String> = (0..3).map(|y| buffer.row_text(y)).collect();
        assert_eq!(rows, ["3         ", "4         ", "5         "]);
        assert_eq!(buffer.cursor().map(|c| c.position), Some(Point::new(1, 2)));
    }

    #[cfg(feature = "syntax")]
    #[test]
    fn test_highlighting_follows_wrapped_and_scrolled_rows_under_the_selection() {
        let theme = Theme::default();
        let mut area = TextArea::new(WidgetId::new("area"))
            .highlight(Arc::new(SyntaxHighlighter::new()), "rust")
            .max_rows(2);
        // Ten columns wrap the second line inside its comment.
        area.set_value("fn a() {}\nlet /* 漢 word */ b;");
        let screen = draw_widget(&mut area, Size::new(11, 2), &theme);
        let style = |x: u16, y: u16| screen.get(Point::new(x, y)).expect("a cell").style;
        assert_eq!(style(0, 0), theme.style(Role::Accent));
        assert_eq!(style(4, 0), theme.style(Role::Dim));
        assert_eq!(style(1, 1), theme.style(Role::Dim), "the wrapped rest");
        assert_eq!(style(8, 1), theme.style(Role::Text), "after the comment");
        area.edit.select_all();
        let screen = draw_widget(&mut area, Size::new(11, 2), &theme);
        let selected = screen.get(Point::new(0, 0)).expect("a cell").style;
        let keyword = theme.style(Role::Accent);
        assert_eq!(selected, keyword.patch(theme.style(Role::Selection)));
    }

    #[test]
    fn test_paste_with_newlines_inserts_them_in_a_text_area() {
        let mut area = TextArea::new(WidgetId::new("area"));
        let response = send(&mut area, Input::Paste("a\nb".to_owned()));
        assert_eq!(response, TextResponse::Changed);
        assert_eq!(area.value(), "a\nb");
    }

    #[test]
    fn test_down_moves_by_visual_row_within_a_wrapped_line() {
        let mut area = TextArea::new(WidgetId::new("area"));
        area.set_value("abcdefghij");
        draw_widget(&mut area, Size::new(6, 3), &Theme::default());
        key(&mut area, "C-a");
        assert_eq!(key(&mut area, "<down>"), TextResponse::Moved);
        key(&mut area, "X");
        assert_eq!(area.value(), "abcdeXfghij");
    }

    #[test]
    fn test_up_on_the_first_row_is_left_for_the_app() {
        let mut area = TextArea::new(WidgetId::new("area"));
        area.set_value("abc");
        draw_widget(&mut area, Size::new(6, 3), &Theme::default());
        assert_eq!(key(&mut area, "<up>"), TextResponse::Ignored);
    }

    #[test]
    fn test_enter_starts_a_new_line() {
        let mut area = TextArea::new(WidgetId::new("area"));
        area.set_value("ab");
        assert_eq!(key(&mut area, "<cr>"), TextResponse::Changed);
        assert_eq!(area.value(), "ab\n");
    }

    #[test]
    fn test_drag_selects_across_rows() {
        let mut area = drawn_area("one two\nthree");
        send(&mut area, press(Point::new(4, 0), Mods::NONE));
        let moved = Input::PointerMoved(PointerMove {
            button: Some(PointerButton::Left),
            mods: Mods::NONE,
            position: Point::new(2, 1),
        });
        assert_eq!(send(&mut area, moved), TextResponse::Moved);
        assert_eq!(area.edit.selected_text(), Some("two\nth"));
    }

    #[test]
    fn test_double_click_selects_the_word_under_the_pointer() {
        let mut area = drawn_area("one two\nthree");
        send_clicks(&mut area, press(Point::new(5, 0), Mods::NONE), 2);
        assert_eq!(area.edit.selected_text(), Some("two"));
    }

    #[test]
    fn test_triple_click_selects_the_line_under_the_pointer() {
        let mut area = drawn_area("ab cd\nef gh\nij");
        send_clicks(&mut area, press(Point::new(1, 1), Mods::NONE), 3);
        assert_eq!(area.edit.selected_text(), Some("ef gh"));
    }

    #[test]
    fn test_shift_click_extends_the_selection_from_the_caret() {
        let mut area = drawn_area("ab cd\nef gh");
        send(&mut area, press(Point::new(1, 0), Mods::NONE));
        send(&mut area, press(Point::new(1, 1), Mods::SHIFT));
        assert_eq!(area.edit.selected_text(), Some("b cd\ne"));
    }

    #[test]
    fn test_enter_rebound_to_submit_leaves_newline_on_another_key() {
        let mut keymap = TextArea::default_keymap();
        keymap.bind_notation("<cr>", EditAction::Submit).unwrap();
        keymap.bind_notation("M-<cr>", EditAction::Newline).unwrap();
        let mut area = TextArea::new(WidgetId::new("area")).keymap(Arc::new(keymap));
        area.set_value("a");
        assert_eq!(key(&mut area, "<cr>"), TextResponse::Submitted);
        assert_eq!(key(&mut area, "M-<cr>"), TextResponse::Changed);
        assert_eq!(area.value(), "a\n");
    }

    #[test]
    fn test_typing_the_pending_keys_ends_the_sequence() {
        let mut keymap = TextArea::default_keymap();
        keymap.bind_notation("j k", EditAction::SelectAll).unwrap();
        let mut area = TextArea::new(WidgetId::new("area")).keymap(Arc::new(keymap));
        area.set_value("a");
        key(&mut area, "j");
        assert!(area.type_pending());
        assert_eq!(area.value(), "aj");
        assert!(!area.type_pending(), "nothing is left pending");
        assert_eq!(key(&mut area, "k"), TextResponse::Changed);
        assert_eq!(area.value(), "ajk");
    }

    #[test]
    fn test_placeholder_shows_while_empty_and_goes_when_text_is_typed() {
        let mut area = TextArea::new(WidgetId::new("area")).placeholder("Message");
        let theme = Theme::default();
        let buffer = draw_widget(&mut area, Size::new(10, 2), &theme);
        assert_eq!(buffer.row_text(0), "Message   ");
        let hint = buffer.get(Point::new(0, 0)).expect("in the buffer");
        assert_eq!(hint.style, theme.style(Role::Placeholder));
        key(&mut area, "x");
        let buffer = draw_widget(&mut area, Size::new(10, 2), &theme);
        assert_eq!(buffer.row_text(0), "x         ");
    }
}
