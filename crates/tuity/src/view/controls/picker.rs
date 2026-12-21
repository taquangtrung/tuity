//! [`picker`]: a [`Picker`] lent the app's items for each call.

use std::sync::Arc;

use crate::geometry::Rect;
use crate::key::Keymap;
use crate::style::Theme;

use crate::backend::Input;
use crate::ui::{EventCx, Frame, Widget, WidgetId};
use crate::view::{Callback, Calls, Control, Element};
use crate::widgets::{EditAction, ListAction, Picker, PickerResponse, PickerSource};

// ========================================================================
// Data Structures
// ========================================================================

/// A fuzzy picker element over the app's items.
#[derive(Debug)]
pub struct PickerControl<'a, A, S> {
    /// The app's keymap for the list, or `None` for the picker's own.
    keymap: Option<Arc<Keymap<ListAction>>>,
    /// What Escape runs.
    on_cancel: Option<Callback<A, ()>>,
    /// What choosing runs, with the item's index in the source.
    on_choose: Option<Callback<A, usize>>,
    /// The app's keymap for the query, or `None` for the field's own.
    query_keymap: Option<Arc<Keymap<EditAction>>>,
    /// The app's items.
    source: &'a S,
}

// ========================================================================
// PickerControl Implementations
// ========================================================================

impl<A, S> PickerControl<'_, A, S> {
    /// Runs `apply` on the app with the index, in the source, of the item
    /// chosen.
    #[must_use]
    pub fn on_choose(mut self, apply: impl Fn(&mut A, usize) + 'static) -> Self {
        self.on_choose = Some(Callback::new(apply));
        self
    }

    /// Runs `apply` on the app when Escape is pressed.
    #[must_use]
    pub fn on_cancel(mut self, apply: impl Fn(&mut A) + 'static) -> Self {
        self.on_cancel = Some(Callback::new(move |app: &mut A, ()| apply(app)));
        self
    }

    /// Runs the list actions `keymap` binds in place of
    /// [`Picker::default_keymap`].
    #[must_use]
    pub fn keymap(mut self, keymap: Arc<Keymap<ListAction>>) -> Self {
        self.keymap = Some(keymap);
        self
    }

    /// Edits the query by the actions `keymap` binds in place of
    /// [`TextField::default_keymap`](crate::widgets::TextField::default_keymap).
    #[must_use]
    pub fn query_keymap(mut self, keymap: Arc<Keymap<EditAction>>) -> Self {
        self.query_keymap = Some(keymap);
        self
    }
}

impl<A: 'static, S: PickerSource> Control<A> for PickerControl<'_, A, S> {
    type Widget = Picker;

    fn create(&self, id: WidgetId) -> Picker {
        Picker::new(id)
    }

    fn sync(&self, widget: &mut Picker) {
        widget.set_keymap(self.keymap.clone());
        widget.set_query_keymap(self.query_keymap.clone());
    }

    fn handle(
        &self,
        widget: &mut Picker,
        input: &Input,
        cx: &mut EventCx<'_>,
        calls: &mut Calls<A>,
    ) -> bool {
        let response = widget.lend(self.source).handle(input, cx);
        match response {
            PickerResponse::Chosen(index) => calls.report(self.on_choose.as_ref(), index),
            PickerResponse::Cancelled => calls.report(self.on_cancel.as_ref(), ()),
            _ => {}
        }
        response != PickerResponse::Ignored
    }

    fn draw(&self, widget: &mut Picker, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        widget.lend(self.source).draw(frame, area, theme);
    }

    fn measure(&self, widget: &Picker, _width: u16, _theme: &Theme) -> usize {
        widget.rows(self.source)
    }

    fn set_focused(&self, widget: &mut Picker, focused: bool) {
        widget.lend(self.source).set_focused(focused);
    }
}

impl<'a, A: 'static, S: PickerSource> From<PickerControl<'a, A, S>> for Element<'a, A> {
    fn from(control: PickerControl<'a, A, S>) -> Self {
        Element::control(control)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// A picker over `source`.
pub fn picker<A, S: PickerSource>(source: &S) -> PickerControl<'_, A, S> {
    PickerControl {
        keymap: None,
        on_cancel: None,
        on_choose: None,
        query_keymap: None,
        source,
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
    use crate::view::App;

    struct Files {
        chosen: Option<usize>,
        names: Names,
    }

    struct Names(Vec<&'static str>);

    impl PickerSource for Names {
        fn len(&self) -> usize {
            self.0.len()
        }

        fn label(&self, index: usize) -> &str {
            self.0[index]
        }
    }

    impl App for Files {
        fn view(&self) -> Element<'_, Self> {
            Element::from(
                picker(&self.names).on_choose(|app: &mut Self, index| app.chosen = Some(index)),
            )
        }
    }

    #[test]
    fn test_choosing_reports_the_index_in_the_source_not_the_filtered_row() {
        let files = Files {
            chosen: None,
            names: Names(vec!["main.rs", "lib.rs", "store.rs"]),
        };
        let mut window = TreeWindow::new(files, Size::new(30, 5));
        window.key("<tab>").type_text("store").key("RET");
        assert_eq!(window.app().chosen, Some(2));
    }
}
