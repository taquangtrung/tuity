//! [`Select`]: the chosen option of a list, which opens a list below
//! itself to choose another. It is controlled: it reports the option the
//! user chose, and shows the option it is given.
//!
//! Closed, a click or Enter or Space opens the list. Open, Up and Down move
//! the highlight, PageUp and PageDown move it a page, Home and End move it
//! to the first and last option, Enter or Space or a click on a row
//! chooses, and Escape or losing the keyboard closes it. The keys are the
//! defaults of [`Select::default_activate_keymap`] and
//! [`Select::default_keymap`], which an app can rebind. The list is drawn
//! on the overlay layer, above everything drawn after the select; one
//! longer than the screen scrolls, with the wheel or by following the
//! highlight.

use std::sync::{Arc, LazyLock};

use crate::geometry::{Point, Rect, Size};
use crate::key::{Key, KeyCode, Keymap, Mods, Resolution};
use crate::model::ListState;
use crate::style::{Role, Theme};
use crate::text::Line;

use super::actions::{ActivateAction, ListAction};
use super::bindings::Bindings;
use super::button::{ButtonResponse, activate_bindings, activation, rest_of};
use super::popup::{Placement, Popup};
use super::text_field::{left_press, saturate};
use crate::backend::Input;
use crate::ui::{EventCx, Frame, Response, Widget, WidgetId};

// ========================================================================
// Constants
// ========================================================================

/// Drawn after the chosen option, to say it opens.
const ARROW: &str = " ▾";

/// The rows a closed select takes.
const SELECT_ROWS: usize = 1;

/// The child of a select's id its list is drawn under.
const LIST_CHILD: usize = 1;

/// One row up.
const ROW_UP: isize = -1;

/// One row down.
const ROW_DOWN: isize = 1;

/// One page up.
const PAGE_UP: isize = -1;

/// One page down.
const PAGE_DOWN: isize = 1;

/// The keymap a select without one of its own uses.
static DEFAULT_KEYMAP: LazyLock<Keymap<ListAction>> = LazyLock::new(Select::default_keymap);

// ========================================================================
// Data Structures
// ========================================================================

/// A select.
#[derive(Clone, Debug)]
pub struct Select {
    /// The app's keymap for the closed select, or
    /// [`Select::default_activate_keymap`], and the sequence begun on it.
    activate_keys: Bindings<ActivateAction>,
    /// Where it was last drawn.
    area: Rect,
    /// The option shown.
    chosen: usize,
    /// Whether it has the keyboard.
    focused: bool,
    /// Its id.
    id: WidgetId,
    /// The app's keymap for the open list, or [`Select::default_keymap`],
    /// and the sequence begun on it.
    keys: Bindings<ListAction>,
    /// The option the open list highlights, and its scroll.
    list: ListState,
    /// Where the open list was last drawn.
    list_area: Rect,
    /// Whether the list is open.
    open: bool,
    /// The options.
    options: Vec<Line>,
}

/// What a select did with an input.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum SelectResponse {
    /// The option at this index was chosen; the list closed.
    Chosen(usize),
    /// The input was not for it.
    Ignored,
    /// The list opened, closed, or moved its highlight.
    Used,
}

// ========================================================================
// Select Implementations
// ========================================================================

impl Select {
    /// A closed select of `options`, showing the first.
    pub fn new(id: WidgetId, options: Vec<Line>) -> Self {
        Self {
            activate_keys: Bindings::new(),
            area: Rect::default(),
            chosen: 0,
            focused: false,
            id,
            keys: Bindings::new(),
            list: ListState::new(options.len()),
            list_area: Rect::default(),
            open: false,
            options,
        }
    }

    /// The keys an open select binds unless given a keymap: Up, Down,
    /// PageUp, PageDown, Home, End, Enter and Space to choose, and Escape to
    /// close. A copy, for the app to change and hand to [`Select::keymap`].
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
            (Key::char(' '), ListAction::Choose),
            (plain(KeyCode::Escape), ListAction::Cancel),
        ])
    }

    /// This select running the actions `keymap` binds while open instead of
    /// those of [`Select::default_keymap`].
    #[must_use]
    pub fn keymap(mut self, keymap: Arc<Keymap<ListAction>>) -> Self {
        self.set_keymap(Some(keymap));
        self
    }

    /// Runs the actions `keymap` binds while open from now on, or those of
    /// [`Select::default_keymap`] when `None`. A keymap other than the one
    /// the select runs forgets any sequence begun on it.
    pub fn set_keymap(&mut self, keymap: Option<Arc<Keymap<ListAction>>>) {
        self.keys.set(keymap);
    }

    /// The keys a closed select binds unless given a keymap: Enter and
    /// Space to open. A copy, for the app to change and hand to
    /// [`Select::activate_keymap`].
    pub fn default_activate_keymap() -> Keymap<ActivateAction> {
        activate_bindings()
    }

    /// This select opening by the keys `keymap` binds while closed instead
    /// of those of [`Select::default_activate_keymap`].
    #[must_use]
    pub fn activate_keymap(mut self, keymap: Arc<Keymap<ActivateAction>>) -> Self {
        self.set_activate_keymap(Some(keymap));
        self
    }

    /// Opens by the keys `keymap` binds while closed from now on, or those
    /// of [`Select::default_activate_keymap`] when `None`. A keymap other
    /// than the one the select runs forgets any sequence begun on it.
    pub fn set_activate_keymap(&mut self, keymap: Option<Arc<Keymap<ActivateAction>>>) {
        self.activate_keys.set(keymap);
    }

    /// The option shown.
    pub fn chosen(&self) -> usize {
        self.chosen
    }

    /// Shows option `index`, held to the options there are.
    pub fn set_chosen(&mut self, index: usize) {
        self.chosen = index.min(self.options.len().saturating_sub(1));
    }

    /// Replaces the options, keeping the shown index where it still fits.
    pub fn set_options(&mut self, options: Vec<Line>) {
        self.options = options;
        self.set_chosen(self.chosen);
        self.list.set_count(self.options.len());
    }

    /// Whether the list is open.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The columns it takes on one row: its widest option and the arrow.
    pub fn width(&self) -> u16 {
        self.widest()
            .saturating_add(saturate(ARROW.chars().count()))
    }

    /// The widest option, in columns.
    fn widest(&self) -> u16 {
        saturate(self.options.iter().map(Line::width).max().unwrap_or(0))
    }

    /// Opens or closes the list, highlighting the shown option on opening;
    /// a sequence begun before is forgotten, as the keys change meaning.
    fn set_open(&mut self, open: bool) {
        self.open = open;
        self.activate_keys.clear();
        self.keys.clear();
        self.list.set_cursor(self.chosen);
    }

    /// Reacts to `input` while the list is open.
    fn handle_open(&mut self, input: &Input) -> SelectResponse {
        match input {
            Input::Key(key) => match self.keys.press(&DEFAULT_KEYMAP, *key).resolution {
                Resolution::Matched(ListAction::Cancel) => self.set_open(false),
                Resolution::Matched(ListAction::Choose) => return self.choose(self.list.cursor()),
                Resolution::Matched(ListAction::Down) => self.list.move_cursor(ROW_DOWN),
                Resolution::Matched(ListAction::End) => self.list.set_cursor(usize::MAX),
                Resolution::Matched(ListAction::Home) => self.list.set_cursor(0),
                Resolution::Matched(ListAction::PageDown) => self.list.page(PAGE_DOWN),
                Resolution::Matched(ListAction::PageUp) => self.list.page(PAGE_UP),
                Resolution::Matched(ListAction::Up) => self.list.move_cursor(ROW_UP),
                Resolution::Cancelled | Resolution::Pending => {}
                Resolution::NoMatch => return SelectResponse::Ignored,
            },
            Input::PointerButton(button) => match left_press(button, self.list_area) {
                Some(point) => return self.choose(self.list.scroll() + usize::from(point.y)),
                None if left_press(button, self.area).is_some() => self.set_open(false),
                None => return SelectResponse::Ignored,
            },
            Input::Wheel(wheel) if wheel.rows != 0 && self.list_area.contains(wheel.position) => {
                self.list.scroll_by(isize::from(wheel.rows));
            }
            _ => return SelectResponse::Ignored,
        }
        SelectResponse::Used
    }

    /// Closes the list, choosing option `index`.
    fn choose(&mut self, index: usize) -> SelectResponse {
        self.set_open(false);
        match index < self.options.len() {
            true => SelectResponse::Chosen(index),
            false => SelectResponse::Used,
        }
    }

    /// Draws the open list below the select: the rows of it that fit on
    /// screen, scrolled to keep the highlight in sight.
    fn draw_list(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        let width = self.widest().max(self.area.width);
        let height = saturate(self.options.len());
        let anchor = Point::new(self.area.x, self.area.y);
        let mut popup = Popup::new(
            self.id.child(LIST_CHILD),
            Placement::Below(anchor),
            Size::new(width, height),
        );
        let (options, list, id) = (&self.options, &mut self.list, self.id);
        self.list_area = popup.show(frame, theme, |frame, rect| {
            frame.focus().register_hit(id, rect);
            list.set_visible(usize::from(rect.height));
            for (y, index) in (rect.y..rect.bottom()).zip(list.visible_rows()) {
                let option = &options[index];
                let row = Rect::new(rect.x, y, rect.width, 1);
                let role = match index == list.cursor() {
                    true => Role::Selection,
                    false => Role::Text,
                };
                frame.fill(row, theme.style(role));
                let mut line = option.clone();
                line.style = theme.style(role).patch(line.style);
                frame.draw_line(row, &line);
            }
            rect
        });
    }
}

impl Widget for Select {
    type Response = SelectResponse;
    type Output = ();

    fn id(&self) -> WidgetId {
        self.id
    }

    fn handle(&mut self, input: &Input, _cx: &mut EventCx<'_>) -> SelectResponse {
        if self.open {
            return self.handle_open(input);
        }
        match activation(input, self.area, self.focused, &mut self.activate_keys) {
            ButtonResponse::Pressed if !self.options.is_empty() => {
                self.set_open(true);
                SelectResponse::Used
            }
            ButtonResponse::Used => SelectResponse::Used,
            ButtonResponse::Ignored | ButtonResponse::Pressed => SelectResponse::Ignored,
        }
    }

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        self.area = area;
        frame.focus().register(self.id, area);
        let role = match self.focused {
            true => Role::Selection,
            false => Role::Accent,
        };
        let style = theme.style(role);
        let mut line = self.options.get(self.chosen).cloned().unwrap_or_default();
        line.style = style.patch(line.style);
        let x = area.x + frame.draw_line(area, &line);
        frame.draw_str(rest_of(area, x), ARROW, style);
        if self.open {
            self.draw_list(frame, theme);
        }
    }

    fn measure(&self, _width: u16, _theme: &Theme) -> usize {
        SELECT_ROWS
    }

    fn set_focused(&mut self, focused: bool) {
        if !focused && self.open {
            self.set_open(false);
        }
        self.focused = focused;
        self.activate_keys.set_focused(focused);
        self.keys.set_focused(focused);
    }

    fn is_focused(&self) -> bool {
        self.focused
    }
}

// ========================================================================
// SelectResponse Implementations
// ========================================================================

impl Response for SelectResponse {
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

    use super::*;
    use crate::testing::TestWindow;
    use crate::ui::{Application, EventState, FocusTree};

    /// The screen: too short for the list below the select, which covers
    /// it from the top.
    const SCREEN: Size = Size::new(12, 6);

    /// The options shown, far more than fit on `SCREEN`.
    const OPTIONS: usize = 100;

    /// An app showing one select on its top row and recording the choice.
    struct SelectApp {
        chosen: Option<usize>,
        select: Select,
    }

    impl Application for SelectApp {
        type Message = ();

        fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
            if let SelectResponse::Chosen(index) = self.select.handle(input, cx) {
                self.chosen = Some(index);
            }
            cx.request_redraw();
        }

        fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}

        fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
            let area = Rect::new(0, 0, SCREEN.width, 1);
            self.select.draw(frame, area, theme);
        }
    }

    /// A window showing a select of `OPTIONS` options, its list open.
    fn open_window() -> TestWindow<SelectApp> {
        let options = (0..OPTIONS)
            .map(|index| Line::raw(format!("Item {index}")))
            .collect();
        let app = SelectApp {
            chosen: None,
            select: Select::new(WidgetId::new("select"), options),
        };
        let mut window = TestWindow::new(app, SCREEN);
        window.click(Point::new(0, 0));
        assert!(window.app().select.is_open());
        let shown = ["Item 0", "Item 1", "Item 2", "Item 3", "Item 4", "Item 5"];
        assert_eq!(window.rows(), shown);
        window
    }

    #[test]
    fn test_moving_down_past_the_bottom_scrolls_the_highlight_into_sight() {
        let mut window = open_window();
        for _ in 0..10 {
            window.key("<down>");
        }
        let highlighted = window.find("Item 10").expect("the highlight is drawn");
        let selection = Theme::default().style(Role::Selection);
        assert_eq!(window.cell(highlighted).style, selection);
        window.key("<cr>");
        assert_eq!(window.app().chosen, Some(10));
    }

    #[test]
    fn test_clicking_a_scrolled_row_chooses_the_option_drawn_there() {
        let mut window = open_window();
        window.key("<end>");
        let last = window.find("Item 99").expect("the last option is drawn");
        assert_eq!(last.y, SCREEN.height - 1);
        let above = window.find("Item 97").expect("drawn");
        window.click(above);
        assert_eq!(window.app().chosen, Some(97));
    }

    #[test]
    fn test_the_wheel_scrolls_the_list_and_clicks_follow_the_scroll() {
        let mut window = open_window();
        window.wheel(Point::new(0, 2), 3);
        assert_eq!(window.rows()[0], "Item 3");
        window.click(Point::new(0, 0));
        assert_eq!(window.app().chosen, Some(3));
    }

    fn press(select: &mut Select, notation: &str) -> SelectResponse {
        let mut state = EventState::new(Instant::now(), SCREEN);
        let mut focus = FocusTree::new();
        let mut cx = EventCx::new(&mut state, &mut focus);
        select.handle(&Input::Key(notation.parse().unwrap()), &mut cx)
    }

    #[test]
    fn test_a_rebound_choose_key_frees_space_in_the_open_list() {
        let mut keymap = Select::default_keymap();
        keymap.unbind_notation("<space>").unwrap();
        keymap.bind_notation("j", ListAction::Down).unwrap();
        let options = vec![Line::raw("a"), Line::raw("b")];
        let mut select = Select::new(WidgetId::new("select"), options).keymap(Arc::new(keymap));
        select.set_open(true);
        assert_eq!(press(&mut select, "<space>"), SelectResponse::Ignored);
        assert_eq!(press(&mut select, "j"), SelectResponse::Used);
        assert_eq!(press(&mut select, "<cr>"), SelectResponse::Chosen(1));
    }

    #[test]
    fn test_a_rebound_activation_key_opens_and_an_unbound_space_is_left_unused() {
        let mut keymap = Select::default_activate_keymap();
        keymap.unbind_notation("<space>").unwrap();
        keymap.bind_notation("o", ActivateAction::Activate).unwrap();
        let options = vec![Line::raw("a"), Line::raw("b")];
        let mut select =
            Select::new(WidgetId::new("select"), options).activate_keymap(Arc::new(keymap));
        select.set_focused(true);
        assert_eq!(press(&mut select, "<space>"), SelectResponse::Ignored);
        assert!(!select.is_open());
        assert_eq!(press(&mut select, "o"), SelectResponse::Used);
        assert!(select.is_open());
    }

    #[test]
    fn test_key_sequences_open_the_select_and_move_the_open_list() {
        let mut activate = Select::default_activate_keymap();
        activate
            .bind_notation("g g", ActivateAction::Activate)
            .unwrap();
        let mut keymap = Select::default_keymap();
        keymap.bind_notation("g j", ListAction::Down).unwrap();
        let options = vec![Line::raw("a"), Line::raw("b")];
        let mut select = Select::new(WidgetId::new("select"), options)
            .activate_keymap(Arc::new(activate))
            .keymap(Arc::new(keymap));
        select.set_focused(true);
        assert_eq!(press(&mut select, "g"), SelectResponse::Used);
        assert!(!select.is_open(), "a prefix waits for the next key");
        assert_eq!(press(&mut select, "g"), SelectResponse::Used);
        assert!(select.is_open());
        assert_eq!(press(&mut select, "g"), SelectResponse::Used);
        assert_eq!(press(&mut select, "j"), SelectResponse::Used);
        assert_eq!(press(&mut select, "<cr>"), SelectResponse::Chosen(1));
    }

    #[test]
    fn test_losing_focus_forgets_a_sequence_begun_on_a_closed_select() {
        let mut keymap = Select::default_activate_keymap();
        keymap
            .bind_notation("g g", ActivateAction::Activate)
            .unwrap();
        let options = vec![Line::raw("a"), Line::raw("b")];
        let mut select =
            Select::new(WidgetId::new("select"), options).activate_keymap(Arc::new(keymap));
        select.set_focused(true);
        press(&mut select, "g");
        select.set_focused(false);
        select.set_focused(true);
        press(&mut select, "g");
        assert!(!select.is_open());
    }
}
