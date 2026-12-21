//! [`checkbox`]: a [`Checkbox`] showing one of the app's flags.

use std::sync::Arc;

use crate::key::Keymap;
use crate::text::Line;

use super::forward_to_widget;
use crate::backend::Input;
use crate::ui::{EventCx, Widget, WidgetId};
use crate::view::{Callback, Calls, Control, Element};
use crate::widgets::{ActivateAction, Checkbox, CheckboxResponse};

// ========================================================================
// Data Structures
// ========================================================================

/// A checkbox element.
#[derive(Debug)]
pub struct CheckboxControl<'a, A> {
    /// Whether the app's flag is set.
    checked: bool,
    /// The app's keymap, or `None` for the checkbox's own.
    keymap: Option<Arc<Keymap<ActivateAction>>>,
    /// What it says.
    label: &'a str,
    /// What a press runs, with the value it asks for.
    on_change: Option<Callback<A, bool>>,
}

// ========================================================================
// CheckboxControl Implementations
// ========================================================================

impl<A> CheckboxControl<'_, A> {
    /// Runs `apply` on the app with the value a press asks for.
    #[must_use]
    pub fn on_change(mut self, apply: impl Fn(&mut A, bool) + 'static) -> Self {
        self.on_change = Some(Callback::new(apply));
        self
    }

    /// Toggles by the keys `keymap` binds in place of
    /// [`Checkbox::default_keymap`].
    #[must_use]
    pub fn keymap(mut self, keymap: Arc<Keymap<ActivateAction>>) -> Self {
        self.keymap = Some(keymap);
        self
    }
}

impl<A: 'static> Control<A> for CheckboxControl<'_, A> {
    type Widget = Checkbox;

    fn create(&self, id: WidgetId) -> Checkbox {
        Checkbox::new(id, Line::raw(self.label.to_owned()))
    }

    fn sync(&self, widget: &mut Checkbox) {
        widget.set_label(Line::raw(self.label.to_owned()));
        widget.set_checked(self.checked);
        widget.set_keymap(self.keymap.clone());
    }

    fn handle(
        &self,
        widget: &mut Checkbox,
        input: &Input,
        cx: &mut EventCx<'_>,
        calls: &mut Calls<A>,
    ) -> bool {
        match widget.handle(input, cx) {
            CheckboxResponse::Toggled(checked) => {
                calls.report(self.on_change.as_ref(), checked);
                true
            }
            CheckboxResponse::Used => true,
            CheckboxResponse::Ignored => false,
        }
    }

    forward_to_widget!();
}

impl<'a, A: 'static> From<CheckboxControl<'a, A>> for Element<'a, A> {
    fn from(control: CheckboxControl<'a, A>) -> Self {
        Element::control(control)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// A checkbox saying `label`, ticked when `checked`.
pub fn checkbox<A>(label: &str, checked: bool) -> CheckboxControl<'_, A> {
    CheckboxControl {
        checked,
        keymap: None,
        label,
        on_change: None,
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use crate::geometry::Size;

    use super::*;
    use crate::testing::TreeWindow;
    use crate::view::{App, column};

    #[derive(Default)]
    struct Flags {
        locked: bool,
        wrap: bool,
    }

    impl App for Flags {
        fn view(&self) -> Element<'_, Self> {
            column([
                checkbox("Wrap", self.wrap)
                    .on_change(|app: &mut Self, on| app.wrap = on)
                    .into(),
                checkbox("Locked", self.locked).into(),
            ])
        }
    }

    #[test]
    fn test_press_sets_the_apps_flag_and_one_without_a_callback_keeps_the_apps_value() {
        let mut window = TreeWindow::new(Flags::default(), Size::new(20, 2));
        window.click_on("Wrap");
        assert!(window.app().wrap);
        assert_eq!(window.rows()[0], "[x] Wrap");
        window.click_on("Locked");
        assert!(!window.app().locked);
        assert_eq!(window.rows()[1], "[ ] Locked", "read-only");
    }
}
