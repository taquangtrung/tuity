//! [`FocusTree`]: which widget has the keyboard, and where each input
//! goes. It is rebuilt every frame from the rects widgets register while
//! drawing, so it never holds a widget that is no longer on screen.
//!
//! - **Tab order** is registration order; Tab and Shift+Tab move through
//!   it and wrap.
//! - **Keys** go to the focused widget, then bubble to each container it
//!   was registered inside ([`FocusTree::enter`]).
//! - **Pointer input** goes to the topmost registered rect under it, and a
//!   press there focuses it. A widget that takes a press keeps the
//!   pointer until the release, so a drag that leaves it still reaches it.
//! - **Traps** keep Tab inside a dialog or popover, and closing one
//!   restores the focus it took. A press outside a popover dismisses it.
//! - A focused id that is not registered in a frame loses focus.

use std::collections::HashMap;
use std::mem;

use tuirs_core::geometry::{Point, Rect};
use tuirs_core::key::{KeyCode, Mods};

use super::widget::{Widget, WidgetId};
use crate::backend::Input;

// ========================================================================
// Data Structures
// ========================================================================

/// The focus stops of the last frame, the focus, and the open traps.
#[derive(Clone, Debug, Default)]
pub struct FocusTree {
    /// The nodes registered so far this frame.
    building: Vec<FocusNode>,
    /// The widget that took a pointer press, until the release.
    captured: Option<WidgetId>,
    /// Popovers dismissed by a press outside them, for the app to close.
    dismissed: Vec<WidgetId>,
    /// The focused widget.
    focused: Option<WidgetId>,
    /// The nodes of the last frame, in registration order.
    nodes: Vec<FocusNode>,
    /// Explicit tab orders, lowest first; unordered nodes are 0.
    orders: HashMap<WidgetId, i32>,
    /// The containers entered and not yet left this frame.
    stack: Vec<WidgetId>,
    /// The open traps, innermost last.
    traps: Vec<Trap>,
}

/// One registered widget.
#[derive(Clone, Copy, Debug, PartialEq)]
struct FocusNode {
    /// Whether Tab and a press may focus it.
    focusable: bool,
    /// Whether anything was registered inside it.
    has_children: bool,
    /// Its id.
    id: WidgetId,
    /// The container it was registered inside.
    parent: Option<WidgetId>,
    /// Where it was drawn.
    rect: Rect,
}

/// An open focus trap.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Trap {
    /// The widget the focus is kept inside.
    id: WidgetId,
    /// Whether a press outside dismisses it.
    popover: bool,
    /// The focus to restore when it closes.
    restore: Option<WidgetId>,
}

// ========================================================================
// FocusTree Implementations
// ========================================================================

impl FocusTree {
    // --------------------------------------------------------------------
    // Building
    // --------------------------------------------------------------------

    /// An empty tree.
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts registering a new frame's widgets.
    pub fn begin_frame(&mut self) {
        self.building.clear();
        self.stack.clear();
    }

    /// Registers a focusable widget drawn at `rect`, a tab stop.
    pub fn register(&mut self, id: WidgetId, rect: Rect) {
        self.add(id, rect, true);
    }

    /// Registers a pointer target that is not a tab stop.
    pub fn register_hit(&mut self, id: WidgetId, rect: Rect) {
        self.add(id, rect, false);
    }

    /// Registers a focusable container at `rect`; what is registered until
    /// [`FocusTree::leave`] is inside it, and keys bubble from it to it.
    pub fn enter(&mut self, id: WidgetId, rect: Rect) {
        self.register(id, rect);
        self.stack.push(id);
    }

    /// Ends the container [`FocusTree::enter`] opened last.
    pub fn leave(&mut self) {
        self.stack.pop();
    }

    /// Ends the frame: the registered widgets replace the last frame's,
    /// traps whose widget is gone close, and a focus left on a widget no
    /// longer registered moves to the first tab stop.
    pub fn end_frame(&mut self) {
        self.nodes = mem::take(&mut self.building);
        self.stack.clear();
        while let Some(trap) = self.traps.last().copied() {
            if self.node(trap.id).is_some() {
                break;
            }
            self.close_trap(trap.id);
        }
        self.settle_focus();
    }

    /// Places `id` at `order` in tab order among its siblings, lowest
    /// first; registration order breaks ties.
    pub fn set_order(&mut self, id: WidgetId, order: i32) {
        self.orders.insert(id, order);
    }

    // --------------------------------------------------------------------
    // Focus
    // --------------------------------------------------------------------

    /// The focused widget.
    pub fn focused(&self) -> Option<WidgetId> {
        self.focused
    }

    /// Whether `id` has the keyboard.
    pub fn is_focused(&self, id: WidgetId) -> bool {
        self.focused == Some(id)
    }

    /// Whether `id` or anything registered inside it has the keyboard.
    pub fn contains_focus(&self, id: WidgetId) -> bool {
        self.focused
            .is_some_and(|focused| self.is_inside(focused, id))
    }

    /// Tells `widget` whether it has the keyboard.
    pub fn sync(&self, widget: &mut (impl Widget + ?Sized)) {
        widget.set_focused(self.is_focused(widget.id()));
    }

    /// Focuses `id`; refused (`false`) when an open trap keeps the focus
    /// elsewhere.
    pub fn focus(&mut self, id: WidgetId) -> bool {
        let outside_trap = self
            .trap_root()
            .is_some_and(|root| self.node(id).is_some() && !self.is_inside(id, root));
        if outside_trap {
            return false;
        }
        self.focused = Some(id);
        true
    }

    /// Takes the keyboard from every widget.
    pub fn blur(&mut self) {
        self.focused = None;
    }

    /// Moves the focus `delta` tab stops on, wrapping, inside the open trap.
    pub fn move_focus(&mut self, delta: isize) {
        let stops = self.tab_stops();
        if stops.is_empty() {
            return;
        }
        let count = stops.len() as isize;
        let current = self
            .focused
            .and_then(|focused| stops.iter().position(|stop| *stop == focused));
        let next = match current {
            Some(index) => (index as isize + delta).rem_euclid(count) as usize,
            None if delta < 0 => stops.len() - 1,
            None => 0,
        };
        self.focused = Some(stops[next]);
    }

    /// The tab stops in order, inside the open trap.
    pub fn tab_stops(&self) -> Vec<WidgetId> {
        let mut stops = Vec::new();
        match self.trap_root() {
            Some(root) => self.collect_stops(root, &mut stops),
            None => {
                for root in self.children_of(None) {
                    self.collect_stops(root, &mut stops);
                }
            }
        }
        stops
    }

    // --------------------------------------------------------------------
    // Traps
    // --------------------------------------------------------------------

    /// Opens a trap on `id`, a dialog: Tab stays inside it until
    /// [`FocusTree::close_trap`] restores the focus it took.
    pub fn open_trap(&mut self, id: WidgetId) {
        self.open(id, false);
    }

    /// Opens a popover on `id`: a trap that a press outside dismisses.
    pub fn open_popover(&mut self, id: WidgetId) {
        self.open(id, true);
    }

    /// Closes the trap on `id`, and every trap opened after it, restoring
    /// the focus it took.
    pub fn close_trap(&mut self, id: WidgetId) {
        let Some(index) = self.traps.iter().rposition(|trap| trap.id == id) else {
            return;
        };
        let trap = self.traps[index];
        self.traps.truncate(index);
        self.focused = trap.restore;
    }

    /// Whether `id` has an open trap.
    pub fn is_open(&self, id: WidgetId) -> bool {
        self.traps.iter().any(|trap| trap.id == id)
    }

    /// The popovers a press outside dismissed since the last call.
    pub fn take_dismissed(&mut self) -> Vec<WidgetId> {
        mem::take(&mut self.dismissed)
    }

    // --------------------------------------------------------------------
    // Input
    // --------------------------------------------------------------------

    /// Offers `input` along its route, as the module describes: `offer`
    /// answers whether the widget used it. Returns whether any widget used
    /// it, or the tree did (Tab moving the focus).
    pub fn dispatch(
        &mut self,
        input: &Input,
        mut offer: impl FnMut(WidgetId, &Input) -> bool,
    ) -> bool {
        match input {
            Input::Key(_) | Input::Paste(_) => self.route_focused(input, &mut offer),
            Input::FocusGained | Input::FocusLost | Input::Resized(_) => {
                if *input == Input::FocusLost {
                    self.captured = None;
                }
                let ids: Vec<WidgetId> = self.nodes.iter().map(|node| node.id).collect();
                let mut used = false;
                for id in ids {
                    used |= offer(id, input);
                }
                used
            }
            Input::PointerButton(button) => {
                let release = !button.pressed;
                self.route_pointer(input, button.position, button.pressed, release, &mut offer)
            }
            Input::PointerMoved(moved) => {
                self.route_pointer(input, moved.position, false, false, &mut offer)
            }
            Input::Wheel(wheel) => {
                self.route_pointer(input, wheel.position, false, false, &mut offer)
            }
        }
    }

    /// Offers `input` to the focused widget, then each container around
    /// it; Tab and Shift+Tab nobody used move the focus.
    fn route_focused(
        &mut self,
        input: &Input,
        offer: &mut impl FnMut(WidgetId, &Input) -> bool,
    ) -> bool {
        let root = self.trap_root();
        let mut current = self.focused;
        while let Some(id) = current {
            if offer(id, input) {
                return true;
            }
            if Some(id) == root {
                break;
            }
            current = self.node(id).and_then(|node| node.parent);
        }
        let Input::Key(key) = input else {
            return false;
        };
        if key.code != KeyCode::Tab || !(key.mods.is_empty() || key.mods == Mods::SHIFT) {
            return false;
        }
        self.move_focus(if key.mods == Mods::SHIFT { -1 } else { 1 });
        true
    }

    /// Offers a pointer input at `point` to the widget holding the pointer,
    /// else to the widgets under it, topmost first.
    fn route_pointer(
        &mut self,
        input: &Input,
        point: Point,
        pressed: bool,
        release: bool,
        offer: &mut impl FnMut(WidgetId, &Input) -> bool,
    ) -> bool {
        if let Some(id) = self.captured {
            if release {
                self.captured = None;
            }
            offer(id, input);
            return true;
        }
        if pressed {
            self.dismiss_popovers_outside(point);
            self.press(point);
        }
        for id in self.under(point) {
            if offer(id, input) {
                if pressed {
                    self.captured = Some(id);
                }
                return true;
            }
        }
        false
    }

    // --------------------------------------------------------------------
    // Helpers
    // --------------------------------------------------------------------

    /// Registers a node inside the open container.
    fn add(&mut self, id: WidgetId, rect: Rect, focusable: bool) {
        let parent = self.stack.last().copied();
        if let Some(parent_node) = parent.and_then(|parent| {
            self.building
                .iter_mut()
                .rev()
                .find(|node| node.id == parent)
        }) {
            parent_node.has_children = true;
        }
        self.building.push(FocusNode {
            focusable,
            has_children: false,
            id,
            parent,
            rect,
        });
    }

    /// Opens a trap on `id`, focusing it.
    fn open(&mut self, id: WidgetId, popover: bool) {
        if self.is_open(id) {
            return;
        }
        self.traps.push(Trap {
            id,
            popover,
            restore: self.focused,
        });
        self.focused = Some(id);
        if self.node(id).is_some() {
            self.settle_focus();
        }
    }

    /// Focuses the topmost focusable widget under `point`.
    fn press(&mut self, point: Point) {
        let root = self.trap_root();
        let hit = self
            .nodes
            .iter()
            .rev()
            .filter(|node| node.focusable)
            .filter(|node| root.is_none_or(|root| self.is_inside(node.id, root)))
            .find(|node| node.rect.contains(point))
            .map(|node| node.id);
        if let Some(id) = hit {
            self.focused = Some(id);
        }
    }

    /// Closes the popovers, innermost first, that `point` is outside.
    fn dismiss_popovers_outside(&mut self, point: Point) {
        while let Some(trap) = self.traps.last().copied() {
            let inside = self
                .node(trap.id)
                .is_some_and(|node| node.rect.contains(point));
            if !trap.popover || inside {
                break;
            }
            self.close_trap(trap.id);
            self.dismissed.push(trap.id);
        }
    }

    /// The widgets under `point`, topmost first, inside the open trap.
    fn under(&self, point: Point) -> Vec<WidgetId> {
        let root = self.trap_root();
        self.nodes
            .iter()
            .rev()
            .filter(|node| root.is_none_or(|root| self.is_inside(node.id, root)))
            .filter(|node| node.rect.contains(point))
            .map(|node| node.id)
            .collect()
    }

    /// The widget of the innermost open trap.
    fn trap_root(&self) -> Option<WidgetId> {
        self.traps.last().map(|trap| trap.id)
    }

    /// The node registered as `id` last frame.
    fn node(&self, id: WidgetId) -> Option<&FocusNode> {
        self.nodes.iter().find(|node| node.id == id)
    }

    /// Whether `id` is `ancestor` or registered inside it.
    fn is_inside(&self, id: WidgetId, ancestor: WidgetId) -> bool {
        let mut current = Some(id);
        while let Some(id) = current {
            if id == ancestor {
                return true;
            }
            current = self.node(id).and_then(|node| node.parent);
        }
        false
    }

    /// The nodes registered directly inside `parent`, in tab order.
    fn children_of(&self, parent: Option<WidgetId>) -> Vec<WidgetId> {
        let mut children: Vec<(i32, WidgetId)> = self
            .nodes
            .iter()
            .filter(|node| node.parent == parent)
            .map(|node| (self.orders.get(&node.id).copied().unwrap_or(0), node.id))
            .collect();
        children.sort_by_key(|(order, _)| *order);
        children.into_iter().map(|(_, id)| id).collect()
    }

    /// Pushes the tab stops of `id` onto `stops`: itself when it holds no
    /// other widget, else the stops inside it.
    fn collect_stops(&self, id: WidgetId, stops: &mut Vec<WidgetId>) {
        let Some(node) = self.node(id) else {
            return;
        };
        if !node.has_children {
            if node.focusable {
                stops.push(id);
            }
            return;
        }
        for child in self.children_of(Some(id)) {
            self.collect_stops(child, stops);
        }
    }

    /// Keeps the focus on a registered widget inside the open trap: a
    /// container passes it to its first stop, and a focus that left the
    /// screen is dropped.
    fn settle_focus(&mut self) {
        let root = self.trap_root();
        let placed = self.focused.filter(|focused| {
            self.node(*focused).is_some() && root.is_none_or(|root| self.is_inside(*focused, root))
        });
        let Some(focused) = placed else {
            self.focused = root.filter(|root| self.node(*root).is_some());
            return;
        };
        let mut stops = Vec::new();
        self.collect_stops(focused, &mut stops);
        self.focused = stops.first().copied().or(Some(focused));
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use tuirs_core::key::Key;

    use super::*;
    use crate::backend::{ButtonInput, PointerButton};

    fn id(name: &str) -> WidgetId {
        WidgetId::new(name)
    }

    fn frame(tree: &mut FocusTree, register: impl FnOnce(&mut FocusTree)) {
        tree.begin_frame();
        register(tree);
        tree.end_frame();
    }

    fn key(notation: &str) -> Input {
        Input::Key(notation.parse::<Key>().unwrap())
    }

    fn press(x: u16, y: u16) -> Input {
        Input::PointerButton(ButtonInput {
            button: PointerButton::Left,
            mods: Mods::NONE,
            position: Point::new(x, y),
            pressed: true,
        })
    }

    fn three_fields(tree: &mut FocusTree) {
        tree.register(id("a"), Rect::new(0, 0, 5, 1));
        tree.register(id("b"), Rect::new(0, 1, 5, 1));
        tree.register(id("c"), Rect::new(0, 2, 5, 1));
    }

    #[test]
    fn test_tab_order_is_registration_order_and_wraps() {
        let mut tree = FocusTree::new();
        frame(&mut tree, three_fields);
        assert_eq!(tree.focused(), None);
        let order: Vec<WidgetId> = (0..4)
            .map(|_| {
                tree.dispatch(&key("<tab>"), |_, _| false);
                tree.focused().unwrap()
            })
            .collect();
        assert_eq!(order, [id("a"), id("b"), id("c"), id("a")]);
        tree.dispatch(&key("S-<tab>"), |_, _| false);
        assert_eq!(tree.focused(), Some(id("c")));
    }

    #[test]
    fn test_key_goes_to_the_focused_widget_then_bubbles_to_its_container() {
        let mut tree = FocusTree::new();
        frame(&mut tree, |tree| {
            tree.enter(id("form"), Rect::new(0, 0, 10, 5));
            tree.register(id("field"), Rect::new(0, 0, 10, 1));
            tree.leave();
        });
        assert!(tree.focus(id("field")));
        let mut offered = Vec::new();
        let used = tree.dispatch(&key("C-s"), |target, _| {
            offered.push(target);
            target == id("form")
        });
        assert!(used);
        assert_eq!(offered, [id("field"), id("form")]);
    }

    #[test]
    fn test_pointer_goes_to_the_topmost_registered_rect() {
        let mut tree = FocusTree::new();
        frame(&mut tree, |tree| {
            tree.register_hit(id("page"), Rect::new(0, 0, 10, 10));
            tree.register(id("button"), Rect::new(2, 2, 3, 1));
        });
        let mut offered = Vec::new();
        tree.dispatch(&press(3, 2), |target, _| {
            offered.push(target);
            false
        });
        assert_eq!(offered, [id("button"), id("page")]);
        assert_eq!(tree.focused(), Some(id("button")), "a press focuses");
    }

    #[test]
    fn test_open_trap_keeps_tab_inside_and_close_restores_the_previous_focus() {
        let mut tree = FocusTree::new();
        let with_dialog = |tree: &mut FocusTree| {
            three_fields(tree);
            tree.enter(id("dialog"), Rect::new(10, 0, 10, 4));
            tree.register(id("ok"), Rect::new(10, 2, 4, 1));
            tree.register(id("cancel"), Rect::new(15, 2, 4, 1));
            tree.leave();
        };
        frame(&mut tree, with_dialog);
        tree.focus(id("b"));
        tree.open_trap(id("dialog"));
        assert_eq!(tree.focused(), Some(id("ok")));
        for expected in [id("cancel"), id("ok"), id("cancel")] {
            tree.dispatch(&key("<tab>"), |_, _| false);
            assert_eq!(tree.focused(), Some(expected));
        }
        assert!(!tree.focus(id("a")), "the trap refuses focus outside it");
        tree.close_trap(id("dialog"));
        assert_eq!(tree.focused(), Some(id("b")));
    }

    #[test]
    fn test_click_outside_a_popover_dismisses_it() {
        let mut tree = FocusTree::new();
        let with_menu = |tree: &mut FocusTree| {
            three_fields(tree);
            tree.enter(id("menu"), Rect::new(10, 0, 8, 3));
            tree.register(id("item"), Rect::new(10, 0, 8, 1));
            tree.leave();
        };
        frame(&mut tree, with_menu);
        tree.focus(id("a"));
        tree.open_popover(id("menu"));
        tree.dispatch(&press(11, 1), |_, _| false);
        assert!(tree.take_dismissed().is_empty(), "a press inside keeps it");
        tree.dispatch(&press(1, 2), |_, _| false);
        assert_eq!(tree.take_dismissed(), [id("menu")]);
        assert!(!tree.is_open(id("menu")));
    }

    #[test]
    fn test_focused_id_that_is_not_registered_this_frame_loses_focus() {
        let mut tree = FocusTree::new();
        frame(&mut tree, three_fields);
        tree.focus(id("b"));
        frame(&mut tree, |tree| {
            tree.register(id("a"), Rect::new(0, 0, 5, 1))
        });
        assert_eq!(tree.focused(), None);
    }

    #[test]
    fn test_a_press_keeps_the_pointer_until_the_release() {
        let mut tree = FocusTree::new();
        frame(&mut tree, three_fields);
        tree.dispatch(&press(0, 0), |target, _| target == id("a"));
        let mut offered = Vec::new();
        tree.dispatch(&press(0, 2), |target, _| {
            offered.push(target);
            true
        });
        assert_eq!(offered, [id("a")], "captured by the first press");
    }
}
