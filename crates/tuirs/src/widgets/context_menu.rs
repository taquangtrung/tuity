//! [`ContextMenu`]: a list of actions in a bordered [`Popup`] below an
//! anchor. Open it as a popover (`FocusTree::open_popover` on its id) so
//! the keys reach it: Up and Down move the cursor past disabled items,
//! Enter or a click chooses, and Escape dismisses. A press outside it
//! closes the popover, which the app learns from
//! `FocusTree::take_dismissed`.

use tuirs_core::geometry::{Point, Rect, Size};
use tuirs_core::key::{Key, KeyCode, Mods};
use tuirs_core::text::width::width;

use super::block::{Block, Borders};
use super::popup::{Placement, Popup};
use crate::app::{EventCx, Frame, Response, Role, Theme, Widget, WidgetId};
use crate::backend::{ButtonInput, Input, PointerButton};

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

// ========================================================================
// Data Structures
// ========================================================================

/// A menu of actions shown near an anchor.
#[derive(Clone, Debug)]
pub struct ContextMenu {
    /// The item the keys act on.
    cursor: usize,
    /// The actions, top first.
    items: Vec<MenuItem>,
    /// The box the menu is drawn in.
    popup: Popup,
}

/// One action of a [`ContextMenu`].
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct MenuItem {
    /// Whether it can be chosen; a disabled item is drawn dim and skipped.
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
        let text_width = items.iter().map(MenuItem::width).max().unwrap_or(0);
        let text_width = u16::try_from(text_width).unwrap_or(u16::MAX);
        let size = Size::new(
            text_width.saturating_add(PADDING_ACROSS + BORDERS_ACROSS),
            u16::try_from(items.len())
                .unwrap_or(u16::MAX)
                .saturating_add(BORDERS_ACROSS),
        );
        Self {
            cursor: items.iter().position(|item| item.enabled).unwrap_or(0),
            items,
            popup: Popup::new(id, Placement::Below(anchor), size),
        }
    }

    /// Answers a key: Up and Down move, Enter chooses, Escape dismisses.
    fn press_key(&mut self, key: Key) -> MenuResponse {
        if key.mods != Mods::NONE {
            return MenuResponse::Ignored;
        }
        if key.code == KeyCode::Up {
            self.move_cursor(PREVIOUS);
            MenuResponse::Used
        } else if key.code == KeyCode::Down {
            self.move_cursor(NEXT);
            MenuResponse::Used
        } else if key.code == KeyCode::Enter {
            self.choose(self.cursor)
        } else if key.code == KeyCode::Escape {
            MenuResponse::Dismissed
        } else {
            MenuResponse::Ignored
        }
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
                self.cursor = index;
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

    /// Moves the cursor `delta` enabled items on, wrapping.
    fn move_cursor(&mut self, delta: isize) {
        let count = self.items.len() as isize;
        let mut index = self.cursor as isize;
        for _ in 0..count {
            index = (index + delta).rem_euclid(count);
            if self.items[index as usize].enabled {
                self.cursor = index as usize;
                return;
            }
        }
    }

    /// The index of the item drawn at `point`.
    fn item_at(&self, point: Point) -> Option<usize> {
        let inner = self.popup.rect().inset(BORDER, BORDER);
        let index = usize::from(point.y.checked_sub(inner.y)?);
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
            Input::FocusGained
            | Input::FocusLost
            | Input::Paste(_)
            | Input::PointerMoved(_)
            | Input::Resized(_)
            | Input::Wheel(_) => MenuResponse::Ignored,
        }
    }

    /// Draws the menu on the overlay below its anchor, kept on screen;
    /// `area` is not used, since the menu places itself.
    fn draw(&mut self, frame: &mut Frame<'_>, _area: Rect, theme: &Theme) {
        let id = self.popup.id();
        let (items, cursor) = (&self.items, self.cursor);
        self.popup.show(frame, theme, |frame, rect| {
            let inner = Block::new(id, Borders::ALL).draw(frame, rect, theme);
            for (index, item) in items.iter().enumerate() {
                let y = inner.y.saturating_add(index as u16);
                let row = Rect::new(inner.x, y, inner.width, ROW_HEIGHT).intersection(inner);
                if row.is_empty() {
                    break;
                }
                draw_item(frame, row, item, theme);
                if index == cursor {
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

/// Draws `item` along `row`: its label at the left, its hint at the right.
fn draw_item(frame: &mut Frame<'_>, row: Rect, item: &MenuItem, theme: &Theme) {
    let text = row.inset(ITEM_PADDING, 0);
    let style = match item.enabled {
        true => theme.style(Role::Text),
        false => theme.style(Role::Dim),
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
    use crate::app::{Application, EventState, FocusTree};
    use crate::testing::TestWindow;

    const MENU: WidgetId = WidgetId::new("menu");

    /// An app that opens a menu when posted a message and records what
    /// came of it.
    struct MenuApp {
        chosen: Option<usize>,
        dismissed: bool,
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
            self.menu = Some(ContextMenu::new(MENU, Point::new(2, 1), items()));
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

    fn press(menu: &mut ContextMenu, code: KeyCode) -> MenuResponse {
        let mut state = EventState::new(Instant::now(), Size::new(30, 10));
        let mut focus = FocusTree::new();
        let mut cx = EventCx::new(&mut state, &mut focus);
        menu.handle(&Input::Key(Key::new(code, Mods::NONE)), &mut cx)
    }

    #[test]
    fn test_context_menu_click_outside_dismisses_and_click_on_item_chooses() {
        let app = MenuApp {
            chosen: None,
            dismissed: false,
            menu: None,
        };
        let mut window = TestWindow::new(app, Size::new(30, 10));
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
}
