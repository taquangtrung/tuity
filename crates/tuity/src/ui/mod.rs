//! The UI layer: the [`Widget`] contract, the [`Frame`] widgets draw on,
//! the [`FocusTree`] that routes input, the [`EventCx`] a handler works
//! through, and the [`Application`] the runtime drives.

mod application;
mod context;
mod focus;
mod frame;
mod widget;

pub use application::Application;
pub use context::{ClickCounter, Effect, EventCx, EventState, MULTI_CLICK_INTERVAL, Suspension};
pub use focus::FocusTree;
pub use frame::{Frame, Overlay};
pub use widget::{Lent, Response, Widget, WidgetId};
