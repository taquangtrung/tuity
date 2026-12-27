//! [`DragSelection`]: a transcript's selection and the press and drag that
//! make it, the scrolling of a drag held past an edge included.

use std::time::{Duration, Instant};

use crate::geometry::{Point, Rect, Size};

use super::blocks::MovedBlocks;
use super::selection::{Granularity, Selection, TextPosition};

// ========================================================================
// Constants
// ========================================================================

/// The time between two rows scrolled while a drag is held past an edge.
pub(super) const AUTOSCROLL_INTERVAL: Duration = Duration::from_millis(40);

// ========================================================================
// Data Structures
// ========================================================================

/// A selection, and the press and drag that make it.
#[derive(Debug, Default)]
pub(super) struct DragSelection {
    /// The scrolling of a drag held past an edge, while one is.
    autoscroll: Option<Autoscroll>,
    /// Whether the button is held after a press that started a selection.
    is_held: bool,
    /// The ends of the press the selection started from.
    press: Option<(TextPosition, TextPosition)>,
    /// The screen row of that press.
    press_row: u16,
    /// The selection, empty after a press alone.
    selection: Option<Selection>,
}

/// The scrolling of a drag held past an edge.
#[derive(Clone, Copy, Debug)]
pub(super) struct Autoscroll {
    /// When the next row is due.
    pub(super) at: Instant,
    /// Where the pointer is held.
    pub(super) point: Point,
}

// ========================================================================
// DragSelection Implementations
// ========================================================================

impl DragSelection {
    // --------------------------------------------------------------------
    // Reading
    // --------------------------------------------------------------------

    /// The selection, unless it covers nothing.
    pub(super) fn selection(&self) -> Option<&Selection> {
        self.selection
            .as_ref()
            .filter(|selection| !selection.is_empty())
    }

    /// Whether the button is held after a press that started a selection.
    pub(super) fn is_held(&self) -> bool {
        self.is_held
    }

    /// The scrolling of a drag held past an edge, while one is.
    pub(super) fn autoscroll(&self) -> Option<Autoscroll> {
        self.autoscroll
    }

    /// How the selection grows, while there is a press to grow it from.
    pub(super) fn granularity(&self) -> Option<Granularity> {
        self.press.and(self.selection).map(|held| held.granularity)
    }

    /// The indices of the blocks the selection and the press end in.
    pub(super) fn held_blocks(&self) -> impl Iterator<Item = usize> {
        let selected = self
            .selection
            .into_iter()
            .flat_map(|selection| [selection.anchor, selection.head]);
        let pressed = self.press.into_iter().flat_map(|(start, end)| [start, end]);
        selected.chain(pressed).map(|position| position.index)
    }

    /// The rows a drag at `point` scrolls a view at `area` by: one up above
    /// it, one down below it. A pointer cannot leave a `screen` whose edge
    /// the view touches, so there its first or last row counts as past it,
    /// except for a drag along the row it was pressed on.
    pub(super) fn rows_past_edge(&self, area: Rect, point: Point, screen: Size) -> isize {
        let last = area.bottom().saturating_sub(1);
        let left_press_row = point.y != self.press_row;
        let at_top = area.y == 0 && point.y == 0 && left_press_row;
        let at_bottom = last + 1 >= screen.height && point.y == last && left_press_row;
        if point.y < area.y || at_top {
            -1
        } else if point.y > last || at_bottom {
            1
        } else {
            0
        }
    }

    // --------------------------------------------------------------------
    // Changing
    // --------------------------------------------------------------------

    /// Starts a selection at a press on screen row `row`, from `ends`, what
    /// `granularity` grows the pressed position to.
    pub(super) fn press(
        &mut self,
        ends: (TextPosition, TextPosition),
        granularity: Granularity,
        row: u16,
    ) {
        *self = Self {
            autoscroll: None,
            is_held: true,
            press: Some(ends),
            press_row: row,
            selection: Some(Selection {
                anchor: ends.0,
                granularity,
                head: ends.1,
            }),
        };
    }

    /// Moves the head to `position`, which the granularity grows to `ends`,
    /// keeping all of what was pressed on selected.
    pub(super) fn extend(&mut self, position: TextPosition, ends: (TextPosition, TextPosition)) {
        let (Some(press), Some(selection)) = (self.press, self.selection.as_mut()) else {
            return;
        };
        (selection.anchor, selection.head) = match position < press.0 {
            true => (press.1, ends.0),
            false => (press.0, ends.1),
        };
    }

    /// Ends the drag, keeping the selection.
    pub(super) fn release(&mut self) {
        self.autoscroll = None;
        self.is_held = false;
    }

    /// Drops the selection and any drag.
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    /// Follows the blocks held to where they `moved`; the selection and the
    /// press each go when a block they hold went.
    pub(super) fn follow(&mut self, moved: &MovedBlocks) {
        self.selection = self.selection.and_then(|selection| {
            Some(Selection {
                anchor: moved.follow(selection.anchor)?,
                head: moved.follow(selection.head)?,
                ..selection
            })
        });
        self.press = self
            .press
            .and_then(|(start, end)| Some((moved.follow(start)?, moved.follow(end)?)));
    }

    /// Notes the drag held at `point`, `rows` past an edge or 0, and
    /// returns whether to scroll now. The next row then comes an interval
    /// later, and moving meanwhile does not hurry it.
    pub(super) fn hold_at(&mut self, point: Point, rows: isize, now: Instant) -> bool {
        let waiting = self.autoscroll.filter(|held| held.at > now);
        self.autoscroll = (rows != 0).then(|| Autoscroll {
            at: waiting.map_or(now + AUTOSCROLL_INTERVAL, |held| held.at),
            point,
        });
        rows != 0 && waiting.is_none()
    }

    /// Has the next row scrolled an interval after `now` if the drag `goes_on`
    /// scrolling, or else stops.
    pub(super) fn continue_scrolling(&mut self, goes_on: bool, now: Instant) {
        self.autoscroll = self.autoscroll.filter(|_| goes_on).map(|held| Autoscroll {
            at: now + AUTOSCROLL_INTERVAL,
            ..held
        });
    }
}
