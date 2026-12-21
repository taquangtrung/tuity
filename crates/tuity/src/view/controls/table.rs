//! [`table`]: a [`Table`] lent the app's cells for each call.

use std::sync::Arc;

use crate::geometry::Rect;
use crate::key::Keymap;
use crate::style::Theme;

use crate::backend::Input;
use crate::ui::{EventCx, Frame, Widget, WidgetId};
use crate::view::{Callback, Calls, Control, Element};
use crate::widgets::{Column, ListAction, ListResponse, Table, TableSource};

// ========================================================================
// Data Structures
// ========================================================================

/// A table element over the app's cells.
#[derive(Debug)]
pub struct TableControl<'a, A, S> {
    /// The columns, left to right.
    columns: &'a [Column],
    /// The app's keymap, or `None` for the table's own.
    keymap: Option<Arc<Keymap<ListAction>>>,
    /// Whether rows can be selected as well as pointed at.
    multi_select: bool,
    /// What activating a row runs, with the row's index.
    on_activate: Option<Callback<A, usize>>,
    /// What moving the cursor runs, with the row it is on.
    on_move: Option<Callback<A, usize>>,
    /// What toggling a row's selection runs, with the row's index.
    on_toggle: Option<Callback<A, usize>>,
    /// Whether a line is drawn between two columns.
    separators: bool,
    /// The app's cells.
    source: &'a S,
}

// ========================================================================
// TableControl Implementations
// ========================================================================

impl<A, S> TableControl<'_, A, S> {
    /// Runs `apply` on the app with the index of the row Enter or a double
    /// click activated.
    #[must_use]
    pub fn on_activate(mut self, apply: impl Fn(&mut A, usize) + 'static) -> Self {
        self.on_activate = Some(Callback::new(apply));
        self
    }

    /// Runs `apply` on the app with the row the cursor is on after it
    /// moves or the table scrolls.
    #[must_use]
    pub fn on_move(mut self, apply: impl Fn(&mut A, usize) + 'static) -> Self {
        self.on_move = Some(Callback::new(apply));
        self
    }

    /// Runs `apply` on the app with the index of the row Space or Ctrl+click
    /// toggled, with [`TableControl::multi_select`] on.
    #[must_use]
    pub fn on_toggle(mut self, apply: impl Fn(&mut A, usize) + 'static) -> Self {
        self.on_toggle = Some(Callback::new(apply));
        self
    }

    /// Runs the actions `keymap` binds in place of
    /// [`List::default_keymap`](crate::widgets::List::default_keymap).
    #[must_use]
    pub fn keymap(mut self, keymap: Arc<Keymap<ListAction>>) -> Self {
        self.keymap = Some(keymap);
        self
    }

    /// Lets rows be selected as well as pointed at, or not.
    #[must_use]
    pub fn multi_select(mut self, on: bool) -> Self {
        self.multi_select = on;
        self
    }

    /// Draws a line between two columns, or not.
    #[must_use]
    pub fn separators(mut self, on: bool) -> Self {
        self.separators = on;
        self
    }
}

impl<A: 'static, S: TableSource> Control<A> for TableControl<'_, A, S> {
    type Widget = Table;

    fn create(&self, id: WidgetId) -> Table {
        Table::new(id, self.columns.to_vec())
            .separators(self.separators)
            .multi_select(self.multi_select)
    }

    fn sync(&self, widget: &mut Table) {
        if widget.columns() != self.columns {
            widget.set_columns(self.columns.to_vec());
        }
        widget.set_separators(self.separators);
        widget.set_keymap(self.keymap.clone());
        if widget.is_multi_select() != self.multi_select {
            widget.set_multi_select(self.multi_select);
        }
    }

    fn handle(
        &self,
        widget: &mut Table,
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

    fn draw(&self, widget: &mut Table, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        widget.lend(self.source).draw(frame, area, theme);
    }

    fn measure(&self, widget: &Table, _width: u16, _theme: &Theme) -> usize {
        widget.rows(self.source)
    }

    fn set_focused(&self, widget: &mut Table, focused: bool) {
        widget.lend(self.source).set_focused(focused);
    }
}

impl<'a, A: 'static, S: TableSource> From<TableControl<'a, A, S>> for Element<'a, A> {
    fn from(control: TableControl<'a, A, S>) -> Self {
        Element::control(control)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// A table of `columns` over `source`, without separators or
/// multi-select.
pub fn table<'a, A, S: TableSource>(
    source: &'a S,
    columns: &'a [Column],
) -> TableControl<'a, A, S> {
    TableControl {
        columns,
        keymap: None,
        multi_select: false,
        on_activate: None,
        on_move: None,
        on_toggle: None,
        separators: false,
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
    use crate::widgets::ColumnWidth;

    use super::*;
    use crate::testing::TreeWindow;
    use crate::view::App;

    struct Files {
        columns: Vec<Column>,
        names: Names,
        opened: Option<usize>,
        toggled: Vec<usize>,
    }

    struct Names(Vec<&'static str>);

    impl TableSource for Names {
        fn rows(&self) -> usize {
            self.0.len()
        }

        fn cell(&self, row: usize, _col: usize, _theme: &Theme) -> Line {
            Line::raw(self.0[row])
        }
    }

    impl App for Files {
        fn view(&self) -> Element<'_, Self> {
            table(&self.names, &self.columns)
                .on_activate(|app: &mut Self, row| app.opened = Some(row))
                .multi_select(true)
                .on_toggle(|app: &mut Self, row| app.toggled.push(row))
                .into()
        }
    }

    fn files() -> Files {
        Files {
            columns: vec![Column::new("File", ColumnWidth::Flex(1))],
            names: Names(vec!["main.rs", "lib.rs", "store.rs"]),
            opened: None,
            toggled: Vec::new(),
        }
    }

    #[test]
    fn test_activating_a_row_reports_its_index_to_the_app() {
        let mut window = TreeWindow::new(files(), Size::new(20, 4));
        assert_eq!(window.rows()[0], "File");
        window.click_on("store.rs").key("RET");
        assert_eq!(window.app().opened, Some(2));
    }

    #[test]
    fn test_toggling_rows_reports_each_index_to_the_app() {
        let mut window = TreeWindow::new(files(), Size::new(20, 4));
        window.key("<tab>").key("SPC").key("<down>").key("SPC");
        assert_eq!(window.app().toggled, [0, 1]);
    }
}
