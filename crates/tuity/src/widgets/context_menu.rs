//! [`ContextMenu`]: a list of actions in a bordered [`Popup`] below an
//! anchor. Open it as a popover (`FocusTree::open_popover` on its id) so
//! the keys reach it: Up and Down move the cursor past disabled items,
//! Enter or a click chooses, and Escape dismisses. A press outside it
//! closes the popover, which the app learns from
//! `FocusTree::take_dismissed`. A menu longer than the screen scrolls,
//! with the wheel or by following the cursor.

use std::sync::{Arc, LazyLock};

use crate::geometry::{Point, Rect, Size};
use crate::key::{Key, KeyCode, Keymap, Mods, Resolution};
use crate::model::ListState;
use crate::style::{Role, Theme};
use crate::text::width::width;

use super::actions::ListAction;
use super::bindings::Bindings;
use super::block::{Block, Borders};
use super::popup::{Placement, Popup};
use crate::input::{ButtonInput, Input, PointerButton};
use crate::ui::{EventCx, Frame, Response, Widget, WidgetId};

// ========================================================================
// Constants
// ========================================================================

/// The blank columns between an item's text and the border, each side.
const ITEM_PADDING: u16 = 1;

/// The blank columns padding takes across an item: both sides.
const PADDING_ACROSS: u16 = ITEM_PADDING * 2;

/// The least room between an item's label and its hint.
const HINT_GAP: usize = 2;

/// The cells the border takes on each side.
const BORDER: u16 = 1;

/// The cells the borders take across and down: one each side.
const BORDERS_ACROSS: u16 = BORDER * 2;

/// The cursor moves toward the top or the bottom.
const PREVIOUS: isize = -1;
const NEXT: isize = 1;

/// The rows an item takes.
const ROW_HEIGHT: u16 = 1;

/// The rows kept in sight around the cursor: none, so a press on an item
/// never scrolls the menu before the release that chooses it.
const CURSOR_MARGIN: usize = 0;

/// The keymap a menu without one of its own uses.
static DEFAULT_KEYMAP: LazyLock<Keymap<ListAction>> = LazyLock::new(ContextMenu::default_keymap);

// ========================================================================
// Data Structures
// ========================================================================

/// A menu of actions shown near an anchor.
#[derive(Clone, Debug)]
pub struct ContextMenu {
    /// The actions, top first.
    items: Vec<MenuItem>,
    /// The app's keymap, or [`ContextMenu::default_keymap`], and the
    /// sequence begun on it.
    keys: Bindings<ListAction>,
    /// The item the keys act on, and the scroll.
    list: ListState,
    /// The box the menu is drawn in.
    popup: Popup,
}

/// One action of a [`ContextMenu`].
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub struct MenuItem {
    /// Whether it can be chosen; a disabled item is greyed out and skipped.
    pub enabled: bool,
    /// A key hint drawn at the item's right, such as `C-c`.
    pub hint: Option<String>,
    /// What the item says.
    pub label: String,
}

/// What a [`ContextMenu`] did with an input.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum MenuResponse {
    /// The item at this index was chosen; the app acts and closes the menu.
    Chosen(usize),
    /// Escape was pressed; the app closes the menu.
    Dismissed,
    /// The input was not for the menu.
    Ignored,
    /// The menu used the input, moving its cursor.
    Used,
}

// ========================================================================
// ContextMenu Implementations
// ========================================================================

impl ContextMenu {
    /// A menu of `items` opening below `anchor`, its cursor on the first
    /// enabled item.
    pub fn new(id: WidgetId, anchor: Point, items: Vec<MenuItem>) -> Self {
        let size = size_of(&items);
        let mut list = ListState::new(items.len());
        list.set_margin(CURSOR_MARGIN);
        list.set_cursor(items.iter().position(|item| item.enabled).unwrap_or(0));
        Self {
            items,
            keys: Bindings::new(),
            list,
            popup: Popup::new(id, Placement::Below(anchor), size),
        }
    }

    /// The keys a menu binds unless given a keymap: Up and Down, Enter to
    /// choose, and Escape to dismiss. A copy, for the app to change and
    /// hand to [`ContextMenu::keymap`].
    pub fn default_keymap() -> Keymap<ListAction> {
        let plain = |code| Key::new(code, Mods::NONE);
        Keymap::from_iter([
            (plain(KeyCode::Up), ListAction::Up),
            (plain(KeyCode::Down), ListAction::Down),
            (plain(KeyCode::Enter), ListAction::Choose),
            (plain(KeyCode::Escape), ListAction::Cancel),
        ])
    }

    /// This menu running the actions `keymap` binds instead of those of
    /// [`ContextMenu::default_keymap`].
    #[must_use]
    pub fn keymap(mut self, keymap: Arc<Keymap<ListAction>>) -> Self {
        self.set_keymap(Some(keymap));
        self
    }

    /// Runs the actions `keymap` binds from now on, or those of
    /// [`ContextMenu::default_keymap`] when `None`. A keymap other than the
    /// one the menu runs forgets any sequence begun on it.
    pub fn set_keymap(&mut self, keymap: Option<Arc<Keymap<ListAction>>>) {
        self.keys.set(keymap);
    }

    /// Shows `items` below `anchor` from the next frame on, the cursor kept
    /// where it is, or moved to the nearest enabled item.
    pub fn set_items(&mut self, anchor: Point, items: Vec<MenuItem>) {
        self.popup
            .set_place(Placement::Below(anchor), size_of(&items));
        self.list.set_count(items.len());
        self.items = items;
        self.settle(NEXT);
    }

    /// Answers a key by the action it is bound to; the moves skip disabled
    /// items, and Up and Down wrap. A key beginning a bound sequence is used,
    /// waiting for the next.
    fn press_key(&mut self, key: Key) -> MenuResponse {
        let action = match self.keys.press(&DEFAULT_KEYMAP, key).resolution {
            Resolution::Matched(action) => action,
            Resolution::Cancelled | Resolution::Pending => return MenuResponse::Used,
            Resolution::NoMatch => return MenuResponse::Ignored,
        };
        match action {
            ListAction::Cancel => return MenuResponse::Dismissed,
            ListAction::Choose => return self.choose(self.list.cursor()),
            ListAction::Down => self.move_cursor(NEXT),
            ListAction::End => {
                self.list.set_cursor(usize::MAX);
                self.settle(PREVIOUS);
            }
            ListAction::Home => {
                self.list.set_cursor(0);
                self.settle(NEXT);
            }
            ListAction::PageDown => {
                self.list.page(NEXT);
                self.settle(NEXT);
            }
            ListAction::PageUp => {
                self.list.page(PREVIOUS);
                self.settle(PREVIOUS);
            }
            ListAction::Up => self.move_cursor(PREVIOUS),
        }
        MenuResponse::Used
    }

    /// Answers a button inside the menu: a left press moves the cursor to
    /// the item under it and the release over an item chooses it.
    fn press_button(&mut self, button: &ButtonInput) -> MenuResponse {
        if !self.popup.rect().contains(button.position) {
            return MenuResponse::Ignored;
        }
        let item = self.item_at(button.position);
        match (button.button == PointerButton::Left, button.pressed, item) {
            (true, true, Some(index)) if self.items[index].enabled => {
                self.list.set_cursor(index);
                MenuResponse::Used
            }
            (true, false, Some(index)) => self.choose(index),
            _ => MenuResponse::Used,
        }
    }

    /// Chooses item `index` when it is enabled.
    fn choose(&self, index: usize) -> MenuResponse {
        match self.items.get(index).is_some_and(|item| item.enabled) {
            true => MenuResponse::Chosen(index),
            false => MenuResponse::Used,
        }
    }

    /// Moves the cursor `delta` enabled items on, wrapping, and scrolls it
    /// into sight.
    fn move_cursor(&mut self, delta: isize) {
        if let Some(index) = next_enabled(&self.items, self.list.cursor(), delta) {
            self.list.set_cursor(index);
        }
    }

    /// Moves the cursor off a disabled item to the nearest enabled one the
    /// way `delta` points, or the other way when none lies before the end,
    /// never wrapping; leaves it on an enabled one.
    fn settle(&mut self, delta: isize) {
        let cursor = self.list.cursor();
        let nearest = enabled_toward(&self.items, cursor, delta)
            .or_else(|| enabled_toward(&self.items, cursor, -delta));
        if let Some(index) = nearest.filter(|&index| index != cursor) {
            self.list.set_cursor(index);
        }
    }

    /// Scrolls the menu `rows` down (up when negative), the cursor dragged
    /// along only to stay in sight, and then off a disabled item onto the
    /// nearest enabled one in sight, if any.
    fn scroll_by(&mut self, rows: isize) {
        self.list.scroll_by(rows);
        let cursor = self.list.cursor();
        if self.items.get(cursor).is_none_or(|item| item.enabled) {
            return;
        }
        let nearest = self
            .list
            .visible_rows()
            .filter(|&index| self.items[index].enabled)
            .min_by_key(|&index| index.abs_diff(cursor));
        if let Some(index) = nearest {
            self.list.set_cursor(index);
        }
    }

    /// The index of the item drawn at `point`, through the scroll.
    fn item_at(&self, point: Point) -> Option<usize> {
        let inner = self.popup.rect().inset(BORDER, BORDER);
        let row = usize::from(point.y.checked_sub(inner.y)?);
        let index = self.list.scroll() + row;
        let on_item = inner.contains(point) && index < self.items.len();
        on_item.then_some(index)
    }
}

impl Widget for ContextMenu {
    type Response = MenuResponse;
    type Output = ();

    fn id(&self) -> WidgetId {
        self.popup.id()
    }

    fn handle(&mut self, input: &Input, _cx: &mut EventCx<'_>) -> MenuResponse {
        match input {
            Input::Key(key) => self.press_key(*key),
            Input::PointerButton(button) => self.press_button(button),
            Input::Wheel(wheel)
                if wheel.rows != 0 && self.popup.rect().contains(wheel.position) =>
            {
                self.scroll_by(isize::from(wheel.rows));
                MenuResponse::Used
            }
            Input::FocusGained
            | Input::FocusLost
            | Input::Paste(_)
            | Input::PointerMoved(_)
            | Input::Resized(_)
            | Input::Wheel(_) => MenuResponse::Ignored,
        }
    }

    /// Draws the menu on the overlay below its anchor, kept on screen and
    /// scrolled to keep the cursor in sight, highlighted unless it is on a
    /// disabled item; `area` is not used, since the menu places itself.
    fn draw(&mut self, frame: &mut Frame<'_>, _area: Rect, theme: &Theme) {
        let id = self.popup.id();
        let (items, list) = (&self.items, &mut self.list);
        self.popup.show(frame, theme, |frame, rect| {
            let inner = Block::new(id, Borders::ALL).draw(frame, rect, theme);
            list.set_visible(usize::from(inner.height));
            for (y, index) in (inner.y..inner.bottom()).zip(list.visible_rows()) {
                let row = Rect::new(inner.x, y, inner.width, ROW_HEIGHT);
                draw_item(frame, row, &items[index], theme);
                if index == list.cursor() && items[index].enabled {
                    frame.patch_style(row, theme.style(Role::Selection));
                }
            }
        });
    }

    fn measure(&self, _width: u16, _theme: &Theme) -> usize {
        self.items.len() + usize::from(BORDERS_ACROSS)
    }
}

// ========================================================================
// MenuItem Implementations
// ========================================================================

impl MenuItem {
    /// An enabled item saying `label`, with no hint.
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            enabled: true,
            hint: None,
            label: label.into(),
        }
    }

    /// This item, offered or greyed out by `enabled`.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// This item with `hint` drawn at its right, such as a key binding.
    #[must_use]
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// The cells the label and hint take, the gap between them included.
    fn width(&self) -> usize {
        let hint = self
            .hint
            .as_deref()
            .map_or(0, |hint| HINT_GAP + width(hint));
        width(&self.label) + hint
    }
}

// ========================================================================
// MenuResponse Implementations
// ========================================================================

impl Response for MenuResponse {
    fn is_ignored(&self) -> bool {
        match self {
            Self::Ignored => true,
            Self::Chosen(_) | Self::Dismissed | Self::Used => false,
        }
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The size of a menu of `items`, borders included.
fn size_of(items: &[MenuItem]) -> Size {
    let text_width = items.iter().map(MenuItem::width).max().unwrap_or(0);
    let cells = |count: usize| u16::try_from(count).unwrap_or(u16::MAX);
    Size::new(
        cells(text_width).saturating_add(PADDING_ACROSS + BORDERS_ACROSS),
        cells(items.len()).saturating_add(BORDERS_ACROSS),
    )
}

/// The enabled item `delta` enabled items on from `from`, wrapping past
/// either end, or `None` when no item is enabled.
fn next_enabled(items: &[MenuItem], from: usize, delta: isize) -> Option<usize> {
    let count = items.len() as isize;
    let mut index = from as isize;
    for _ in 0..count {
        index = (index + delta).rem_euclid(count);
        if items[index as usize].enabled {
            return Some(index as usize);
        }
    }
    None
}

/// The first enabled item from `from` on, `from` itself included, the way
/// `delta` points, stopping at that end; `None` when there is none.
fn enabled_toward(items: &[MenuItem], from: usize, delta: isize) -> Option<usize> {
    let enabled = |index: &usize| items.get(*index).is_some_and(|item| item.enabled);
    match delta < 0 {
        true => (0..=from).rev().find(enabled),
        false => (from..items.len()).find(enabled),
    }
}

/// Draws `item` along `row`: its label at the left, its hint at the right.
fn draw_item(frame: &mut Frame<'_>, row: Rect, item: &MenuItem, theme: &Theme) {
    let text = row.inset(ITEM_PADDING, 0);
    let style = match item.enabled {
        true => theme.style(Role::Text),
        false => theme.style(Role::Disabled),
    };
    frame.draw_str(text, &item.label, style);
    if let Some(hint) = &item.hint {
        let hint_width = u16::try_from(width(hint)).unwrap_or(u16::MAX);
        let (_, at) = text.split_right(hint_width);
        frame.draw_str(at, hint, theme.style(Role::Dim));
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::testing::{TestWindow, draw_widget};
    use crate::ui::{Application, EventState, FocusTree};

    const MENU: WidgetId = WidgetId::new("menu");

    /// An app that opens a menu when posted a message and records what
    /// came of it.
    struct MenuApp {
        chosen: Option<usize>,
        dismissed: bool,
        items: Vec<MenuItem>,
        menu: Option<ContextMenu>,
    }

    impl Application for MenuApp {
        type Message = ();

        fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
            let mut response = None;
            if let Some(menu) = self.menu.as_mut() {
                cx.dispatch(input, |id, input, cx| {
                    id == MENU && menu.handle(input, cx).keep(&mut response)
                });
            }
            if cx.focus().take_dismissed().contains(&MENU) {
                self.dismissed = true;
                self.menu = None;
            }
            if let Some(MenuResponse::Chosen(index)) = response {
                self.chosen = Some(index);
                self.menu = None;
                cx.focus().close_trap(MENU);
            }
            cx.request_redraw();
        }

        fn update(&mut self, _message: (), cx: &mut EventCx<'_>) {
            let items = self.items.clone();
            self.menu = Some(ContextMenu::new(MENU, Point::new(2, 1), items));
            cx.focus().open_popover(MENU);
            cx.request_redraw();
        }

        fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
            if let Some(menu) = self.menu.as_mut() {
                menu.draw(frame, Rect::default(), theme);
            }
        }
    }

    fn items() -> Vec<MenuItem> {
        vec![
            MenuItem {
                hint: Some("C-c".into()),
                ..MenuItem::new("Copy")
            },
            MenuItem {
                enabled: false,
                ..MenuItem::new("Cut")
            },
            MenuItem::new("Paste"),
        ]
    }

    /// An app opening a menu of `items` when posted a message.
    fn menu_app(items: Vec<MenuItem>) -> MenuApp {
        MenuApp {
            chosen: None,
            dismissed: false,
            items,
            menu: None,
        }
    }

    /// A window of 10 rows showing a menu of 50 items, the second
    /// disabled: the menu covers the screen, 8 items inside its borders.
    fn long_menu_window() -> TestWindow<MenuApp> {
        let items = (0..50)
            .map(|index| MenuItem::new(format!("Item {index}")).enabled(index != 1))
            .collect();
        let mut window = TestWindow::new(menu_app(items), Size::new(30, 10));
        window.send(());
        assert_eq!(window.rows()[1], "  │ Item 0  │");
        assert_eq!(window.rows()[8], "  │ Item 7  │");
        window
    }

    fn press(menu: &mut ContextMenu, code: KeyCode) -> MenuResponse {
        let mut state = EventState::new(Instant::now(), Size::new(30, 10));
        let mut focus = FocusTree::new();
        let mut cx = EventCx::new(&mut state, &mut focus);
        menu.handle(&Input::Key(Key::new(code, Mods::NONE)), &mut cx)
    }

    #[test]
    fn test_context_menu_click_outside_dismisses_and_click_on_item_chooses() {
        let mut window = TestWindow::new(menu_app(items()), Size::new(30, 10));
        window.send(());
        assert_eq!(window.rows()[2], "  ┌───────────┐");
        assert_eq!(window.rows()[3], "  │ Copy  C-c │");
        window.click(Point::new(25, 8));
        assert!(window.app().dismissed, "a click outside dismisses");
        assert!(window.find("Copy").is_none(), "and the menu is gone");

        window.send(());
        let disabled = window.find("Cut").expect("drawn");
        window.click(disabled);
        assert_eq!(window.app().chosen, None, "a disabled item is not chosen");
        let paste = window.find("Paste").expect("drawn");
        window.click(paste);
        assert_eq!(window.app().chosen, Some(2));
        assert!(window.find("Paste").is_none());
    }

    #[test]
    fn test_context_menu_keys_skip_disabled_items_and_wrap() {
        let mut menu = ContextMenu::new(MENU, Point::new(0, 0), items());
        assert_eq!(press(&mut menu, KeyCode::Down), MenuResponse::Used);
        assert_eq!(press(&mut menu, KeyCode::Enter), MenuResponse::Chosen(2));
        press(&mut menu, KeyCode::Down);
        assert_eq!(press(&mut menu, KeyCode::Enter), MenuResponse::Chosen(0));
        press(&mut menu, KeyCode::Up);
        assert_eq!(press(&mut menu, KeyCode::Enter), MenuResponse::Chosen(2));
        assert_eq!(press(&mut menu, KeyCode::Escape), MenuResponse::Dismissed);
        assert_eq!(press(&mut menu, KeyCode::Left), MenuResponse::Ignored);
    }

    #[test]
    fn test_moving_down_past_the_bottom_scrolls_the_cursor_into_sight() {
        let mut window = long_menu_window();
        for _ in 0..9 {
            window.key("<down>");
        }
        assert_eq!(window.rows()[8], "  │ Item 10 │", "item 1 is skipped");
        let selection = Theme::default().style(Role::Selection);
        let cursor = window.find("Item 10").expect("drawn");
        assert_eq!(window.cell(cursor).style, selection);
        window.key("<cr>");
        assert_eq!(window.app().chosen, Some(10));
    }

    #[test]
    fn test_clicking_a_scrolled_item_chooses_the_item_drawn_there() {
        let mut window = long_menu_window();
        window.key("<up>");
        assert_eq!(window.rows()[8], "  │ Item 49 │", "the cursor wrapped");
        let item = window.find("Item 45").expect("drawn");
        window.click(item);
        assert_eq!(window.app().chosen, Some(45));
    }

    #[test]
    fn test_the_wheel_scrolls_the_menu_and_clicks_follow_the_scroll() {
        let mut window = long_menu_window();
        window.wheel(Point::new(4, 4), 5);
        assert_eq!(window.rows()[1], "  │ Item 5  │");
        window.click(Point::new(4, 1));
        assert_eq!(window.app().chosen, Some(5));
    }

    #[test]
    fn test_the_wheel_never_leaves_the_highlight_on_a_disabled_item() {
        let selection = Theme::default().style(Role::Selection);
        let mut window = long_menu_window();
        window.wheel(Point::new(4, 4), 1);
        assert_eq!(window.rows()[1], "  │ Item 1  │", "scrolled a row");
        let disabled = window.find("Item 1 ").expect("drawn");
        assert_ne!(window.cell(disabled).style, selection);
        let enabled = window.find("Item 2").expect("drawn");
        assert_eq!(window.cell(enabled).style, selection, "the nearest enabled");
        window.key("<cr>");
        assert_eq!(window.app().chosen, Some(2));

        let items = (0..30)
            .map(|index| MenuItem::new(format!("Item {index}")).enabled(index == 0))
            .collect();
        let mut window = TestWindow::new(menu_app(items), Size::new(30, 10));
        window.send(());
        window.wheel(Point::new(4, 4), 5);
        let shown: Vec<Point> = (5..13)
            .map(|index| window.find(&format!("Item {index}")).expect("drawn"))
            .collect();
        assert!(
            shown.iter().all(|&at| window.cell(at).style != selection),
            "no enabled item in sight, so none is highlighted"
        );
        window.key("<cr>");
        assert_eq!(window.app().chosen, None);
    }

    #[test]
    fn test_bound_home_and_end_skip_disabled_items_and_unbound_up_is_ignored() {
        let mut keymap = ContextMenu::default_keymap();
        keymap.bind_notation("<home>", ListAction::Home).unwrap();
        keymap.bind_notation("<end>", ListAction::End).unwrap();
        keymap.unbind_notation("<up>").unwrap();
        let mut items = items();
        items[0].enabled = false;
        let mut menu = ContextMenu::new(MENU, Point::new(0, 0), items).keymap(Arc::new(keymap));
        assert_eq!(press(&mut menu, KeyCode::Up), MenuResponse::Ignored);
        press(&mut menu, KeyCode::End);
        assert_eq!(press(&mut menu, KeyCode::Enter), MenuResponse::Chosen(2));
        press(&mut menu, KeyCode::Home);
        assert_eq!(press(&mut menu, KeyCode::Enter), MenuResponse::Chosen(2));
    }

    #[test]
    fn test_paging_onto_a_disabled_edge_item_stops_short_instead_of_wrapping() {
        let mut keymap = ContextMenu::default_keymap();
        keymap
            .bind_notation("<next>", ListAction::PageDown)
            .unwrap();
        keymap.bind_notation("<prior>", ListAction::PageUp).unwrap();
        let keymap = Arc::new(keymap);
        let names = ["a", "b", "c"];
        let menu_of = |disabled: usize| {
            let items = (0..names.len())
                .map(|index| MenuItem::new(names[index]).enabled(index != disabled))
                .collect();
            let mut menu = ContextMenu::new(MENU, Point::new(0, 0), items).keymap(keymap.clone());
            draw_widget(&mut menu, Size::new(30, 10), &Theme::default());
            menu
        };
        let mut menu = menu_of(2);
        press(&mut menu, KeyCode::PageDown);
        assert_eq!(press(&mut menu, KeyCode::Enter), MenuResponse::Chosen(1));
        let mut menu = menu_of(0);
        press(&mut menu, KeyCode::Down);
        press(&mut menu, KeyCode::PageUp);
        assert_eq!(press(&mut menu, KeyCode::Enter), MenuResponse::Chosen(1));
    }
}
