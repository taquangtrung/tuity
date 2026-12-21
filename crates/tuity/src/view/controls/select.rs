//! [`select`]: a [`Select`] choosing one of the app's values.

use std::sync::Arc;

use crate::key::Keymap;
use crate::style::Theme;
use crate::text::Line;

use super::forward_to_widget;
use crate::backend::Input;
use crate::ui::{EventCx, Widget, WidgetId};
use crate::view::{Callback, Calls, Control, Element};
use crate::widgets::{ActivateAction, ListAction, Select, SelectResponse};

// ========================================================================
// Data Structures
// ========================================================================

/// A select element over values of `T`.
#[derive(Debug)]
pub struct SelectControl<'a, A, T> {
    /// The app's keymap for the closed select, or `None` for the select's
    /// own.
    activate_keymap: Option<Arc<Keymap<ActivateAction>>>,
    /// The value shown.
    chosen: &'a T,
    /// The app's keymap for the open list, or `None` for the select's own.
    keymap: Option<Arc<Keymap<ListAction>>>,
    /// What a choice runs, with the value chosen.
    on_change: Option<Callback<A, T>>,
    /// Each value and its label.
    options: &'a [(T, &'a str)],
}

// ========================================================================
// SelectControl Implementations
// ========================================================================

impl<A, T> SelectControl<'_, A, T> {
    /// Runs `apply` on the app with the value the user chose.
    #[must_use]
    pub fn on_change(mut self, apply: impl Fn(&mut A, T) + 'static) -> Self {
        self.on_change = Some(Callback::new(apply));
        self
    }

    /// Runs the actions `keymap` binds while open in place of
    /// [`Select::default_keymap`].
    #[must_use]
    pub fn keymap(mut self, keymap: Arc<Keymap<ListAction>>) -> Self {
        self.keymap = Some(keymap);
        self
    }

    /// Opens by the keys `keymap` binds while closed in place of
    /// [`Select::default_activate_keymap`].
    #[must_use]
    pub fn activate_keymap(mut self, keymap: Arc<Keymap<ActivateAction>>) -> Self {
        self.activate_keymap = Some(keymap);
        self
    }

    /// The labels, as the widget shows them.
    fn labels(&self) -> Vec<Line> {
        self.options
            .iter()
            .map(|(_, label)| Line::raw((*label).to_owned()))
            .collect()
    }

    /// The index of the value shown, or the first when it is none of them.
    fn chosen_index(&self) -> usize
    where
        T: PartialEq,
    {
        self.options
            .iter()
            .position(|(value, _)| value == self.chosen)
            .unwrap_or(0)
    }
}

impl<A: 'static, T: Clone + PartialEq + 'static> Control<A> for SelectControl<'_, A, T> {
    type Widget = Select;

    fn create(&self, id: WidgetId) -> Select {
        Select::new(id, self.labels())
    }

    fn sync(&self, widget: &mut Select) {
        widget.set_options(self.labels());
        widget.set_chosen(self.chosen_index());
        widget.set_keymap(self.keymap.clone());
        widget.set_activate_keymap(self.activate_keymap.clone());
    }

    fn handle(
        &self,
        widget: &mut Select,
        input: &Input,
        cx: &mut EventCx<'_>,
        calls: &mut Calls<A>,
    ) -> bool {
        let response = widget.handle(input, cx);
        if let SelectResponse::Chosen(index) = response
            && let Some((value, _)) = self.options.get(index)
        {
            calls.report(self.on_change.as_ref(), value.clone());
        }
        response != SelectResponse::Ignored
    }

    fn natural_width(&self, widget: &Select, _theme: &Theme) -> Option<u16> {
        Some(widget.width())
    }

    forward_to_widget!();
}

impl<'a, A: 'static, T: Clone + PartialEq + 'static> From<SelectControl<'a, A, T>>
    for Element<'a, A>
{
    fn from(control: SelectControl<'a, A, T>) -> Self {
        Element::control(control)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// A select of `options`, each a value and its label, showing `chosen`.
pub fn select<'a, A, T>(options: &'a [(T, &'a str)], chosen: &'a T) -> SelectControl<'a, A, T> {
    SelectControl {
        activate_keymap: None,
        chosen,
        keymap: None,
        on_change: None,
        options,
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
    use crate::view::{App, column, text};

    const THEMES: [(u8, &str); 3] = [(0, "Dark"), (1, "Light"), (2, "Solarized")];

    #[derive(Default)]
    struct Settings {
        theme: u8,
    }

    impl App for Settings {
        fn view(&self) -> Element<'_, Self> {
            column([
                select(&THEMES, &self.theme)
                    .on_change(|app: &mut Self, theme| app.theme = theme)
                    .into(),
                text(Line::raw("below")),
            ])
        }
    }

    #[test]
    fn test_open_list_draws_over_the_rows_below_and_a_choice_reaches_the_app() {
        let mut window = TreeWindow::new(Settings::default(), Size::new(20, 5));
        assert_eq!(window.rows()[0], "Dark ▾");
        window.click_on("Dark");
        assert_eq!(window.rows()[1], "Dark", "the list covers the text below");
        window.key("<down>").key("<down>").key("RET");
        assert_eq!(window.app().theme, 2);
        assert_eq!(window.rows()[..2], ["Solarized ▾", "below"]);
        window.click_on("Solarized").click_on("Light");
        assert_eq!(window.app().theme, 1, "a click on a row chooses it");
    }
}
