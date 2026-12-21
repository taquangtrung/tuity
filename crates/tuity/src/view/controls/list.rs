//! [`list`]: a [`List`] lent the app's rows for each call.

use std::sync::Arc;

use crate::geometry::Rect;
use crate::key::Keymap;
use crate::style::Theme;

use crate::backend::Input;
use crate::ui::{EventCx, Frame, Widget, WidgetId};
use crate::view::{Callback, Calls, Control, Element};
use crate::widgets::{List, ListAction, ListResponse, ListSource};

// ========================================================================
// Data Structures
// ========================================================================

/// A scrollable list element over the app's rows.
#[derive(Debug)]
pub struct ListControl<'a, A, S> {
    /// The app's keymap, or `None` for the list's own.
    keymap: Option<Arc<Keymap<ListAction>>>,
    /// Whether rows can be selected as well as pointed at.
    multi_select: bool,
    /// What activating a row runs, with the row's index.
    on_activate: Option<Callback<A, usize>>,
    /// What moving the cursor runs, with the row it is on.
    on_move: Option<Callback<A, usize>>,
    /// What toggling a row runs, with the row's index.
    on_toggle: Option<Callback<A, usize>>,
    /// The app's rows.
    source: &'a S,
}

// ========================================================================
// ListControl Implementations
// ========================================================================

impl<A, S> ListControl<'_, A, S> {
    /// Runs `apply` on the app with the index of the row Enter or a double
    /// click activated.
    #[must_use]
    pub fn on_activate(mut self, apply: impl Fn(&mut A, usize) + 'static) -> Self {
        self.on_activate = Some(Callback::new(apply));
        self
    }

    /// Runs `apply` on the app with the row the cursor is on after it
    /// moves or the list scrolls.
    #[must_use]
    pub fn on_move(mut self, apply: impl Fn(&mut A, usize) + 'static) -> Self {
        self.on_move = Some(Callback::new(apply));
        self
    }

    /// Runs `apply` on the app with the index of the row Space or
    /// Ctrl+click selected or deselected.
    #[must_use]
    pub fn on_toggle(mut self, apply: impl Fn(&mut A, usize) + 'static) -> Self {
        self.on_toggle = Some(Callback::new(apply));
        self
    }

    /// Runs the actions `keymap` binds in place of
    /// [`List::default_keymap`].
    #[must_use]
    pub fn keymap(mut self, keymap: Arc<Keymap<ListAction>>) -> Self {
        self.keymap = Some(keymap);
        self
    }

    /// Turns multi-select on or off.
    #[must_use]
    pub fn multi_select(mut self, on: bool) -> Self {
        self.multi_select = on;
        self
    }
}

impl<A: 'static, S: ListSource> Control<A> for ListControl<'_, A, S> {
    type Widget = List;

    fn create(&self, id: WidgetId) -> List {
        List::new(id).multi_select(self.multi_select)
    }

    fn sync(&self, widget: &mut List) {
        widget.set_keymap(self.keymap.clone());
        if widget.is_multi_select() != self.multi_select {
            widget.set_multi_select(self.multi_select);
        }
    }

    fn handle(
        &self,
        widget: &mut List,
        input: &Input,
        cx: &mut EventCx<'_>,
        calls: &mut Calls<A>,
    ) -> bool {
        let response = widget.lend(self.source).handle(input, cx);
        match response {
            ListResponse::Activated(index) => calls.report(self.on_activate.as_ref(), index),
            ListResponse::Moved => calls.report(self.on_move.as_ref(), widget.cursor()),
            ListResponse::Toggled(index) => calls.report(self.on_toggle.as_ref(), index),
            _ => {}
        }
        response != ListResponse::Ignored
    }

    fn draw(&self, widget: &mut List, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        widget.lend(self.source).draw(frame, area, theme);
    }

    fn measure(&self, _widget: &List, _width: u16, _theme: &Theme) -> usize {
        self.source.len()
    }

    fn set_focused(&self, widget: &mut List, focused: bool) {
        widget.lend(self.source).set_focused(focused);
    }
}

impl<'a, A: 'static, S: ListSource> From<ListControl<'a, A, S>> for Element<'a, A> {
    fn from(control: ListControl<'a, A, S>) -> Self {
        Element::control(control)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// A list over `source`, multi-select off.
pub fn list<A, S: ListSource>(source: &S) -> ListControl<'_, A, S> {
    ListControl {
        keymap: None,
        multi_select: false,
        on_activate: None,
        on_move: None,
        on_toggle: None,
        source,
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use crate::geometry::Size;
    use crate::text::Line;

    use super::*;
    use crate::testing::TreeWindow;
    use crate::view::App;

    struct Inbox {
        keymap: Option<Arc<Keymap<ListAction>>>,
        moved_to: Option<usize>,
        opened: Option<usize>,
        subjects: Subjects,
    }

    struct Subjects(Vec<&'static str>);

    impl ListSource for Subjects {
        fn len(&self) -> usize {
            self.0.len()
        }

        fn line(&self, index: usize, _theme: &Theme) -> Line {
            Line::raw(self.0[index])
        }
    }

    impl App for Inbox {
        fn view(&self) -> Element<'_, Self> {
            let control = list(&self.subjects)
                .on_move(|app: &mut Self, row| app.moved_to = Some(row))
                .on_activate(|app: &mut Self, row| app.opened = Some(row));
            match &self.keymap {
                Some(keymap) => control.keymap(Arc::clone(keymap)).into(),
                None => control.into(),
            }
        }
    }

    #[test]
    fn test_moving_and_activating_report_the_row_to_the_app() {
        let inbox = Inbox {
            keymap: None,
            moved_to: None,
            opened: None,
            subjects: Subjects(vec!["hello", "invoice", "lunch"]),
        };
        let mut window = TreeWindow::new(inbox, Size::new(20, 3));
        window.key("<tab>").key("<down>");
        assert_eq!(window.app().moved_to, Some(1));
        window.click_on("lunch").key("RET");
        assert_eq!(window.app().opened, Some(2));
    }

    #[test]
    fn test_a_keymap_given_to_the_control_rebinds_the_list() {
        let mut keymap = List::default_keymap();
        keymap.rebind_notation("j", ListAction::Down).unwrap();
        let inbox = Inbox {
            keymap: Some(Arc::new(keymap)),
            moved_to: None,
            opened: None,
            subjects: Subjects(vec!["hello", "invoice", "lunch"]),
        };
        let mut window = TreeWindow::new(inbox, Size::new(20, 3));
        window.key("<tab>").key("<down>");
        assert_eq!(window.app().moved_to, None, "Down is no longer bound");
        window.key("j");
        assert_eq!(window.app().moved_to, Some(1));
    }
}
