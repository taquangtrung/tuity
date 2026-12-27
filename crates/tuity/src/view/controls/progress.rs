//! [`progress`]: a [`Progress`] bar of one of the app's tasks.

use std::marker::PhantomData;

use super::forward_to_widget;
use crate::input::Input;
use crate::ui::{EventCx, WidgetId};
use crate::view::{Calls, Control, Element};
use crate::widgets::Progress;

// ========================================================================
// Data Structures
// ========================================================================

/// A progress bar element.
#[derive(Debug)]
pub struct ProgressControl<'a, A> {
    /// The app it is drawn for.
    app: PhantomData<fn(&mut A)>,
    /// What is under way.
    label: &'a str,
    /// How much is done, or `None` when not known.
    ratio: Option<f32>,
}

// ========================================================================
// ProgressControl Implementations
// ========================================================================

impl<'a, A> ProgressControl<'a, A> {
    /// Shows `label` before the bar.
    #[must_use]
    pub fn label(mut self, label: &'a str) -> Self {
        self.label = label;
        self
    }
}

impl<A: 'static> Control<A> for ProgressControl<'_, A> {
    type Widget = Progress;

    fn create(&self, id: WidgetId) -> Progress {
        Progress::new(id)
    }

    fn sync(&self, widget: &mut Progress) {
        widget.set_label(self.label);
        widget.set_ratio(self.ratio);
    }

    fn handle(
        &self,
        _widget: &mut Progress,
        _input: &Input,
        _cx: &mut EventCx<'_>,
        _calls: &mut Calls<A>,
    ) -> bool {
        false
    }

    forward_to_widget!();
}

impl<'a, A: 'static> From<ProgressControl<'a, A>> for Element<'a, A> {
    fn from(control: ProgressControl<'a, A>) -> Self {
        Element::control(control)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// A bar with `ratio` of the task done, 0 to 1, or a moving block when
/// `None`.
pub fn progress<'a, A>(ratio: impl Into<Option<f32>>) -> ProgressControl<'a, A> {
    ProgressControl {
        app: PhantomData,
        label: "",
        ratio: ratio.into(),
    }
}
