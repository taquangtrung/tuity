//! The view tier: an app describes its screen as a tree of elements,
//! rebuilt from its state on every input and frame, and the store keeps
//! each widget's view state by id between rebuilds.
//!
//! The tier is `!Send` by design: a [`Callback`] shares its closure through
//! an `Rc`, and the [`Store`] keeps widgets as `dyn Any`. Run a [`ViewApp`]
//! on the thread that owns the terminal, and reach it from other threads
//! through the runtime's [`Waker`](crate::runtime::Waker).

mod app;
mod control;
pub mod controls;
mod element;
mod inspector;
pub mod layout;
mod store;

pub use app::{App, Update, ViewApp, run_app};
pub use control::{Callback, Calls, Control};
pub use element::{Element, Layer, column, layer, row, scroll, text};
#[doc(hidden)]
pub use store::{Handled, Store};
