//! [`Widget`]: the one contract every tuity widget keeps, so an app drives
//! a transcript, a picker, and an editor the same way: hand it each
//! [`Input`] meant for it through [`Widget::handle`], which answers with a
//! response typed for that widget, and draw it into an area with
//! [`Widget::draw`], which returns what the drawing tells the app.
//!
//! The contract is per call and keeps no tree of widgets: the app owns its
//! widgets and decides which input goes where, by hand or through the
//! [`FocusTree`](super::FocusTree). A widget that shows data the app owns
//! is [`Lent`] that data for one call by its `lend` method, and the loan is
//! the widget: `transcript.lend(&items).draw(frame, area, theme)`.

use std::time::Instant;

use crate::geometry::Rect;
use crate::style::Theme;

use super::context::EventCx;
use super::frame::Frame;
use crate::backend::Input;

// ========================================================================
// Constants
// ========================================================================

/// The FNV-1a offset basis, where a [`WidgetId`] hash starts.
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

/// The FNV-1a prime, which mixes each byte into a [`WidgetId`] hash.
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

// ========================================================================
// Data Structures
// ========================================================================

/// A widget lent the data it shows, for one call: the widget `W` and the
/// loan `M`, a reference to the app's data. Made by the widget's `lend`
/// method; it is itself a [`Widget`].
#[derive(Debug)]
pub struct Lent<'a, W, M> {
    /// The data lent.
    pub model: M,
    /// The widget.
    pub widget: &'a mut W,
}

/// The stable identity of a widget: its focus stop and, in the view tier,
/// its store key. The same name always makes the same id.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct WidgetId(u64);

// ========================================================================
// Traits
// ========================================================================

/// What every widget's response says besides its payload: whether the
/// widget used the input, so a dispatcher stops there or offers it on.
pub trait Response {
    /// Whether the widget left the input alone.
    fn is_ignored(&self) -> bool;

    /// Keeps this response in `slot` for the app to act on after dispatch,
    /// and says whether the widget used the input.
    fn keep(self, slot: &mut Option<Self>) -> bool
    where
        Self: Sized,
    {
        let used = !self.is_ignored();
        *slot = Some(self);
        used
    }
}

/// What every widget does: react to an input, draw itself, and say how
/// many rows it needs.
pub trait Widget {
    /// What [`Widget::handle`] answers.
    type Response: Response;
    /// What [`Widget::draw`] returns: `()`, or an area or position the app
    /// needs, such as a block's inner area.
    type Output;

    /// The widget's stable id.
    fn id(&self) -> WidgetId;

    /// Reacts to `input`.
    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) -> Self::Response;

    /// Draws the widget into `area` of `frame`.
    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, theme: &Theme) -> Self::Output;

    /// The rows the widget needs at `width`.
    fn measure(&self, width: u16, theme: &Theme) -> usize;

    /// Tells the widget whether it has the keyboard; called before drawing.
    fn set_focused(&mut self, _focused: bool) {}

    /// Whether the widget was last told it has the keyboard.
    fn is_focused(&self) -> bool {
        false
    }

    /// When the widget next needs a frame (a caret blink, a spinner), or
    /// `None` when it is at rest.
    fn about_to_wait(&mut self, _cx: &mut EventCx<'_>) -> Option<Instant> {
        None
    }
}

// ========================================================================
// Lent Implementations
// ========================================================================

impl<'a, W, M> Lent<'a, W, M> {
    /// `widget` lent `model`.
    pub fn new(widget: &'a mut W, model: M) -> Self {
        Self { model, widget }
    }
}

// ========================================================================
// Response Implementations
// ========================================================================

impl Response for () {
    /// A widget that takes no input leaves every input alone.
    fn is_ignored(&self) -> bool {
        true
    }
}

// ========================================================================
// WidgetId Implementations
// ========================================================================

impl WidgetId {
    /// The id named `name`.
    pub const fn new(name: &str) -> Self {
        Self(fnv(FNV_OFFSET, name.as_bytes()))
    }

    /// The id of the `index`th child of this one: the same parent and
    /// index always make the same id.
    #[must_use]
    pub const fn child(self, index: usize) -> Self {
        Self(fnv(self.0, &(index as u64).to_le_bytes()))
    }

    /// The raw hash.
    pub const fn get(self) -> u64 {
        self.0
    }
}

// ========================================================================
// Functions
// ========================================================================

/// `hash` with `bytes` mixed in, by FNV-1a.
const fn fnv(hash: u64, bytes: &[u8]) -> u64 {
    let mut hash = hash;
    let mut index = 0;
    while index < bytes.len() {
        hash ^= bytes[index] as u64;
        hash = hash.wrapping_mul(FNV_PRIME);
        index += 1;
    }
    hash
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq)]
    enum Answer {
        Ignored,
        Used,
    }

    impl Response for Answer {
        fn is_ignored(&self) -> bool {
            *self == Self::Ignored
        }
    }

    #[test]
    fn test_unit_response_is_ignored() {
        assert!(().is_ignored());
    }

    #[test]
    fn test_keep_stores_the_response_and_reports_whether_it_was_used() {
        let mut slot = None;
        assert!(Answer::Used.keep(&mut slot));
        assert_eq!(slot, Some(Answer::Used));
        assert!(!Answer::Ignored.keep(&mut slot));
        assert_eq!(slot, Some(Answer::Ignored));
    }

    #[test]
    fn test_child_ids_differ_by_parent_and_index() {
        let list = WidgetId::new("list");
        assert_eq!(list.child(3), WidgetId::new("list").child(3));
        assert_ne!(list.child(3), list.child(4));
        assert_ne!(list.child(3), WidgetId::new("menu").child(3));
    }
}
