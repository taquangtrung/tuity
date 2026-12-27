//! The types almost every tuity app names, for one glob import:
//!
//! ```
//! use tuity::prelude::*;
//! ```
//!
//! It holds the application contracts, the event context and frame, input
//! and keys, geometry, styled text, the theme, the event loop, and the view
//! tier's builders. Widgets and controls are imported by name from
//! [`widgets`](crate::widgets) and [`view::controls`](crate::view::controls).
//!
//! An app that names its own type `App` shadows the view tier's [`App`]
//! trait from the glob; implement it as `impl tuity::view::App for App`.

pub use crate::backend::TerminalError;
pub use crate::geometry::{Point, Rect, Size};
pub use crate::input::Input;
pub use crate::key::{Key, KeyCode, Mods};
pub use crate::runtime::{RunOptions, run};
pub use crate::style::{Color, Role, Style, Theme};
pub use crate::text::{Line, Span, Text};
pub use crate::ui::{Application, EventCx, Frame, Response, Widget, WidgetId};
pub use crate::view::{App, Element, column, layer, row, run_app, scroll, text};
