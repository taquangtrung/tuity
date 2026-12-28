//! [`List`]: a scrollable list of the app's rows, which the app lends it as
//! a [`ListSource`] for each call. Only the rows on screen are asked for,
//! so a list of a million rows draws as fast as a screenful.
//!
//! Up and Down move the cursor, PageUp and PageDown move it a page, Home
//! and End move it to the first and last row, and Enter activates the row
//! under it; [`List::keymap`] binds other keys or sequences. A click puts
//! the cursor on a row, a double click activates it, and the wheel scrolls.
//! With [`List::multi_select`] on, Space and Ctrl+click toggle a row, and
//! Shift with the movement keys or a click selects every row from where the
//! range started.

use std::sync::{Arc, LazyLock};

use crate::geometry::{Point, Rect};
use crate::key::{Key, KeyCode, Keymap, Mods, Resolution};
use crate::model::ListState;
use crate::style::{Role, Theme};
use crate::text::Line;

use super::actions::ListAction;
use super::bindings::Bindings;
use super::table::TableSort;
use super::text_field::{DOUBLE_CLICK, left_press};
use crate::input::Input;
use crate::ui::{EventCx, Frame, Lent, Response, Widget, WidgetId};

// ========================================================================
// Constants
// ========================================================================

/// One row up.
const ROW_UP: isize = -1;

/// One row down.
const ROW_DOWN: isize = 1;

/// One page up.
const PAGE_UP: isize = -1;

/// One page down.
const PAGE_DOWN: isize = 1;

/// The keymap a list without one of its own uses.
static DEFAULT_KEYMAP: LazyLock<Keymap<ListAction>> = LazyLock::new(List::default_keymap);

// ========================================================================
// Data Structures
// ========================================================================

/// A virtualized list: a cursor on one of the source's rows, and, with
/// multi-select on, a set of selected rows. Enter reports the row under
/// the cursor.
#[derive(Clone, Debug)]
pub struct List {
    /// Where the rows were last drawn, for the pointer.
    area: Rect,
    /// Whether it has the keyboard.
    pub(super) focused: bool,
    /// Its id.
    pub(super) id: WidgetId,
    /// The app's keymap, or [`List::default_keymap`], and the sequence
    /// begun on it.
    keys: Bindings<ListAction>,
    /// Whether rows can be selected as well as pointed at.
    multi_select: bool,
    /// The cursor, selection, and scroll over the rows.
    state: ListState,
}

/// What a list did with an input.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum ListResponse {
    /// Enter or a double click activated the row at this index.
    Activated(usize),
    /// The input was not for the list.
    Ignored,
    /// The cursor moved, the list scrolled, or a range selection changed.
    Moved,
    /// A click on a column title of a [`Table`](super::Table) asked for its
    /// rows in this order; a list never answers it.
    SortRequested(TableSort),
    /// Space or Ctrl+click selected or deselected the row at this index.
    Toggled(usize),
}

// ========================================================================
// Traits
// ========================================================================

/// The rows a [`List`] shows, by index.
pub trait ListSource {
    /// How many rows there are.
    fn len(&self) -> usize;

    /// Whether there are no rows.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The line row `index` shows, styled by `theme`. Asked for only the
    /// rows on screen, each frame, so it should be cheap.
    fn line(&self, index: usize, theme: &Theme) -> Line;
}

// ========================================================================
// List Implementations
// ========================================================================

impl List {
    /// A list with the cursor on its first row and multi-select off.
    pub fn new(id: WidgetId) -> Self {
        Self {
            area: Rect::default(),
            focused: false,
            id,
            keys: Bindings::new(),
            multi_select: false,
            state: ListState::new(0),
        }
    }

    /// The keys a list binds unless given a keymap: Up, Down, PageUp,
    /// PageDown, Home, End, and Enter to activate the row under the cursor.
    /// Shift with a key bound to a move, or the capital of a letter bound
    /// to one (`J` for `j`) while the capital is unbound, extends the
    /// range, and Space toggles a row, in a multi-select list;
    /// [`ListAction::Cancel`] leaves its key unused. A copy, for the app to
    /// change and hand to [`List::keymap`].
    pub fn default_keymap() -> Keymap<ListAction> {
        let plain = |code| Key::new(code, Mods::NONE);
        Keymap::from_iter([
            (plain(KeyCode::Up), ListAction::Up),
            (plain(KeyCode::Down), ListAction::Down),
            (plain(KeyCode::PageUp), ListAction::PageUp),
            (plain(KeyCode::PageDown), ListAction::PageDown),
            (plain(KeyCode::Home), ListAction::Home),
            (plain(KeyCode::End), ListAction::End),
            (plain(KeyCode::Enter), ListAction::Choose),
        ])
    }

    /// This list running the actions `keymap` binds instead of those of
    /// [`List::default_keymap`].
    #[must_use]
    pub fn keymap(mut self, keymap: Arc<Keymap<ListAction>>) -> Self {
        self.set_keymap(Some(keymap));
        self
    }

    /// Runs the actions `keymap` binds from now on, or those of
    /// [`List::default_keymap`] when `None`. A keymap other than the one
    /// the list runs forgets any sequence begun on it.
    pub fn set_keymap(&mut self, keymap: Option<Arc<Keymap<ListAction>>>) {
        self.keys.set(keymap);
    }

    /// This list lent `source`, the rows it shows, for one call.
    pub fn lend<'a, S: ListSource>(&'a mut self, source: &'a S) -> Lent<'a, Self, &'a S> {
        Lent::new(self, source)
    }

    /// This list with multi-select turned on or off.
    #[must_use]
    pub fn multi_select(mut self, on: bool) -> Self {
        self.set_multi_select(on);
        self
    }

    /// Turns multi-select on or off; turning it off deselects every row.
    pub fn set_multi_select(&mut self, on: bool) {
        if !on {
            self.state.clear_selection();
        }
        self.multi_select = on;
    }

    /// Whether rows can be selected as well as pointed at.
    pub fn is_multi_select(&self) -> bool {
        self.multi_select
    }

    /// The row the cursor is on; 0 in an empty list.
    pub fn cursor(&self) -> usize {
        self.state.cursor()
    }

    /// The row at `point` of the screen, by where the list was last drawn
    /// and how it is scrolled; `None` off the list or below its last row.
    /// For an app that acts on the pointer itself, such as on a release.
    pub fn row_at(&self, point: Point) -> Option<usize> {
        let down = self.area.contains(point).then(|| point.y - self.area.y)?;
        let row = self.state.scroll() + usize::from(down);
        self.state.visible_rows().contains(&row).then_some(row)
    }

    /// The cursor, selection, and scroll.
    pub fn state(&self) -> &ListState {
        &self.state
    }

    /// The cursor, selection, and scroll, for the app to move or select.
    pub fn state_mut(&mut self) -> &mut ListState {
        &mut self.state
    }

    /// Reacts to `input` over a list of `count` rows drawn last at the area
    /// [`List::draw_rows`] was given.
    pub(super) fn handle_rows(
        &mut self,
        count: usize,
        input: &Input,
        cx: &mut EventCx<'_>,
    ) -> ListResponse {
        self.state.set_count(count);
        match input {
            Input::Key(key) => self.press_key(count, *key),
            Input::PointerButton(button) => {
                let pressed = left_press(button, self.area).is_some();
                let Some(row) = self.row_at(button.position).filter(|_| pressed) else {
                    return ListResponse::Ignored;
                };
                // The row is in sight: moving the cursor to it must not
                // scroll another row under the pointer.
                match (self.multi_select, button.mods) {
                    (true, Mods::CTRL) => {
                        self.state.point_at(row);
                        self.toggle(row)
                    }
                    (true, Mods::SHIFT) => self.move_by(true, |state| state.point_at(row)),
                    _ if cx.click_count() == DOUBLE_CLICK => {
                        self.state.point_at(row);
                        ListResponse::Activated(row)
                    }
                    _ => self.move_by(false, |state| state.point_at(row)),
                }
            }
            Input::Wheel(wheel) if wheel.rows != 0 && self.area.contains(wheel.position) => {
                self.state.scroll_by(isize::from(wheel.rows));
                ListResponse::Moved
            }
            _ => ListResponse::Ignored,
        }
    }

    /// Gives the list the keyboard, or takes it away and with it the
    /// sequence begun.
    pub(super) fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
        self.keys.set_focused(focused);
    }

    /// Draws the rows of a list of `count` that fit in `area`, each by
    /// `draw_row` given the row's area and index, then lays the selection
    /// styles over them. An empty list draws nothing.
    pub(super) fn draw_rows(
        &mut self,
        count: usize,
        frame: &mut Frame<'_>,
        area: Rect,
        theme: &Theme,
        mut draw_row: impl FnMut(&mut Frame<'_>, Rect, usize),
    ) {
        self.area = area;
        self.state.set_count(count);
        self.state.set_visible(usize::from(area.height));
        if count == 0 {
            return;
        }
        frame.fill(area, theme.style(Role::Text));
        for (y, row) in (area.y..area.bottom()).zip(self.state.visible_rows()) {
            let row_area = Rect::new(area.x, y, area.width, 1);
            draw_row(frame, row_area, row);
            let is_cursor = row == self.state.cursor();
            if is_cursor || self.state.is_selected(row) {
                frame.patch_style(row_area, theme.style(Role::Selection));
            }
            if is_cursor && self.multi_select {
                frame.patch_style(row_area, theme.style(Role::Accent));
            }
        }
    }

    /// Runs the action `key` is bound to over `count` rows. A key beginning
    /// a bound sequence answers [`ListResponse::Moved`] and waits for the
    /// next; when the sequence fails, its keys are answered as keys bound
    /// to nothing.
    fn press_key(&mut self, count: usize, key: Key) -> ListResponse {
        let press = self.keys.press(&DEFAULT_KEYMAP, key);
        let mut replayed = ListResponse::Ignored;
        for earlier in press.abandoned {
            let response = self.press_unbound(count, earlier);
            if !response.is_ignored() {
                replayed = response;
            }
        }
        let response = match press.resolution {
            Resolution::Matched(action) => self.run(count, action, false),
            Resolution::Cancelled | Resolution::Pending => ListResponse::Moved,
            Resolution::NoMatch => self.press_unbound(count, key),
        };
        match response.is_ignored() {
            true => replayed,
            false => response,
        }
    }

    /// Answers a key bound to nothing over `count` rows: Space toggles the
    /// row under the cursor in a multi-select list, and Shift with a key
    /// bound to a move, or the capital of a letter bound to one, makes the
    /// move, extending the range.
    fn press_unbound(&mut self, count: usize, key: Key) -> ListResponse {
        if key == Key::char(' ') && self.multi_select && count > 0 {
            return self.toggle(self.state.cursor());
        }
        let Some(unshifted) = unshifted(key) else {
            return ListResponse::Ignored;
        };
        match self.keys.keymap(&DEFAULT_KEYMAP).action(unshifted) {
            Some(action) => self.run(count, action, true),
            None => ListResponse::Ignored,
        }
    }

    /// Carries out `action` over `count` rows; with `extend`, a move
    /// extends the range, as [`List::move_by`] does, and nothing activates.
    fn run(&mut self, count: usize, action: ListAction, extend: bool) -> ListResponse {
        match action {
            ListAction::Cancel => ListResponse::Ignored,
            ListAction::Choose if !extend && count > 0 => {
                ListResponse::Activated(self.state.cursor())
            }
            ListAction::Choose => ListResponse::Ignored,
            ListAction::Down => self.move_by(extend, |state| state.move_cursor(ROW_DOWN)),
            ListAction::End => self.move_by(extend, |state| state.set_cursor(usize::MAX)),
            ListAction::Home => self.move_by(extend, |state| state.set_cursor(0)),
            ListAction::PageDown => self.move_by(extend, |state| state.page(PAGE_DOWN)),
            ListAction::PageUp => self.move_by(extend, |state| state.page(PAGE_UP)),
            ListAction::Up => self.move_by(extend, |state| state.move_cursor(ROW_UP)),
        }
    }

    /// Moves the cursor with `step`. With `extend`, in a multi-select list,
    /// the rows from the range's anchor (the cursor's row before the move,
    /// when no range runs) to the cursor are selected; without, the range
    /// ends, its rows staying selected.
    fn move_by(&mut self, extend: bool, step: impl FnOnce(&mut ListState)) -> ListResponse {
        let extend = extend && self.multi_select;
        match extend {
            true if self.state.anchor().is_none() => self.state.set_anchor(Some(self.cursor())),
            true => {}
            false => self.state.set_anchor(None),
        }
        step(&mut self.state);
        if extend {
            self.state.select_to(self.state.cursor());
        }
        ListResponse::Moved
    }

    /// Toggles whether `row` is selected.
    fn toggle(&mut self, row: usize) -> ListResponse {
        self.state.toggle_selected(row);
        ListResponse::Toggled(row)
    }
}

impl<S: ListSource> Widget for Lent<'_, List, &S> {
    type Response = ListResponse;
    type Output = ();

    fn id(&self) -> WidgetId {
        self.widget.id
    }

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) -> ListResponse {
        self.widget.handle_rows(self.model.len(), input, cx)
    }

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        frame.focus().register(self.widget.id, area);
        let source = self.model;
        self.widget
            .draw_rows(source.len(), frame, area, theme, |frame, row_area, row| {
                frame.draw_line(row_area, &source.line(row, theme));
            });
    }

    fn measure(&self, _width: u16, _theme: &Theme) -> usize {
        self.model.len()
    }

    fn set_focused(&mut self, focused: bool) {
        self.widget.set_focused(focused);
    }

    fn is_focused(&self) -> bool {
        self.widget.focused
    }
}

// ========================================================================
// ListResponse Implementations
// ========================================================================

impl Response for ListResponse {
    fn is_ignored(&self) -> bool {
        *self == Self::Ignored
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The key `key` is the shifted form of: the key without Shift, or for a
/// capital letter, which arrives without Shift, its lowercase; `None` for
/// any other key.
fn unshifted(key: Key) -> Option<Key> {
    match key.code {
        KeyCode::Char(c) if key.mods == Mods::NONE && c.is_uppercase() => {
            let mut lower = c.to_lowercase();
            match (lower.next(), lower.next()) {
                (Some(lower), None) => Some(Key::char(lower)),
                _ => None,
            }
        }
        _ if key.mods == Mods::SHIFT => Some(Key::new(key.code, Mods::NONE)),
        _ => None,
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use crate::geometry::{Point, Size};
    use crate::style::Style;

    use super::*;
    use crate::testing::TestWindow;
    use crate::ui::Application;

    /// The screen: five rows, far fewer than `ROWS`.
    const SCREEN: Size = Size::new(12, 5);

    /// The rows the source has.
    const ROWS: usize = 100;

    /// Rows named by their index, counting how many lines were asked for.
    struct Numbers {
        asked: Cell<usize>,
        count: usize,
    }

    impl ListSource for Numbers {
        fn len(&self) -> usize {
            self.count
        }

        fn line(&self, index: usize, _theme: &Theme) -> Line {
            self.asked.set(self.asked.get() + 1);
            Line::raw(format!("Row {index}"))
        }
    }

    /// An app showing one list over the whole screen, recording what it
    /// reported last.
    struct ListApp {
        list: List,
        response: Option<ListResponse>,
        rows: Numbers,
    }

    impl Application for ListApp {
        type Message = ();

        fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
            let response = self.list.lend(&self.rows).handle(input, cx);
            if !response.is_ignored() {
                self.response = Some(response);
            }
            cx.request_redraw();
        }

        fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}

        fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
            let area = frame.area();
            self.list.lend(&self.rows).draw(frame, area, theme);
        }
    }

    /// A window showing a list of `count` rows.
    fn window(list: List, count: usize) -> TestWindow<ListApp> {
        let rows = Numbers {
            asked: Cell::new(0),
            count,
        };
        let app = ListApp {
            list,
            response: None,
            rows,
        };
        TestWindow::new(app, SCREEN)
    }

    /// The style of the first cell of `text` on screen.
    fn style_of(window: &TestWindow<ListApp>, text: &str) -> Style {
        window.cell(window.find(text).expect("drawn")).style
    }

    #[test]
    fn test_only_the_rows_on_screen_are_asked_for_and_drawn() {
        let window = window(List::new(WidgetId::new("list")), ROWS);
        let shown = ["Row 0", "Row 1", "Row 2", "Row 3", "Row 4"];
        assert_eq!(window.rows(), shown);
        let asked = window.app().rows.asked.get();
        assert_eq!(asked % shown.len(), 0, "a whole screenful per frame");
        assert!(asked < ROWS, "{asked} lines asked for");
    }

    #[test]
    fn test_moving_past_the_bottom_scrolls_the_cursor_into_view() {
        let mut window = window(List::new(WidgetId::new("list")), ROWS);
        window.key("<down> <down> <down> <down> <down> <down>");
        let cursor = window.find("Row 6").expect("the cursor row is drawn");
        assert_eq!(
            window.cell(cursor).style,
            Theme::default().style(Role::Selection)
        );
        assert_eq!(window.app().list.cursor(), 6);
        window.key("<end>");
        assert_eq!(window.rows()[4], "Row 99");
        window.key("<home>");
        assert_eq!(window.rows()[0], "Row 0");
    }

    #[test]
    fn test_paging_moves_the_cursor_a_screen_less_one_row() {
        let mut window = window(List::new(WidgetId::new("list")), ROWS);
        window.key("<pagedown>");
        assert_eq!(window.app().list.cursor(), 4);
    }

    #[test]
    fn test_a_click_puts_the_cursor_on_the_row_under_it() {
        let mut window = window(List::new(WidgetId::new("list")), ROWS);
        window.wheel(Point::new(0, 0), 10);
        window.click(Point::new(0, 3));
        assert_eq!(window.app().list.cursor(), 13);
        assert_eq!(window.app().response, Some(ListResponse::Moved));
    }

    #[test]
    fn test_a_double_click_activates_the_row() {
        let mut window = window(List::new(WidgetId::new("list")), ROWS);
        window.click(Point::new(0, 2)).click(Point::new(0, 2));
        assert_eq!(window.app().response, Some(ListResponse::Activated(2)));
    }

    #[test]
    fn test_a_click_near_the_edge_keeps_the_row_under_the_pointer() {
        let mut window = window(List::new(WidgetId::new("list")), ROWS);
        window.click(Point::new(0, 4));
        assert_eq!(window.app().list.cursor(), 4);
        assert_eq!(window.rows()[4], "Row 4", "the click scrolled nothing");
        window.click(Point::new(0, 4));
        assert_eq!(window.app().response, Some(ListResponse::Activated(4)));
        window.key("<down>");
        assert_eq!(window.rows()[4], "Row 7", "a key keeps the margin");
    }

    #[test]
    fn test_the_wheel_scrolls_and_drags_the_cursor_along() {
        let mut window = window(List::new(WidgetId::new("list")), ROWS);
        window.wheel(Point::new(0, 0), 20);
        assert_eq!(window.rows()[0], "Row 20");
        assert!(
            window
                .app()
                .list
                .state()
                .visible_rows()
                .contains(&window.app().list.cursor())
        );
    }

    #[test]
    fn test_enter_activates_the_row_under_the_cursor() {
        let mut window = window(List::new(WidgetId::new("list")), ROWS);
        window.key("<down> <down> <cr>");
        assert_eq!(window.app().response, Some(ListResponse::Activated(2)));
    }

    #[test]
    fn test_an_empty_list_draws_nothing_and_ignores_enter() {
        let mut window = window(List::new(WidgetId::new("list")), 0);
        assert!(window.rows().iter().all(String::is_empty));
        window.key("<cr>");
        assert_eq!(window.app().response, None);
    }

    #[test]
    fn test_space_toggles_and_shift_extends_only_with_multi_select() {
        let mut window = window(List::new(WidgetId::new("list")), ROWS);
        window.key("SPC S-<down>");
        assert_eq!(window.app().list.state().selected().count(), 0);
        let mut window = window_multi();
        window.key("SPC");
        assert_eq!(window.app().response, Some(ListResponse::Toggled(0)));
        window.key("<down> <down> S-<down> S-<down>");
        let selected: Vec<_> = window.app().list.state().selected().collect();
        assert_eq!(selected, [0, 2, 3, 4]);
        let selection = Theme::default().style(Role::Selection);
        assert_eq!(style_of(&window, "Row 2").bg, selection.bg);
        assert_eq!(style_of(&window, "Row 5").bg, None, "row 5 is not selected");
    }

    #[test]
    fn test_an_unbound_capital_of_a_letter_bound_to_a_move_extends_the_range() {
        let mut keymap = List::default_keymap();
        keymap.bind_notation("j", ListAction::Down).unwrap();
        keymap.bind_notation("K", ListAction::End).unwrap();
        let list = List::new(WidgetId::new("list"))
            .multi_select(true)
            .keymap(Arc::new(keymap));
        let mut window = window(list, ROWS);
        window.key("j J J");
        let selected: Vec<_> = window.app().list.state().selected().collect();
        assert_eq!(selected, [1, 2, 3]);
        window.key("K");
        assert_eq!(window.app().list.cursor(), ROWS - 1, "a bound capital runs");
        let selected: Vec<_> = window.app().list.state().selected().collect();
        assert_eq!(selected, [1, 2, 3], "and ends the range");
    }

    #[test]
    fn test_a_bound_sequence_jumps_to_the_top() {
        let mut keymap = List::default_keymap();
        keymap.bind_notation("g g", ListAction::Home).unwrap();
        let list = List::new(WidgetId::new("list")).keymap(Arc::new(keymap));
        let mut window = window(list, ROWS);
        window.key("<down> <down> <down>");
        window.app_mut().response = None;
        window.key("g");
        assert_eq!(window.app().list.cursor(), 3, "a prefix only waits");
        assert_eq!(window.app().response, Some(ListResponse::Moved));
        window.key("g");
        assert_eq!(window.app().list.cursor(), 0);
    }

    #[test]
    fn test_a_failed_sequence_drops_its_prefix_and_answers_the_key_alone() {
        let mut keymap = List::default_keymap();
        keymap.bind_notation("g g", ListAction::Home).unwrap();
        let list = List::new(WidgetId::new("list")).keymap(Arc::new(keymap));
        let mut window = window(list, ROWS);
        window.key("<down> <down> g x");
        assert_eq!(window.app().list.cursor(), 2);
        window.key("g <down>");
        assert_eq!(window.app().list.cursor(), 3);
        window.key("g <esc> g");
        assert_eq!(window.app().list.cursor(), 3, "escape gave the prefix up");
        window.key("g");
        assert_eq!(window.app().list.cursor(), 0);
    }

    #[test]
    fn test_losing_focus_forgets_a_begun_sequence() {
        let mut keymap = List::default_keymap();
        keymap.bind_notation("g g", ListAction::Home).unwrap();
        let list = List::new(WidgetId::new("list")).keymap(Arc::new(keymap));
        let mut window = window(list, ROWS);
        window.key("<down> <down> g");
        let app = window.app_mut();
        app.list.lend(&app.rows).set_focused(false);
        app.list.lend(&app.rows).set_focused(true);
        window.key("g");
        assert_eq!(window.app().list.cursor(), 2, "the g before is forgotten");
        window.key("g");
        assert_eq!(window.app().list.cursor(), 0);
    }

    /// A window showing a multi-select list of `ROWS` rows.
    fn window_multi() -> TestWindow<ListApp> {
        window(List::new(WidgetId::new("list")).multi_select(true), ROWS)
    }
}
