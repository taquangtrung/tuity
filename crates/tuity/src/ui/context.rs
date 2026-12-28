//! [`EventCx`]: what a widget or app gets besides the input it handles
//! (the time, the screen size, the click count, the focus tree) and the
//! requests it makes back: a redraw, quitting, work that needs the terminal
//! to itself, and [`Effect`]s on the terminal. Effects are queued and written
//! after the frame, never at once, so they cannot tear a frame being written.

use std::fmt;
use std::time::{Duration, Instant};

use crate::cell::{CellBuffer, CursorShape};
use crate::geometry::{Point, Size};

use super::focus::FocusTree;
use super::widget::WidgetId;
use crate::input::Input;

// ========================================================================
// Constants
// ========================================================================

/// The longest pause between presses that still counts as one multi-click.
pub const MULTI_CLICK_INTERVAL: Duration = Duration::from_millis(400);

/// The most presses a multi-click counts before starting over.
const MAX_CLICKS: u8 = 3;

// ========================================================================
// Data Structures
// ========================================================================

/// What a handler is given and what it asks for, for one input.
#[derive(Debug)]
pub struct EventCx<'a> {
    /// The focus tree routing input.
    focus: &'a mut FocusTree,
    /// The last frame drawn, when there is a screen.
    last_frame: Option<&'a CellBuffer>,
    /// The state the handler reads and changes.
    state: &'a mut EventState,
}

/// The state behind an [`EventCx`]: what the runtime reads after handing
/// an input out.
///
/// Runtime plumbing, hidden from the docs and outside the stable API: an
/// app gets an [`EventCx`] from the runtime or from [`crate::testing`].
#[doc(hidden)]
#[derive(Debug)]
pub struct EventState {
    /// The presses counted in the current multi-click, 1 to 3.
    pub click_count: u8,
    /// The effects queued, oldest first.
    pub effects: Vec<Effect>,
    /// The time the input arrived.
    pub now: Instant,
    /// Whether the app asked to quit.
    pub quit: bool,
    /// Whether a redraw was requested.
    pub redraw: bool,
    /// The screen size.
    pub size: Size,
    /// The work that needs the terminal to itself, oldest first.
    pub suspensions: Vec<Suspension>,
}

/// Work that needs the terminal to itself, such as an external editor.
#[doc(hidden)]
pub struct Suspension(Box<dyn FnOnce() + Send>);

/// Counts presses at one cell into single, double, and triple clicks.
#[derive(Clone, Copy, Debug, Default)]
pub struct ClickCounter {
    /// The count, the cell, and the time of the last press.
    last: Option<LastPress>,
}

/// The last press a [`ClickCounter`] saw.
#[derive(Clone, Copy, Debug)]
struct LastPress {
    /// The presses counted so far.
    count: u8,
    /// When it came.
    at: Instant,
    /// Where it came.
    point: Point,
}

/// A request to the terminal, written after the frame.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum Effect {
    /// Rings the terminal's bell.
    Bell,
    /// Copies the text to the system clipboard through OSC 52.
    Copy(String),
    /// Shows a desktop notification.
    Notify(String),
    /// Changes the cursor's shape.
    SetCursorShape(CursorShape),
    /// Sets the window title.
    SetTitle(String),
}

// ========================================================================
// Suspension Implementations
// ========================================================================

impl Suspension {
    /// Does the work, blocking until it is done.
    pub(crate) fn run(self) {
        (self.0)();
    }
}

impl fmt::Debug for Suspension {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Suspension").finish_non_exhaustive()
    }
}

// ========================================================================
// ClickCounter Implementations
// ========================================================================

impl ClickCounter {
    /// A counter that has seen no press.
    pub fn new() -> Self {
        Self::default()
    }

    /// Counts a press at `point` at `at`: one more than the last press when
    /// it came at the same cell within [`MULTI_CLICK_INTERVAL`], starting
    /// over after a triple click; else 1.
    pub fn press(&mut self, point: Point, at: Instant) -> u8 {
        let continues = self.last.is_some_and(|last| {
            last.point == point
                && last.count < MAX_CLICKS
                && at.saturating_duration_since(last.at) <= MULTI_CLICK_INTERVAL
        });
        let count = match (continues, self.last) {
            (true, Some(last)) => last.count + 1,
            _ => 1,
        };
        self.last = Some(LastPress { count, at, point });
        count
    }
}

// ========================================================================
// EventCx Implementations
// ========================================================================

impl<'a> EventCx<'a> {
    /// A context over `state` and `focus`.
    #[doc(hidden)]
    pub fn new(state: &'a mut EventState, focus: &'a mut FocusTree) -> Self {
        Self {
            focus,
            last_frame: None,
            state,
        }
    }

    /// This context with `frame` for the last frame drawn.
    #[doc(hidden)]
    #[must_use]
    pub fn with_last_frame(mut self, frame: &'a CellBuffer) -> Self {
        self.last_frame = Some(frame);
        self
    }

    /// The cells the screen shows now, as the last frame drew them, or
    /// `None` when no screen is behind the context.
    pub fn last_frame(&self) -> Option<&'a CellBuffer> {
        self.last_frame
    }

    /// The time the input arrived.
    pub fn now(&self) -> Instant {
        self.state.now
    }

    /// The screen size.
    pub fn size(&self) -> Size {
        self.state.size
    }

    /// The presses counted in the current multi-click: 2 for a double
    /// click, 3 for a triple.
    pub fn click_count(&self) -> u8 {
        self.state.click_count
    }

    /// Asks for a frame to be drawn.
    pub fn request_redraw(&mut self) {
        self.state.redraw = true;
    }

    /// Queues `effect`, written after the next frame.
    pub fn push(&mut self, effect: Effect) {
        self.state.effects.push(effect);
    }

    /// Gives the terminal to `work`, such as an external editor or a shell,
    /// and takes it back with a full repaint once it returns. It runs after
    /// this input, on the loop's thread, and is dropped when the app quits
    /// first. Report its outcome through a [`Waker`](crate::runtime::Waker).
    pub fn suspend(&mut self, work: impl FnOnce() + Send + 'static) {
        self.state.suspensions.push(Suspension(Box::new(work)));
    }

    /// Asks the runtime to stop after this input.
    pub fn quit(&mut self) {
        self.state.quit = true;
    }

    /// The focus tree.
    pub fn focus(&mut self) -> &mut FocusTree {
        self.focus
    }

    /// Offers `input` along the focus tree's route, as
    /// [`FocusTree::dispatch`] does, lending `offer` this context too: a
    /// handler reads and changes the live focus tree, and its changes are
    /// kept.
    pub fn dispatch(
        &mut self,
        input: &Input,
        mut offer: impl FnMut(WidgetId, &Input, &mut EventCx<'_>) -> bool,
    ) -> bool {
        FocusTree::route(self, Self::focus, input, |cx, id, input| {
            offer(id, input, cx)
        })
    }
}

// ========================================================================
// EventState Implementations
// ========================================================================

impl EventState {
    /// The state of an input arriving at `now` on a screen of `size`.
    pub fn new(now: Instant, size: Size) -> Self {
        Self {
            click_count: 1,
            effects: Vec::new(),
            now,
            quit: false,
            redraw: false,
            size,
            suspensions: Vec::new(),
        }
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Rect;
    use crate::key::Key;

    fn two_fields() -> FocusTree {
        let mut focus = FocusTree::new();
        focus.begin_frame();
        focus.register(WidgetId::new("a"), Rect::new(0, 0, 5, 1));
        focus.register(WidgetId::new("b"), Rect::new(0, 1, 5, 1));
        focus.end_frame();
        focus
    }

    fn enter() -> Input {
        Input::Key("<enter>".parse::<Key>().unwrap())
    }

    #[test]
    fn test_focus_moved_by_a_handler_during_dispatch_is_kept() {
        let (a, b) = (WidgetId::new("a"), WidgetId::new("b"));
        let mut state = EventState::new(Instant::now(), Size::new(10, 2));
        let mut focus = two_fields();
        focus.focus(a);
        let mut cx = EventCx::new(&mut state, &mut focus);
        let used = cx.dispatch(&enter(), |id, _, cx| id == a && cx.focus().focus(b));
        assert!(used);
        assert_eq!(focus.focused(), Some(b));
    }

    #[test]
    fn test_handler_reads_the_live_focus_during_dispatch() {
        let a = WidgetId::new("a");
        let mut state = EventState::new(Instant::now(), Size::new(10, 2));
        let mut focus = two_fields();
        focus.focus(a);
        let mut cx = EventCx::new(&mut state, &mut focus);
        let mut seen = None;
        cx.dispatch(&enter(), |_, _, cx| {
            seen = cx.focus().focused();
            true
        });
        assert_eq!(seen, Some(a));
    }

    #[test]
    fn test_third_press_within_the_interval_at_one_cell_counts_three_clicks() {
        let start = Instant::now();
        let step = MULTI_CLICK_INTERVAL / 2;
        let mut counter = ClickCounter::new();
        let cell = Point::new(3, 4);
        let counts: Vec<u8> = (0..4)
            .map(|n| counter.press(cell, start + step * n))
            .collect();
        assert_eq!(counts, [1, 2, 3, 1], "a fourth press starts over");
    }

    #[test]
    fn test_a_slow_press_or_another_cell_starts_over() {
        let start = Instant::now();
        let mut counter = ClickCounter::new();
        counter.press(Point::new(1, 1), start);
        assert_eq!(counter.press(Point::new(2, 1), start), 1);
        assert_eq!(
            counter.press(Point::new(2, 1), start + MULTI_CLICK_INTERVAL * 2),
            1
        );
    }

    #[test]
    fn test_copy_request_is_queued_as_an_effect_not_written_immediately() {
        let mut state = EventState::new(Instant::now(), Size::new(10, 2));
        let mut focus = FocusTree::new();
        let mut cx = EventCx::new(&mut state, &mut focus);
        cx.push(Effect::Copy("text".into()));
        assert!(!cx.state.redraw);
        assert_eq!(state.effects, [Effect::Copy("text".into())]);
    }
}
