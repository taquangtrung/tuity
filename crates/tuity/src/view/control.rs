//! [`Control`]: how an element drives the widget the store keeps for it.
//! The element carries the props the app owns (a value, a label, lent
//! data) and the callbacks it runs; the widget carries only view state (a
//! caret, a scroll position, an open list) and lives in the store between
//! rebuilds.
//!
//! Callbacks never run while the tree is alive, since the tree borrows the
//! app: a control reports a change into [`Calls`], and the calls run on
//! `&mut App` once the tree is dropped.

use std::any::{self, Any};
use std::fmt;
use std::rc::Rc;
use std::time::Instant;

use crate::geometry::Rect;
use crate::style::Theme;

use crate::input::Input;
use crate::ui::{EventCx, Frame, WidgetId};

// ========================================================================
// Data Structures
// ========================================================================

/// What runs on the app when a control reports a value: a closure kept by
/// the element and shared with every call it queues. Cloning it shares
/// the closure.
pub struct Callback<A, V>(Apply<A, V>);

/// The closure a [`Callback`] shares.
type Apply<A, V> = Rc<dyn Fn(&mut A, V)>;

/// A callback bound to the value it reports, waiting to run on the app.
type Call<A> = Box<dyn FnOnce(&mut A)>;

/// The changes controls reported during one input, run on the app once the
/// tree is dropped.
pub struct Calls<A> {
    /// The queued calls, in the order they were reported.
    calls: Vec<Call<A>>,
}

// ========================================================================
// Traits
// ========================================================================

/// An element that drives a stored widget. Implement it for a struct
/// holding the props and callbacks, and put it in a tree with
/// [`Element::control`](super::Element::control).
pub trait Control<A> {
    /// The widget the store keeps for the element, between rebuilds.
    type Widget: 'static;

    /// Makes the widget the first time the element's id is seen.
    fn create(&self, id: WidgetId) -> Self::Widget;

    /// Copies the props into the widget, at every rebuild, keeping its view
    /// state.
    fn sync(&self, _widget: &mut Self::Widget) {}

    /// Hands the widget `input`, queuing the callbacks a change runs.
    /// Returns whether the widget used the input.
    fn handle(
        &self,
        widget: &mut Self::Widget,
        input: &Input,
        cx: &mut EventCx<'_>,
        calls: &mut Calls<A>,
    ) -> bool;

    /// Tells the control that a press outside closed the popover it opened on
    /// its widget's id, queuing the callbacks that runs.
    fn dismissed(&self, _widget: &mut Self::Widget, _calls: &mut Calls<A>) {}

    /// Draws the widget into `area`.
    fn draw(&self, widget: &mut Self::Widget, frame: &mut Frame<'_>, area: Rect, theme: &Theme);

    /// The rows the widget needs at `width`.
    fn measure(&self, widget: &Self::Widget, width: u16, theme: &Theme) -> usize;

    /// The columns the widget needs on one row, so a row gives it exactly
    /// that, or `None` to share the row's room.
    fn natural_width(&self, _widget: &Self::Widget, _theme: &Theme) -> Option<u16> {
        None
    }

    /// Tells the widget whether it has the keyboard, before it draws.
    fn set_focused(&self, _widget: &mut Self::Widget, _focused: bool) {}

    /// When the widget next needs a frame with no input.
    fn about_to_wait(&self, _widget: &mut Self::Widget, _cx: &mut EventCx<'_>) -> Option<Instant> {
        None
    }
}

/// A [`Control`] with its widget type erased, as the tree holds it.
pub(super) trait Node<A> {
    /// Makes the widget for `id`.
    fn create(&self, id: WidgetId) -> Box<dyn Any>;

    /// Whether `widget` is this control's kind of widget.
    fn owns(&self, widget: &dyn Any) -> bool;

    /// The name of the type of its widget.
    fn widget_name(&self) -> &'static str;

    /// [`Control::sync`].
    fn sync(&self, widget: &mut dyn Any);

    /// [`Control::handle`].
    fn handle(
        &self,
        widget: &mut dyn Any,
        input: &Input,
        cx: &mut EventCx<'_>,
        calls: &mut Calls<A>,
    ) -> bool;

    /// [`Control::dismissed`].
    fn dismissed(&self, widget: &mut dyn Any, calls: &mut Calls<A>);

    /// [`Control::draw`].
    fn draw(&self, widget: &mut dyn Any, frame: &mut Frame<'_>, area: Rect, theme: &Theme);

    /// [`Control::measure`].
    fn measure(&self, widget: &dyn Any, width: u16, theme: &Theme) -> usize;

    /// [`Control::natural_width`].
    fn natural_width(&self, widget: &dyn Any, theme: &Theme) -> Option<u16>;

    /// [`Control::set_focused`].
    fn set_focused(&self, widget: &mut dyn Any, focused: bool);

    /// [`Control::about_to_wait`].
    fn about_to_wait(&self, widget: &mut dyn Any, cx: &mut EventCx<'_>) -> Option<Instant>;
}

// ========================================================================
// Callback Implementations
// ========================================================================

impl<A, V> Callback<A, V> {
    /// A callback running `apply` with the app and the reported value.
    pub fn new(apply: impl Fn(&mut A, V) + 'static) -> Self {
        Self(Rc::new(apply))
    }

    /// Runs the callback on `app` with `value`.
    pub fn call(&self, app: &mut A, value: V) {
        (self.0)(app, value);
    }
}

impl<A, V> Clone for Callback<A, V> {
    fn clone(&self) -> Self {
        Self(Rc::clone(&self.0))
    }
}

impl<A, V> fmt::Debug for Callback<A, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Callback")
    }
}

// ========================================================================
// Calls Implementations
// ========================================================================

impl<A> Calls<A> {
    /// No calls.
    pub fn new() -> Self {
        Self { calls: Vec::new() }
    }

    /// Queues `callback` with `value`; nothing when there is no callback.
    pub fn report<V: 'static>(&mut self, callback: Option<&Callback<A, V>>, value: V)
    where
        A: 'static,
    {
        if let Some(callback) = callback {
            let callback = callback.clone();
            self.calls
                .push(Box::new(move |app| callback.call(app, value)));
        }
    }

    /// Queues `call`.
    pub fn push(&mut self, call: impl FnOnce(&mut A) + 'static) {
        self.calls.push(Box::new(call));
    }

    /// Whether nothing was queued.
    pub fn is_empty(&self) -> bool {
        self.calls.is_empty()
    }

    /// Runs the calls on `app`, in the order they were queued.
    pub fn run(self, app: &mut A) {
        for call in self.calls {
            call(app);
        }
    }
}

impl<A> Default for Calls<A> {
    fn default() -> Self {
        Self::new()
    }
}

impl<A> fmt::Debug for Calls<A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Calls")
            .field("len", &self.calls.len())
            .finish()
    }
}

// ========================================================================
// Node Implementations
// ========================================================================

impl<A, C: Control<A>> Node<A> for C {
    fn create(&self, id: WidgetId) -> Box<dyn Any> {
        Box::new(Control::create(self, id))
    }

    fn owns(&self, widget: &dyn Any) -> bool {
        widget.is::<C::Widget>()
    }

    fn widget_name(&self) -> &'static str {
        let name = any::type_name::<C::Widget>();
        name.rsplit("::").next().unwrap_or(name)
    }

    fn sync(&self, widget: &mut dyn Any) {
        if let Some(widget) = widget.downcast_mut() {
            Control::sync(self, widget);
        }
    }

    fn handle(
        &self,
        widget: &mut dyn Any,
        input: &Input,
        cx: &mut EventCx<'_>,
        calls: &mut Calls<A>,
    ) -> bool {
        widget
            .downcast_mut()
            .is_some_and(|widget| Control::handle(self, widget, input, cx, calls))
    }

    fn dismissed(&self, widget: &mut dyn Any, calls: &mut Calls<A>) {
        if let Some(widget) = widget.downcast_mut() {
            Control::dismissed(self, widget, calls);
        }
    }

    fn draw(&self, widget: &mut dyn Any, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        if let Some(widget) = widget.downcast_mut() {
            Control::draw(self, widget, frame, area, theme);
        }
    }

    fn measure(&self, widget: &dyn Any, width: u16, theme: &Theme) -> usize {
        widget
            .downcast_ref()
            .map_or(0, |widget| Control::measure(self, widget, width, theme))
    }

    fn natural_width(&self, widget: &dyn Any, theme: &Theme) -> Option<u16> {
        widget
            .downcast_ref()
            .and_then(|widget| Control::natural_width(self, widget, theme))
    }

    fn set_focused(&self, widget: &mut dyn Any, focused: bool) {
        if let Some(widget) = widget.downcast_mut() {
            Control::set_focused(self, widget, focused);
        }
    }

    fn about_to_wait(&self, widget: &mut dyn Any, cx: &mut EventCx<'_>) -> Option<Instant> {
        widget
            .downcast_mut()
            .and_then(|widget| Control::about_to_wait(self, widget, cx))
    }
}
