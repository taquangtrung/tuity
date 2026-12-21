//! [`tabs`]: a [`Tabs`] row selecting one of the app's tabs.

use crate::text::Line;

use super::forward_to_widget;
use crate::backend::Input;
use crate::ui::{EventCx, Widget, WidgetId};
use crate::view::{Callback, Calls, Control, Element};
use crate::widgets::{Tabs, TabsResponse};

// ========================================================================
// Data Structures
// ========================================================================

/// A tabs element; read-only until it has [`TabsControl::on_select`].
#[derive(Debug)]
pub struct TabsControl<'a, A> {
    /// What a selection runs, with the index selected.
    on_select: Option<Callback<A, usize>>,
    /// The index of the tab shown as selected.
    selected: usize,
    /// The titles, left to right.
    titles: &'a [&'a str],
}

// ========================================================================
// TabsControl Implementations
// ========================================================================

impl<A> TabsControl<'_, A> {
    /// Runs `apply` on the app with the index of the tab the user selected.
    #[must_use]
    pub fn on_select(mut self, apply: impl Fn(&mut A, usize) + 'static) -> Self {
        self.on_select = Some(Callback::new(apply));
        self
    }

    /// The titles, as the widget shows them.
    fn lines(&self) -> Vec<Line> {
        self.titles
            .iter()
            .map(|title| Line::raw((*title).to_owned()))
            .collect()
    }
}

impl<A: 'static> Control<A> for TabsControl<'_, A> {
    type Widget = Tabs;

    fn create(&self, id: WidgetId) -> Tabs {
        Tabs::new(id, self.lines())
    }

    fn sync(&self, widget: &mut Tabs) {
        widget.set_titles(self.lines());
        widget.set_selected(self.selected);
    }

    fn handle(
        &self,
        widget: &mut Tabs,
        input: &Input,
        cx: &mut EventCx<'_>,
        calls: &mut Calls<A>,
    ) -> bool {
        let response = widget.handle(input, cx);
        if let TabsResponse::Selected(index) = response {
            calls.report(self.on_select.as_ref(), index);
        }
        response != TabsResponse::Ignored
    }

    forward_to_widget!();
}

impl<'a, A: 'static> From<TabsControl<'a, A>> for Element<'a, A> {
    fn from(control: TabsControl<'a, A>) -> Self {
        Element::control(control)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Tabs titled `titles`, the one at `selected` shown as selected.
pub fn tabs<'a, A>(titles: &'a [&'a str], selected: usize) -> TabsControl<'a, A> {
    TabsControl {
        on_select: None,
        selected,
        titles,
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

    const TITLES: [&str; 3] = ["Files", "Search", "Settings"];

    #[derive(Default)]
    struct Panes {
        tab: usize,
    }

    impl App for Panes {
        fn view(&self) -> Element<'_, Self> {
            tabs(&TITLES, self.tab)
                .on_select(|app: &mut Self, tab| app.tab = tab)
                .into()
        }
    }

    #[test]
    fn test_arrows_and_ctrl_page_keys_move_the_selection_and_stop_at_the_ends() {
        let mut window = TreeWindow::new(Panes::default(), Size::new(40, 1));
        window.key("<tab>").key("<right>").key("<right>");
        assert_eq!(window.app().tab, 2);
        window.key("<right>");
        assert_eq!(window.app().tab, 2, "the last tab stays selected");
        window.key("C-<prior>");
        assert_eq!(window.app().tab, 1);
        window.key("<home>");
        assert_eq!(window.app().tab, 0);
        window.key("C-<next>").key("<end>");
        assert_eq!(window.app().tab, 2);
    }

    #[test]
    fn test_click_on_a_title_selects_it() {
        let mut window = TreeWindow::new(Panes::default(), Size::new(40, 1));
        window.click_on("Settings");
        assert_eq!(window.app().tab, 2);
        window.click_on("Search");
        assert_eq!(window.app().tab, 1);
    }

    #[test]
    fn test_narrow_row_scrolls_the_selected_tab_into_sight() {
        let mut window = TreeWindow::new(Panes { tab: 2 }, Size::new(14, 1));
        let row = &window.rows()[0];
        assert!(
            row.contains("Settings") && !row.contains("Files"),
            "{row:?}"
        );
        window.key("<tab>").key("<left>");
        let row = &window.rows()[0];
        assert!(row.contains("Search") && row.starts_with('‹'), "{row:?}");
    }
}
