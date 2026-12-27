//! [`Input`]: what the user or the terminal did, as widgets and handlers
//! receive it, free of any terminal crate.

use crate::geometry::{Point, Size};
use crate::key::{Key, Mods};

// ========================================================================
// Data Structures
// ========================================================================

/// One input from the terminal.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum Input {
    /// The terminal window gained focus.
    FocusGained,
    /// The terminal window lost focus.
    FocusLost,
    /// A key was pressed.
    Key(Key),
    /// Text was pasted, all of it at once.
    Paste(String),
    /// A pointer button was pressed or released.
    PointerButton(ButtonInput),
    /// The pointer moved, with or without a button held. Moves with no
    /// button held arrive only under
    /// [`MouseMode::AllMotion`](crate::backend::MouseMode::AllMotion).
    PointerMoved(PointerMove),
    /// The terminal changed size.
    Resized(Size),
    /// The wheel turned.
    Wheel(WheelInput),
}

/// A pointer button pressed or released.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub struct ButtonInput {
    /// The button.
    pub button: PointerButton,
    /// The modifiers held.
    pub mods: Mods,
    /// The cell under the pointer.
    pub position: Point,
    /// Pressed (`true`) or released.
    pub pressed: bool,
}

/// A pointer button.
///
/// The back and forward side buttons are not reported: crossterm 0.29
/// rejects their SGR button codes (8 and 9) as unparsable and drops the
/// event without exposing its raw bytes, so tuity never sees them.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum PointerButton {
    /// The primary button.
    Left,
    /// The wheel button.
    Middle,
    /// The secondary button.
    Right,
}

/// The pointer moving. A move with no button held, a hover, arrives only
/// under [`MouseMode::AllMotion`](crate::backend::MouseMode::AllMotion).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub struct PointerMove {
    /// The button held while moving (a drag), or `None`.
    pub button: Option<PointerButton>,
    /// The modifiers held.
    pub mods: Mods,
    /// The cell the pointer moved to.
    pub position: Point,
}

/// The wheel turning.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub struct WheelInput {
    /// The columns to scroll: positive scrolls right, toward the end of a
    /// line. Shift with the vertical wheel is not turned into columns; a
    /// widget wanting that convention reads `mods`.
    pub cols: i16,
    /// The modifiers held.
    pub mods: Mods,
    /// The cell under the pointer.
    pub position: Point,
    /// The rows to scroll: positive scrolls toward the end.
    pub rows: i16,
}
