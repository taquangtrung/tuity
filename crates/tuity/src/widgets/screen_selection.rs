//! Text selected off the screen itself: whatever cells a drag covers, for
//! the parts of an app whose widgets have no selection of their own.

use std::ops::RangeInclusive;

use crate::cell::{CellBuffer, CellWidth};
use crate::geometry::{Point, Rect};
use crate::style::{Role, Theme};
use crate::text::is_word_char;

use super::transcript::Granularity;
use crate::backend::{Input, PointerButton};
use crate::ui::{EventCx, Frame, Response, Widget, WidgetId};

// ========================================================================
// Constants
// ========================================================================

/// The characters borders and rules are drawn in.
const BOX_DRAWING: RangeInclusive<char> = '\u{2500}'..='\u{257F}';

// ========================================================================
// Data Structures
// ========================================================================

/// A selection of screen cells: a drag selects by cell, a double click by
/// word, a triple click by row. It holds places, not text, so clear it when
/// what is under it changes. Offer it the input nothing else took, and draw
/// it after everything it may cover.
#[derive(Debug)]
pub struct ScreenSelection {
    /// Where it was last drawn: the cells it can select.
    area: Rect,
    /// How it grows: by cell, word, or row, from the click count.
    granularity: Granularity,
    /// Its widget id.
    id: WidgetId,
    /// The cells of the press it started from, while the button is held.
    press: Option<CellSpan>,
    /// The cells selected; one cell pressed and not dragged is none.
    span: Option<CellSpan>,
    /// What a double click takes for a word.
    words: WordRule,
}

/// What a double click on the screen takes for a word.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum WordRule {
    /// Letters, digits, and underscores, as in an identifier.
    #[default]
    Identifier,
    /// Anything between blanks and box borders, so a whole path or URL.
    NonBlank,
}

/// Cells in reading order, both ends included.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct CellSpan {
    /// The last cell.
    end: Point,
    /// The first cell.
    start: Point,
}

/// What a screen selection did with an input.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum ScreenSelectionResponse {
    /// A press or a drag changed what is selected.
    Changed,
    /// The button was released after a drag over nothing but blanks: not a
    /// click, and nothing to copy.
    Empty,
    /// The input was not for it, or it was the release that ends a click.
    Ignored,
    /// The button was released over this text, to copy.
    Selected(String),
}

// ========================================================================
// ScreenSelection Implementations
// ========================================================================

impl ScreenSelection {
    /// Nothing selected.
    pub fn new(id: WidgetId) -> Self {
        Self {
            area: Rect::default(),
            granularity: Granularity::Cell,
            id,
            press: None,
            span: None,
            words: WordRule::default(),
        }
    }

    /// This selection taking words by `rule`.
    #[must_use]
    pub fn words(mut self, rule: WordRule) -> Self {
        self.set_words(rule);
        self
    }

    /// Takes words by `rule` from now on.
    pub fn set_words(&mut self, rule: WordRule) {
        self.words = rule;
    }

    /// Drops the selection, and the drag making it.
    pub fn clear(&mut self) {
        self.press = None;
        self.span = None;
    }

    /// Whether the button is held after a press it took: until the release,
    /// it should be offered input before anything else.
    pub fn is_selecting(&self) -> bool {
        self.press.is_some()
    }

    /// The first and the last cell selected, in reading order, or `None`
    /// when none is: for an app that finds the text under them itself.
    pub fn cells(&self) -> Option<(Point, Point)> {
        self.covered().map(|span| (span.start, span.end))
    }

    /// The text of `cells` the selection covers, each row's trailing blanks
    /// trimmed; `None` when it covers none.
    pub fn text(&self, cells: &CellBuffer) -> Option<String> {
        let rows: Vec<String> = self
            .rows()
            .map(|row| {
                let text: String = (row.x..row.right())
                    .filter_map(|x| cells.get(Point::new(x, row.y)))
                    .filter(|cell| cell.width != CellWidth::Continuation)
                    .map(|cell| cell.symbol.to_string())
                    .collect();
                text.trim_end().to_owned()
            })
            .collect();
        let text = rows.join("\n");
        (!text.trim().is_empty()).then_some(text)
    }

    /// The cells selected; none after a press that was not dragged.
    fn covered(&self) -> Option<CellSpan> {
        self.span
            .filter(|span| self.granularity != Granularity::Cell || self.press != Some(*span))
    }

    /// The part of each row the selection covers, top to bottom.
    fn rows(&self) -> impl Iterator<Item = Rect> + use<> {
        let area = self.area;
        self.covered().into_iter().flat_map(move |span| {
            (span.start.y..=span.end.y).map(move |y| {
                let from = match y == span.start.y {
                    true => span.start.x,
                    false => area.x,
                };
                let to = match y == span.end.y {
                    true => span.end.x.saturating_add(1),
                    false => area.right(),
                };
                Rect::new(from, y, to.saturating_sub(from), 1)
            })
        })
    }

    /// Starts selecting at `point` by the granularity `click_count` picks.
    fn press_at(&mut self, cells: &CellBuffer, point: Point, click_count: u8) {
        self.granularity = Granularity::from_clicks(click_count);
        let span = self.span_at(cells, point);
        self.press = Some(span);
        self.span = Some(span);
    }

    /// Selects from the press to `point`, held inside the area.
    fn drag_to(&mut self, cells: &CellBuffer, press: CellSpan, point: Point) {
        let head = self.span_at(cells, self.area.nearest(point));
        self.span = Some(CellSpan {
            end: later(press.end, head.end),
            start: earlier(press.start, head.start),
        });
    }

    /// The cells the granularity grows `point` to.
    fn span_at(&self, cells: &CellBuffer, point: Point) -> CellSpan {
        let at = |x| Point::new(x, point.y);
        let width_at = |x| cells.get(at(x)).map(|cell| cell.width);
        let is_word = |x: u16| {
            let lead = match width_at(x) {
                Some(CellWidth::Continuation) => x.saturating_sub(1),
                _ => x,
            };
            cells.get(at(lead)).is_some_and(|cell| {
                let symbol = cell.symbol.to_string();
                symbol.starts_with(|c| self.words.is_part(c))
            })
        };
        let last = self.area.right().saturating_sub(1);
        let (mut start, mut end) = match self.granularity {
            Granularity::Line => (self.area.x, last),
            Granularity::Word if is_word(point.x) => (
                (self.area.x..point.x)
                    .rev()
                    .take_while(|x| is_word(*x))
                    .last()
                    .unwrap_or(point.x),
                (point.x..=last)
                    .take_while(|x| is_word(*x))
                    .last()
                    .unwrap_or(point.x),
            ),
            Granularity::Cell | Granularity::Word => (point.x, point.x),
        };
        // Both halves of a wide character go together.
        if width_at(start) == Some(CellWidth::Continuation) {
            start = start.saturating_sub(1).max(self.area.x);
        }
        if width_at(end) == Some(CellWidth::Wide) {
            end = end.saturating_add(1).min(last);
        }
        CellSpan {
            end: at(end),
            start: at(start),
        }
    }
}

impl Widget for ScreenSelection {
    type Output = ();
    type Response = ScreenSelectionResponse;

    fn id(&self) -> WidgetId {
        self.id
    }

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) -> ScreenSelectionResponse {
        let Some(cells) = cx.last_frame() else {
            return ScreenSelectionResponse::Ignored;
        };
        let response = match (input, self.press) {
            (Input::PointerButton(button), _)
                if button.button == PointerButton::Left
                    && button.pressed
                    && self.area.contains(button.position) =>
            {
                self.press_at(cells, button.position, cx.click_count());
                ScreenSelectionResponse::Changed
            }
            (Input::PointerMoved(moved), Some(press))
                if moved.button == Some(PointerButton::Left) =>
            {
                self.drag_to(cells, press, moved.position);
                ScreenSelectionResponse::Changed
            }
            (Input::PointerButton(button), Some(press))
                if button.button == PointerButton::Left && !button.pressed =>
            {
                let text = self.text(cells);
                let was_dragged = self.span != Some(press);
                self.press = None;
                if text.is_none() {
                    self.span = None;
                }
                match text {
                    Some(text) => ScreenSelectionResponse::Selected(text),
                    None if was_dragged => ScreenSelectionResponse::Empty,
                    None => ScreenSelectionResponse::Ignored,
                }
            }
            // What was selected scrolls or reflows from under it.
            (Input::Wheel(_) | Input::Resized(_), _) if self.span.is_some() => {
                self.clear();
                cx.request_redraw();
                ScreenSelectionResponse::Ignored
            }
            _ => ScreenSelectionResponse::Ignored,
        };
        if !response.is_ignored() {
            cx.request_redraw();
        }
        response
    }

    /// Marks the cells selected, on popups too.
    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        self.area = area;
        let style = theme.style(Role::Selection);
        for row in self.rows() {
            let row = row.intersection(area);
            frame.patch_style(row, style);
            frame.overlay(|frame| frame.patch_style(row, style));
        }
    }

    /// No rows: it lies over what others draw.
    fn measure(&self, _width: u16, _theme: &Theme) -> usize {
        0
    }
}

// ========================================================================
// ScreenSelectionResponse Implementations
// ========================================================================

impl Response for ScreenSelectionResponse {
    fn is_ignored(&self) -> bool {
        *self == Self::Ignored
    }
}

// ========================================================================
// WordRule Implementations
// ========================================================================

impl WordRule {
    /// Whether `c` is part of a word.
    fn is_part(self, c: char) -> bool {
        match self {
            Self::Identifier => is_word_char(c),
            Self::NonBlank => !c.is_whitespace() && !BOX_DRAWING.contains(&c),
        }
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Whichever of two cells comes first in reading order.
fn earlier(a: Point, b: Point) -> Point {
    match (a.y, a.x) <= (b.y, b.x) {
        true => a,
        false => b,
    }
}

/// Whichever of two cells comes last in reading order.
fn later(a: Point, b: Point) -> Point {
    match (a.y, a.x) <= (b.y, b.x) {
        true => b,
        false => a,
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use crate::geometry::Size;
    use crate::key::Mods;
    use crate::style::Style;

    use super::*;
    use crate::backend::{ButtonInput, PointerMove, WheelInput};
    use crate::testing::TestWindow;
    use crate::ui::Application;

    /// Fixed rows, the last on the overlay, under a selection of all but
    /// the first column.
    struct Page {
        copied: Vec<String>,
        last: Option<ScreenSelectionResponse>,
        rows: Vec<&'static str>,
        selection: ScreenSelection,
    }

    impl Application for Page {
        type Message = ();

        fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
            let response = self.selection.handle(input, cx);
            if let ScreenSelectionResponse::Selected(text) = &response {
                self.copied.push(text.clone());
            }
            self.last = Some(response);
        }

        fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}

        fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
            let area = frame.area();
            let row = |y: usize| Rect::new(0, y as u16, area.width, 1);
            let (last, base) = self.rows.split_last().expect("rows");
            for (y, text) in base.iter().enumerate() {
                frame.draw_str(row(y), text, Style::new());
            }
            frame.overlay(|frame| frame.draw_str(row(base.len()), last, Style::new()));
            let (_, selectable) = area.split_left(1);
            self.selection.draw(frame, selectable, theme);
        }
    }

    fn window(rows: &[&'static str]) -> TestWindow<Page> {
        let page = Page {
            copied: Vec::new(),
            last: None,
            rows: rows.to_vec(),
            selection: ScreenSelection::new(WidgetId::new("selection")),
        };
        TestWindow::new(page, Size::new(12, rows.len() as u16))
    }

    fn button(x: u16, y: u16, pressed: bool) -> Input {
        Input::PointerButton(ButtonInput {
            button: PointerButton::Left,
            mods: Mods::NONE,
            position: Point::new(x, y),
            pressed,
        })
    }

    fn drag(x: u16, y: u16) -> Input {
        Input::PointerMoved(PointerMove {
            button: Some(PointerButton::Left),
            mods: Mods::NONE,
            position: Point::new(x, y),
        })
    }

    fn is_marked(window: &TestWindow<Page>, x: u16, y: u16) -> bool {
        let mark = Theme::dark().style(Role::Selection).bg;
        window.cell(Point::new(x, y)).style.bg == mark
    }

    #[test]
    fn test_drag_either_way_copies_the_rows_between_inside_the_area() {
        let mut window = window(&["|one two", "|three", "|four five"]);
        window.drag(Point::new(5, 0), Point::new(4, 2));
        window.drag(Point::new(4, 2), Point::new(5, 0));
        assert_eq!(window.app().copied, ["two\nthree\nfour"; 2]);
        let ends = (Point::new(5, 0), Point::new(4, 2));
        assert_eq!(window.app().selection.cells(), Some(ends));
        assert!(is_marked(&window, 5, 0) && is_marked(&window, 1, 1));
        assert!(!is_marked(&window, 4, 0) && !is_marked(&window, 0, 1));
        assert!(is_marked(&window, 4, 2), "on the overlay too");
        assert!(!is_marked(&window, 5, 2));
    }

    #[test]
    fn test_click_selects_nothing_and_drops_the_selection() {
        let mut window = window(&["|one two", "|three"]);
        window.drag(Point::new(1, 0), Point::new(3, 0));
        window.send_input(button(6, 1, true));
        assert_eq!(window.app().selection.cells(), None, "pressed, not dragged");
        window.send_input(button(6, 1, false));
        assert_eq!(window.app().copied, ["one"]);
        assert!(!is_marked(&window, 1, 0) && !is_marked(&window, 6, 1));
    }

    #[test]
    fn test_drag_over_blanks_is_told_from_a_click() {
        let mut window = window(&["|a", "|"]);
        window.drag(Point::new(4, 0), Point::new(8, 0));
        assert_eq!(window.app().last, Some(ScreenSelectionResponse::Empty));
        assert_eq!(window.app().selection.cells(), None);
        window.click(Point::new(4, 0));
        assert_eq!(window.app().last, Some(ScreenSelectionResponse::Ignored));
    }

    #[test]
    fn test_double_click_copies_a_word_of_any_length_and_triple_a_row() {
        let mut window = window(&["|a one_2-b", "|x"]);
        let word = Point::new(4, 0);
        window.click(word).click(word).click(word);
        assert_eq!(window.app().copied, ["one_2", "a one_2-b"]);
        let short = Point::new(1, 1);
        window.click(short).click(short);
        assert_eq!(window.app().copied[2..], ["x"]);
    }

    #[test]
    fn test_double_click_takes_a_whole_path_up_to_a_border_by_the_non_blank_rule() {
        let mut window = window(&["|│a/b-c.rs│", "|"]);
        let point = Point::new(4, 0);
        window.app_mut().selection.set_words(WordRule::NonBlank);
        window.click(point).click(point);
        assert_eq!(window.app().copied, ["a/b-c.rs"]);
    }

    #[test]
    fn test_drag_after_a_double_click_grows_by_whole_words() {
        let mut window = window(&["|one two six", "|"]);
        window.click(Point::new(6, 0));
        window.send_input(button(6, 0, true));
        window.send_input(drag(2, 0));
        window.send_input(button(2, 0, false));
        assert_eq!(window.app().copied, ["one two"]);
    }

    #[test]
    fn test_half_a_wide_character_takes_the_whole_of_it() {
        let mut window = window(&["|a表示b", "|"]);
        window.drag(Point::new(3, 0), Point::new(4, 0));
        assert_eq!(window.app().copied, ["表示"]);
        assert!(is_marked(&window, 2, 0) && is_marked(&window, 5, 0));
        assert!(!is_marked(&window, 1, 0) && !is_marked(&window, 6, 0));
    }

    #[test]
    fn test_wheel_drops_a_selection_whose_text_may_scroll_away() {
        let mut window = window(&["|one two", "|three"]);
        window.drag(Point::new(1, 0), Point::new(3, 0));
        assert!(is_marked(&window, 1, 0));
        window.send_input(Input::Wheel(WheelInput {
            cols: 0,
            mods: Mods::NONE,
            position: Point::new(1, 1),
            rows: 1,
        }));
        assert!(!is_marked(&window, 1, 0));
    }
}
