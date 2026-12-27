//! [`Splitter`]: the line between two panes, dragged with the mouse, or
//! moved with the arrow keys while it has the keyboard. It only says how far
//! it was moved: the app keeps the size of a pane and changes that.

use crate::geometry::Rect;
use crate::input::{Input, PointerButton};
use crate::key::{KeyCode, Mods};
use crate::style::{Role, Theme};
use crate::ui::{EventCx, Frame, Response, Widget, WidgetId};

use super::text_field::{left_drag, left_press};

// ========================================================================
// Constants
// ========================================================================

/// What the line is drawn with, down and across.
const DOWN: &str = "│";
const ACROSS: &str = "─";

/// The cells the line is thick.
const THICKNESS: u16 = 1;

/// The cells an arrow key moves the line.
const KEY_STEP: i16 = 1;

// ========================================================================
// Data Structures
// ========================================================================

/// A line between two panes that can be moved.
#[derive(Clone, Debug)]
pub struct Splitter {
    /// Where it was last drawn, moved along as a drag moves it before the
    /// next frame.
    area: Rect,
    /// Which panes it is between.
    between: Panes,
    /// Whether a left press on it is held.
    dragging: bool,
    /// Whether it has the keyboard.
    focused: bool,
    /// Its id.
    id: WidgetId,
}

/// How the two panes of a [`Splitter`] lie.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Panes {
    /// Side by side, the line running down between them.
    SideBySide,
    /// One above the other, the line running across between them.
    Stacked,
}

/// What a splitter did with an input.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum SplitterResponse {
    /// The input was not for the splitter.
    Ignored,
    /// It was moved this many cells right or down, or left or up when
    /// negative: change the size of the pane before it by as many.
    Moved(i16),
    /// It was pressed or let go.
    Used,
}

// ========================================================================
// Splitter Implementations
// ========================================================================

impl Splitter {
    /// The line between two panes lying as `between` says.
    pub fn new(id: WidgetId, between: Panes) -> Self {
        Self {
            area: Rect::default(),
            between,
            dragging: false,
            focused: false,
            id,
        }
    }

    /// Says how the panes lie from now on.
    pub fn set_between(&mut self, between: Panes) {
        self.between = between;
    }

    /// Follows the pointer to cell `to` along the way the line moves.
    fn follow(&mut self, x: u16, y: u16) -> SplitterResponse {
        let (at, to) = match self.between {
            Panes::SideBySide => (&mut self.area.x, x),
            Panes::Stacked => (&mut self.area.y, y),
        };
        let moved = i32::from(to) - i32::from(*at);
        *at = to;
        match i16::try_from(moved) {
            Ok(0) | Err(_) => SplitterResponse::Used,
            Ok(moved) => SplitterResponse::Moved(moved),
        }
    }
}

impl Widget for Splitter {
    type Response = SplitterResponse;
    type Output = ();

    fn id(&self) -> WidgetId {
        self.id
    }

    fn handle(&mut self, input: &Input, _cx: &mut EventCx<'_>) -> SplitterResponse {
        match input {
            Input::Key(key) if key.mods == Mods::NONE => match (self.between, key.code) {
                (Panes::SideBySide, KeyCode::Left) | (Panes::Stacked, KeyCode::Up) => {
                    SplitterResponse::Moved(-KEY_STEP)
                }
                (Panes::SideBySide, KeyCode::Right) | (Panes::Stacked, KeyCode::Down) => {
                    SplitterResponse::Moved(KEY_STEP)
                }
                _ => SplitterResponse::Ignored,
            },
            Input::PointerButton(button) if left_press(button, self.area).is_some() => {
                self.dragging = true;
                SplitterResponse::Used
            }
            Input::PointerButton(button)
                if self.dragging && !button.pressed && button.button == PointerButton::Left =>
            {
                self.dragging = false;
                SplitterResponse::Used
            }
            Input::PointerMoved(moved) => match left_drag(moved, self.dragging) {
                Some(to) => self.follow(to.x, to.y),
                None => SplitterResponse::Ignored,
            },
            _ => SplitterResponse::Ignored,
        }
    }

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        self.area = match self.between {
            Panes::SideBySide => area.split_left(THICKNESS).0,
            Panes::Stacked => area.split_top(THICKNESS).0,
        };
        frame.focus().register(self.id, self.area);
        let style = match self.focused || self.dragging {
            true => theme.style(Role::Accent),
            false => theme.style(Role::Border),
        };
        let glyphs = match self.between {
            Panes::SideBySide => DOWN.to_owned(),
            Panes::Stacked => ACROSS.repeat(usize::from(self.area.width)),
        };
        for y in self.area.y..self.area.bottom() {
            let row = Rect::new(self.area.x, y, self.area.width, 1);
            frame.draw_str(row, &glyphs, style);
        }
    }

    fn measure(&self, _width: u16, _theme: &Theme) -> usize {
        usize::from(THICKNESS)
    }

    fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    fn is_focused(&self) -> bool {
        self.focused
    }
}

// ========================================================================
// SplitterResponse Implementations
// ========================================================================

impl Response for SplitterResponse {
    fn is_ignored(&self) -> bool {
        *self == Self::Ignored
    }
}
