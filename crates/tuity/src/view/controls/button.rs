//! [`button`]: a [`Button`] that runs a callback when pressed.

use std::sync::Arc;

use crate::key::Keymap;
use crate::style::Theme;
use crate::text::Line;

use super::forward_to_widget;
use crate::backend::Input;
use crate::ui::{EventCx, Widget, WidgetId};
use crate::view::{Callback, Calls, Control, Element};
use crate::widgets::{ActivateAction, Button, ButtonResponse};

// ========================================================================
// Data Structures
// ========================================================================

/// A button element; disabled until it has [`ButtonControl::on_press`].
#[derive(Debug)]
pub struct ButtonControl<'a, A> {
    /// The app's keymap, or `None` for the button's own.
    keymap: Option<Arc<Keymap<ActivateAction>>>,
    /// What it says.
    label: &'a str,
    /// What a press runs.
    on_press: Option<Callback<A, ()>>,
}

// ========================================================================
// ButtonControl Implementations
// ========================================================================

impl<A> ButtonControl<'_, A> {
    /// Runs `apply` on the app when the button is pressed.
    #[must_use]
    pub fn on_press(mut self, apply: impl Fn(&mut A) + 'static) -> Self {
        self.on_press = Some(Callback::new(move |app: &mut A, ()| apply(app)));
        self
    }

    /// Presses by the keys `keymap` binds in place of
    /// [`Button::default_keymap`].
    #[must_use]
    pub fn keymap(mut self, keymap: Arc<Keymap<ActivateAction>>) -> Self {
        self.keymap = Some(keymap);
        self
    }
}

impl<A: 'static> Control<A> for ButtonControl<'_, A> {
    type Widget = Button;

    fn create(&self, id: WidgetId) -> Button {
        Button::new(id, Line::raw(self.label.to_owned()))
    }

    fn sync(&self, widget: &mut Button) {
        widget.set_label(Line::raw(self.label.to_owned()));
        widget.set_enabled(self.on_press.is_some());
        widget.set_keymap(self.keymap.clone());
    }

    fn handle(
        &self,
        widget: &mut Button,
        input: &Input,
        cx: &mut EventCx<'_>,
        calls: &mut Calls<A>,
    ) -> bool {
        let response = widget.handle(input, cx);
        if response == ButtonResponse::Pressed {
            calls.report(self.on_press.as_ref(), ());
        }
        response != ButtonResponse::Ignored
    }

    fn natural_width(&self, widget: &Button, _theme: &Theme) -> Option<u16> {
        Some(widget.width())
    }

    forward_to_widget!();
}

impl<'a, A: 'static> From<ButtonControl<'a, A>> for Element<'a, A> {
    fn from(control: ButtonControl<'a, A>) -> Self {
        Element::control(control)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// A button saying `label`.
pub fn button<A>(label: &str) -> ButtonControl<'_, A> {
    ButtonControl {
        keymap: None,
        label,
        on_press: None,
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
    struct Counter {
        presses: u32,
    }

    impl App for Counter {
        fn view(&self) -> Element<'_, Self> {
            column([
                button("Add")
                    .on_press(|app: &mut Self| app.presses += 1)
                    .into(),
                button("Off").into(),
            ])
        }
    }

    /// A button pressed by `g g`, its keymap built afresh on every view.
    #[derive(Default)]
    struct Shortcut {
        presses: u32,
    }

    impl App for Shortcut {
        fn view(&self) -> Element<'_, Self> {
            let mut keymap = Button::default_keymap();
            keymap
                .bind_notation("g g", ActivateAction::Activate)
                .unwrap();
            button("Go")
                .keymap(Arc::new(keymap))
                .on_press(|app: &mut Self| app.presses += 1)
                .into()
        }
    }

    #[test]
    fn test_a_keymap_built_in_view_keeps_a_sequence_begun_across_rebuilds() {
        let mut window = TreeWindow::new(Shortcut::default(), Size::new(20, 1));
        window.key("<tab>").key("g").key("g");
        assert_eq!(window.app().presses, 1);
    }

    #[test]
    fn test_click_or_enter_presses_and_a_button_without_a_callback_is_disabled() {
        let mut window = TreeWindow::new(Counter::default(), Size::new(20, 3));
        window.click_on("Add");
        assert_eq!(window.app().presses, 1);
        window.key("<tab>").key("RET");
        assert_eq!(window.app().presses, 2);
        window.click_on("Off");
        assert_eq!(window.app().presses, 2, "disabled");
    }
}
