//! The state widgets are built on, as plain values with no drawing in them:
//! a field's text and caret ([`LineEdit`]), a long list's cursor and
//! scroll ([`ListState`]), a tall view's scroll ([`ScrollState`]), fuzzy
//! matching for pickers ([`fuzzy`]), values that ease over time
//! ([`Tween`], [`Animator`]), and smooth scrolling ([`SmoothScroll`]).
//!
//! An app writing a widget of its own builds on these as tuity's widgets do;
//! one using tuity's widgets seldom needs them.

pub mod fuzzy;
mod line_edit;
mod list;
mod motion;
mod scroll;
mod scroll_state;

pub use line_edit::{Case, Edit, LineEdit};
pub use list::{ListState, scroll_to_show};
pub(crate) use motion::FRAME_INTERVAL;
pub use motion::{
    Animator, BLINK_TIMEOUT, Blink, DEFAULT_CARET_BLINK, DEFAULT_HOVER_FADE, Easing, HoverFade,
    Lerp, Motion, Repeat, Tween,
};
pub use scroll::{SMOOTH_SCROLL_DURATION, SmoothScroll};
pub use scroll_state::ScrollState;
