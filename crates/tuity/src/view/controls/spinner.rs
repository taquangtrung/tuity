//! [`spinner`]: a [`Spinner`] turning while it is in the tree.

use std::marker::PhantomData;

use super::forward_to_widget;
use crate::input::Input;
use crate::style::Theme;
use crate::text::width::width;
use crate::ui::{EventCx, WidgetId};
use crate::view::{Calls, Control, Element};
use crate::widgets::Spinner;

// ========================================================================
// Data Structures
// ========================================================================

/// A spinner element, as wide as the theme's frames.
#[derive(Debug)]
pub struct SpinnerControl<A> {
    /// The app it is drawn for.
    app: PhantomData<fn(&mut A)>,
}

// ========================================================================
// SpinnerControl Implementations
// ========================================================================

impl<A: 'static> Control<A> for SpinnerControl<A> {
    type Widget = Spinner;

    fn create(&self, id: WidgetId) -> Spinner {
        Spinner::new(id)
    }

    fn handle(
        &self,
        _widget: &mut Spinner,
        _input: &Input,
        _cx: &mut EventCx<'_>,
        _calls: &mut Calls<A>,
    ) -> bool {
        false
    }

    fn natural_width(&self, _widget: &Spinner, theme: &Theme) -> Option<u16> {
        let widest = theme.spinner().iter().map(|frame| width(frame)).max();
        u16::try_from(widest.unwrap_or(0)).ok()
    }

    forward_to_widget!();
}

impl<A: 'static> From<SpinnerControl<A>> for Element<'_, A> {
    fn from(control: SpinnerControl<A>) -> Self {
        Element::control(control)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// A spinner, such as before the name of a task in a row.
pub fn spinner<A>() -> SpinnerControl<A> {
    SpinnerControl { app: PhantomData }
}
