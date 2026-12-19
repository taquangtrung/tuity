//! [`TextArea`]: a multi-line editor over a [`LineEdit`], wrapped at the
//! cell, growing to its most rows and then scrolling to keep the caret in
//! sight.

use tuirs_core::cell::{Cursor, CursorShape};
use tuirs_core::geometry::{Point, Rect};
use tuirs_core::key::{KeyCode, Mods};
use tuirs_core::line_edit::LineEdit;
use tuirs_core::text::width::width;
use tuirs_core::text::{RowCol, Text, TextLayout, WrapMode, wrap};

use super::text_field::{
    TextResponse, edit_key, left_press, replace_value, response_of, saturate, scroll_to_caret,
};
use crate::app::{EventCx, Frame, Role, Theme, Widget, WidgetId};
use crate::backend::Input;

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
    /// The text, caret, and selection.
    edit: LineEdit,
    /// Whether the area has the keyboard.
    focused: bool,
    /// The area's id.
    id: WidgetId,
    /// The most rows the area grows to before it scrolls.
    max_rows: u16,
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
            edit: LineEdit::multiline(""),
            focused: false,
            id,
            max_rows: DEFAULT_MAX_ROWS,
            scroll: 0,
        }
    }

    /// This area growing to at most `rows` rows before it scrolls.
    pub fn max_rows(mut self, rows: u16) -> Self {
        self.max_rows = rows;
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
}

impl Widget for TextArea {
    type Response = TextResponse;
    type Output = ();

    fn id(&self) -> WidgetId {
        self.id
    }

    fn handle(&mut self, input: &Input, _cx: &mut EventCx<'_>) -> TextResponse {
        match input {
            Input::Key(key) => {
                let plain = key.mods.is_empty();
                let extend = key.mods == Mods::SHIFT;
                match key.code {
                    KeyCode::Enter if plain => response_of(self.edit.insert_newline()),
                    KeyCode::Up if plain || extend => self.move_rows(ROW_UP, extend),
                    KeyCode::Down if plain || extend => self.move_rows(ROW_DOWN, extend),
                    _ => edit_key(&mut self.edit, *key).map_or(TextResponse::Ignored, response_of),
                }
            }
            Input::Paste(text) => response_of(self.edit.insert(text)),
            Input::PointerButton(button) => match left_press(button, self.area) {
                Some(point) => {
                    let (text, layout) = self.layout(self.area.width);
                    let position = RowCol {
                        col: point.x,
                        row: self.scroll + usize::from(point.y),
                    };
                    let offset = self.offset_at(&text, &layout, position);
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
        self.area = area;
        let style = theme.style(Role::Text);
        frame.fill(area, style);
        let (text, layout) = self.layout(area.width);
        let caret = self.caret_position(&text, &layout);
        let height = usize::from(area.height);
        let last = layout.row_count().saturating_sub(1);
        self.scroll = scroll_to_caret(self.scroll, caret.row, last, height);
        let value = self.edit.text();
        let lines: Vec<&str> = value.split(LINE_FEED).collect();
        let rows = layout.rows().iter().skip(self.scroll);
        for (y, row) in (area.y..area.bottom()).zip(rows) {
            let row_area = Rect::new(area.x, y, area.width, 1);
            let source = lines[row.line];
            frame.draw_str(row_area, &source[row.range.clone()], style);
            let Some(selection) = self.edit.selection() else {
                continue;
            };
            let start = line_start(value, row.line);
            let from = selection.start.max(start + row.range.start) - start;
            let to = selection
                .end
                .min(start + row.range.end)
                .saturating_sub(start);
            if from < to {
                let x = area.x + saturate(width(&source[row.range.start..from]));
                let cells = saturate(width(&source[from..to]));
                frame.patch_style(Rect::new(x, y, cells, 1), theme.style(Role::Selection));
            }
        }
        let visible = caret.row >= self.scroll && caret.row - self.scroll < height;
        if self.focused && visible {
            let y = area.y + saturate(caret.row - self.scroll);
            frame.set_cursor(Some(Cursor {
                position: Point::new(area.x + caret.col, y),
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
    }

    fn is_focused(&self) -> bool {
        self.focused
    }
}

// ========================================================================
// Functions
// ========================================================================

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

    use tuirs_core::geometry::{Point, Size};
    use tuirs_core::key::{Key, Mods};

    use super::*;
    use crate::app::{EventState, FocusTree};
    use crate::backend::{ButtonInput, PointerButton};
    use crate::testing::draw_widget;

    fn send(area: &mut TextArea, input: Input) -> TextResponse {
        let mut state = EventState::new(Instant::now(), Size::new(80, 24));
        let mut focus = FocusTree::new();
        let mut cx = EventCx::new(&mut state, &mut focus);
        area.handle(&input, &mut cx)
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
}
