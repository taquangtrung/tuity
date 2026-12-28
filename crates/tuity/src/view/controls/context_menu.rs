//! [`context_menu`]: a [`ContextMenu`] open while it is in the tree.

use std::sync::Arc;

use crate::geometry::{Point, Rect};
use crate::input::Input;
use crate::key::Keymap;
use crate::style::Theme;
use crate::ui::{EventCx, Frame, Widget, WidgetId};
use crate::view::{Callback, Calls, Control, Element};
use crate::widgets::{ContextMenu, ListAction, MenuItem, MenuResponse};

// ========================================================================
// Data Structures
// ========================================================================

/// An open menu element, above everything and taking no room itself.
#[derive(Debug)]
pub struct ContextMenuControl<A> {
    /// The cell it opens below.
    anchor: Point,
    /// The actions.
    items: Vec<MenuItem>,
    /// The app's keymap, or `None` for the menu's own.
    keymap: Option<Arc<Keymap<ListAction>>>,
    /// What choosing runs, with the item's index.
    on_choose: Option<Callback<A, usize>>,
    /// What leaving without a choice runs.
    on_close: Option<Callback<A, ()>>,
}

// ========================================================================
// ContextMenuControl Implementations
// ========================================================================

impl<A> ContextMenuControl<A> {
    /// Runs `apply` on the app with the index of the item chosen; it also
    /// closes the menu, by leaving it out of the next tree.
    #[must_use]
    pub fn on_choose(mut self, apply: impl Fn(&mut A, usize) + 'static) -> Self {
        self.on_choose = Some(Callback::new(apply));
        self
    }

    /// Runs `apply` on the app when Escape or a press outside is to close
    /// the menu.
    #[must_use]
    pub fn on_close(mut self, apply: impl Fn(&mut A) + 'static) -> Self {
        self.on_close = Some(Callback::new(move |app: &mut A, ()| apply(app)));
        self
    }

    /// Runs the actions `keymap` binds in place of
    /// [`ContextMenu::default_keymap`].
    #[must_use]
    pub fn keymap(mut self, keymap: Arc<Keymap<ListAction>>) -> Self {
        self.keymap = Some(keymap);
        self
    }
}

impl<A: 'static> Control<A> for ContextMenuControl<A> {
    type Widget = ContextMenu;

    fn create(&self, id: WidgetId) -> ContextMenu {
        ContextMenu::new(id, self.anchor, self.items.clone())
    }

    fn sync(&self, widget: &mut ContextMenu) {
        widget.set_items(self.anchor, self.items.clone());
        widget.set_keymap(self.keymap.clone());
    }

    fn handle(
        &self,
        widget: &mut ContextMenu,
        input: &Input,
        cx: &mut EventCx<'_>,
        calls: &mut Calls<A>,
    ) -> bool {
        match widget.handle(input, cx) {
            MenuResponse::Chosen(index) => calls.report(self.on_choose.as_ref(), index),
            MenuResponse::Dismissed => calls.report(self.on_close.as_ref(), ()),
            MenuResponse::Ignored => return false,
            MenuResponse::Used => {}
        }
        true
    }

    fn dismissed(&self, _widget: &mut ContextMenu, calls: &mut Calls<A>) {
        calls.report(self.on_close.as_ref(), ());
    }

    fn draw(&self, widget: &mut ContextMenu, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        frame.focus().open_popover(widget.id());
        widget.draw(frame, area, theme);
    }

    fn measure(&self, _widget: &ContextMenu, _width: u16, _theme: &Theme) -> usize {
        0
    }

    fn natural_width(&self, _widget: &ContextMenu, _theme: &Theme) -> Option<u16> {
        Some(0)
    }
}

impl<A: 'static> From<ContextMenuControl<A>> for Element<'_, A> {
    fn from(control: ContextMenuControl<A>) -> Self {
        Element::control(control)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// A menu of `items` open below `anchor`, a cell of the screen, for as long
/// as it is in the tree. It has the keyboard until it goes.
pub fn context_menu<A>(
    anchor: Point,
    items: impl IntoIterator<Item = MenuItem>,
) -> ContextMenuControl<A> {
    ContextMenuControl {
        anchor,
        items: items.into_iter().collect(),
        keymap: None,
        on_choose: None,
        on_close: None,
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use crate::geometry::Size;
    use crate::testing::TreeWindow;
    use crate::view::controls::text_field;
    use crate::view::{App, column};

    use super::*;

    /// A field, and a menu while it is open.
    struct Notes {
        chosen: Option<usize>,
        is_open: bool,
        text: String,
    }

    impl App for Notes {
        fn view(&self) -> Element<'_, Self> {
            let field: Element<'_, Self> = text_field(&self.text)
                .on_change(|app: &mut Self, text| app.text = text)
                .into();
            let mut parts = vec![field.id("field").autofocus()];
            if self.is_open {
                let items = ["Cut", "Copy"].map(MenuItem::new);
                let menu = context_menu(Point::new(4, 1), items)
                    .on_choose(|app: &mut Self, index| {
                        app.chosen = Some(index);
                        app.is_open = false;
                    })
                    .on_close(|app| app.is_open = false);
                parts.push(Element::from(menu).id("menu"));
            }
            column(parts)
        }
    }

    fn window() -> TreeWindow<Notes> {
        let notes = Notes {
            chosen: None,
            is_open: true,
            text: String::new(),
        };
        TreeWindow::new(notes, Size::new(20, 8))
    }

    #[test]
    fn test_the_menu_has_the_keyboard_and_gives_it_back() {
        let mut window = window();
        window.type_text("x").key("<down>").key("RET");
        assert_eq!(window.app().chosen, Some(1));
        assert_eq!(window.app().text, "", "the menu kept the letter");
        window.type_text("y");
        assert_eq!(window.app().text, "y");
    }

    #[test]
    fn test_escape_and_a_press_outside_close_it() {
        let mut escaped = window();
        escaped.key("ESC");
        assert!(!escaped.app().is_open);
        let mut pressed = window();
        pressed.click(Point::new(0, 7));
        assert!(!pressed.app().is_open && pressed.app().chosen.is_none());
        assert!(pressed.find("Copy").is_none());
    }
}
