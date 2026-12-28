//! [`Table`]: rows and columns of the app's data, which the app lends it as
//! a [`TableSource`] for each call, under a header of column titles. Only
//! the rows on screen are asked for.
//!
//! Each [`Column`] has a title, a width (fixed cells, a percent of the
//! table, or a flexible share of what is left), and an alignment. A cell
//! wider than its column is cut at the column's edge, never through a wide
//! character. The rows move, scroll, activate, and with
//! [`Table::multi_select`] on toggle, as a [`List`]'s do, and answer with a
//! [`ListResponse`]. A click on the title of a [`Column::sortable`] column
//! asks the app to sort its rows; the table itself never orders them.

use std::borrow::Cow;
use std::sync::Arc;

use crate::geometry::{Portion, Rect, share};
use crate::key::Keymap;
use crate::model::ListState;
use crate::style::{Role, Theme};
use crate::text::Line;

use super::actions::ListAction;
use super::list::{List, ListResponse};
use super::text_field::left_press;
use crate::input::Input;
use crate::ui::{EventCx, Frame, Lent, Widget, WidgetId};

// ========================================================================
// Constants
// ========================================================================

/// The rows the header takes above the rows.
const HEADER_ROWS: u16 = 1;

/// Drawn after the title of the column the rows are sorted by.
const ASCENDING_MARK: &str = " ▲";
const DESCENDING_MARK: &str = " ▼";

/// The columns a sort mark takes.
const SORT_MARK_WIDTH: u16 = 2;

/// Drawn between two columns when separators are on.
const SEPARATOR: &str = "│";

/// The columns a separator takes.
const SEPARATOR_WIDTH: u16 = 1;

// ========================================================================
// Data Structures
// ========================================================================

/// Where a cell's text sits in its column.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum Align {
    /// Against the left edge.
    #[default]
    Left,
    /// Against the right edge, as numbers are; a cell too wide for its
    /// column is cut on the right as a left-aligned one is.
    Right,
}

/// How wide a column is.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum ColumnWidth {
    /// Exactly this many cells.
    Cells(u16),
    /// A share, by weight, of the room the other columns leave.
    Flex(u16),
    /// This percent of the table's width, separators left out.
    Percent(u8),
}

/// One column of a [`Table`]: its title, width, and alignment.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Column {
    /// Where its cells sit.
    align: Align,
    /// Whether a click on its title asks for the rows sorted by it.
    sortable: bool,
    /// The title the header shows.
    title: Cow<'static, str>,
    /// How wide it is.
    width: ColumnWidth,
}

/// Which way rows are sorted.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum SortOrder {
    /// The least first.
    #[default]
    Ascending,
    /// The greatest first.
    Descending,
}

/// The column a table's rows are sorted by, and which way.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct TableSort {
    /// The column's index.
    pub column: usize,
    /// Which way.
    pub order: SortOrder,
}

/// A virtualized table: a header and the source's rows, with a cursor on
/// one. Enter reports the row under the cursor.
#[derive(Clone, Debug)]
pub struct Table {
    /// The columns, left to right.
    columns: Vec<Column>,
    /// Where each column's title was last drawn.
    header: Vec<Rect>,
    /// The rows under the header: their cursor, scroll, and pointer area.
    rows: List,
    /// Whether a line is drawn between two columns.
    separators: bool,
    /// How the app sorted the rows, marked in the header.
    sort: Option<TableSort>,
}

// ========================================================================
// Traits
// ========================================================================

/// The cells a [`Table`] shows, by row and column.
pub trait TableSource {
    /// How many rows there are.
    fn rows(&self) -> usize;

    /// The line the cell at `row` and `col` shows, styled by `theme`.
    /// Asked for only the rows on screen, each frame, so it should be
    /// cheap.
    fn cell(&self, row: usize, col: usize, theme: &Theme) -> Line;
}

// ========================================================================
// Column Implementations
// ========================================================================

impl Column {
    /// A left-aligned column titled `title`, `width` wide.
    pub fn new(title: impl Into<Cow<'static, str>>, width: ColumnWidth) -> Self {
        Self {
            align: Align::Left,
            sortable: false,
            title: title.into(),
            width,
        }
    }

    /// This column with its cells aligned by `align`.
    #[must_use]
    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    /// This column asking for the rows sorted by it when its title is
    /// clicked, with [`ListResponse::SortRequested`].
    #[must_use]
    pub fn sortable(mut self) -> Self {
        self.sortable = true;
        self
    }
}

// ========================================================================
// TableSort Implementations
// ========================================================================

impl TableSort {
    /// What a click on the title of `column` asks for while the rows are
    /// sorted by `current`: the other way for the same column, else
    /// ascending.
    pub fn next(current: Option<Self>, column: usize) -> Self {
        let ascending = Self {
            column,
            order: SortOrder::Ascending,
        };
        let order = match current == Some(ascending) {
            true => SortOrder::Descending,
            false => SortOrder::Ascending,
        };
        Self { column, order }
    }
}

// ========================================================================
// SortOrder Implementations
// ========================================================================

impl SortOrder {
    /// What the header shows after the title of a column sorted this way.
    fn mark(self) -> &'static str {
        match self {
            Self::Ascending => ASCENDING_MARK,
            Self::Descending => DESCENDING_MARK,
        }
    }
}

// ========================================================================
// Table Implementations
// ========================================================================

impl Table {
    /// A table of `columns` with the cursor on its first row and no
    /// separators.
    pub fn new(id: WidgetId, columns: Vec<Column>) -> Self {
        Self {
            columns,
            header: Vec::new(),
            rows: List::new(id),
            separators: false,
            sort: None,
        }
    }

    /// This table lent `source`, the cells it shows, for one call.
    pub fn lend<'a, S: TableSource>(&'a mut self, source: &'a S) -> Lent<'a, Self, &'a S> {
        Lent::new(self, source)
    }

    /// This table's rows running the actions `keymap` binds instead of
    /// those of [`List::default_keymap`].
    #[must_use]
    pub fn keymap(mut self, keymap: Arc<Keymap<ListAction>>) -> Self {
        self.set_keymap(Some(keymap));
        self
    }

    /// Runs the actions `keymap` binds from now on, or those of
    /// [`List::default_keymap`] when `None`, as [`List::set_keymap`] does.
    pub fn set_keymap(&mut self, keymap: Option<Arc<Keymap<ListAction>>>) {
        self.rows.set_keymap(keymap);
    }

    /// This table with a line drawn between two columns, or not.
    #[must_use]
    pub fn separators(mut self, on: bool) -> Self {
        self.set_separators(on);
        self
    }

    /// Draws a line between two columns, or not.
    pub fn set_separators(&mut self, on: bool) {
        self.separators = on;
    }

    /// How the header says the rows are sorted.
    pub fn sort(&self) -> Option<TableSort> {
        self.sort
    }

    /// Marks the column the app sorted its rows by, or none. The cursor
    /// stays on its row number, so move it to follow what it was on.
    pub fn set_sort(&mut self, sort: Option<TableSort>) {
        self.sort = sort;
    }

    /// This table with multi-select turned on or off, as
    /// [`List::multi_select`].
    #[must_use]
    pub fn multi_select(mut self, on: bool) -> Self {
        self.set_multi_select(on);
        self
    }

    /// Turns multi-select on or off; turning it off deselects every row.
    pub fn set_multi_select(&mut self, on: bool) {
        self.rows.set_multi_select(on);
    }

    /// Whether rows can be selected as well as pointed at.
    pub fn is_multi_select(&self) -> bool {
        self.rows.is_multi_select()
    }

    /// The rows it needs over `source`: the header and a row per source
    /// row.
    pub fn rows(&self, source: &impl TableSource) -> usize {
        usize::from(HEADER_ROWS) + source.rows()
    }

    /// The columns, left to right.
    pub fn columns(&self) -> &[Column] {
        &self.columns
    }

    /// Replaces the columns.
    pub fn set_columns(&mut self, columns: Vec<Column>) {
        self.columns = columns;
    }

    /// The row the cursor is on; 0 in an empty table.
    pub fn cursor(&self) -> usize {
        self.rows.cursor()
    }

    /// The rows' cursor, selection, and scroll.
    pub fn state(&self) -> &ListState {
        self.rows.state()
    }

    /// The rows' cursor, selection, and scroll, for the app to move.
    pub fn state_mut(&mut self) -> &mut ListState {
        self.rows.state_mut()
    }

    /// Draws the header and the rows of `source` that fit into `area`.
    fn draw_with<S: TableSource>(
        &mut self,
        source: &S,
        frame: &mut Frame<'_>,
        area: Rect,
        theme: &Theme,
    ) {
        frame.focus().register(self.rows.id, area);
        let (header, body) = area.split_top(HEADER_ROWS);
        let spans = self.spans(area);
        let title = theme.style(Role::Title);
        frame.fill(header, title);
        self.header = spans
            .iter()
            .map(|span| on_row(*span, header.y).intersection(header))
            .collect();
        for (index, (column, span)) in self.columns.iter().zip(&self.header).enumerate() {
            let line = Line::styled(column.title.clone(), title);
            match self.sort.filter(|sort| sort.column == index) {
                Some(sort) => {
                    let mark = Line::styled(sort.order.mark(), title);
                    draw_sorted_title(frame, *span, &line, &mark, column.align);
                }
                None => draw_cell(frame, *span, &line, column.align),
            }
        }
        if self.separators {
            draw_separators(frame, header, &spans, theme);
        }
        let (columns, separators) = (&self.columns, self.separators);
        self.rows
            .draw_rows(source.rows(), frame, body, theme, |frame, row_area, row| {
                for (col, (column, span)) in columns.iter().zip(&spans).enumerate() {
                    let line = source.cell(row, col, theme);
                    draw_cell(frame, on_row(*span, row_area.y), &line, column.align);
                }
                if separators {
                    draw_separators(frame, row_area, &spans, theme);
                }
            });
    }

    /// The order a press of `button` on a sortable column's title asks for.
    fn sort_requested(&self, input: &Input) -> Option<TableSort> {
        let Input::PointerButton(button) = input else {
            return None;
        };
        let column = self
            .header
            .iter()
            .position(|span| left_press(button, *span).is_some())?;
        let sortable = self.columns.get(column)?.sortable;
        sortable.then(|| TableSort::next(self.sort, column))
    }

    /// Each column's cells on the top row of `area`, left to right.
    fn spans(&self, area: Rect) -> Vec<Rect> {
        let gap = match self.separators {
            true => SEPARATOR_WIDTH,
            false => 0,
        };
        let widths = column_widths(&self.columns, area.width, gap);
        let mut x = area.x;
        widths
            .into_iter()
            .map(|width| {
                let span = Rect::new(x, area.y, width, 1);
                x = x.saturating_add(width).saturating_add(gap);
                span
            })
            .collect()
    }
}

impl<S: TableSource> Widget for Lent<'_, Table, &S> {
    type Response = ListResponse;
    type Output = ();

    fn id(&self) -> WidgetId {
        self.widget.rows.id
    }

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) -> ListResponse {
        match self.widget.sort_requested(input) {
            Some(sort) => {
                cx.request_redraw();
                ListResponse::SortRequested(sort)
            }
            None => self.widget.rows.handle_rows(self.model.rows(), input, cx),
        }
    }

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        self.widget.draw_with(self.model, frame, area, theme);
    }

    fn measure(&self, _width: u16, _theme: &Theme) -> usize {
        self.widget.rows(self.model)
    }

    fn set_focused(&mut self, focused: bool) {
        self.widget.rows.set_focused(focused);
    }

    fn is_focused(&self) -> bool {
        self.widget.rows.focused
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The widths of `columns` in a table `width` cells wide with `gap` cells
/// between two columns: fixed and percent columns take their size, the
/// flexible ones share what is left by weight (the remainder one cell each
/// to the first of them), and columns past the right edge are cut to what
/// is left of it, down to nothing.
fn column_widths(columns: &[Column], width: u16, gap: u16) -> Vec<u16> {
    let gaps =
        gap.saturating_mul(u16::try_from(columns.len().saturating_sub(1)).unwrap_or(u16::MAX));
    let room = width.saturating_sub(gaps);
    let portions: Vec<Portion> = columns
        .iter()
        .map(|column| match column.width {
            ColumnWidth::Cells(cells) => Portion::Cells(cells),
            ColumnWidth::Flex(weight) => Portion::Flex(weight),
            ColumnWidth::Percent(percent) => Portion::Percent(percent),
        })
        .collect();
    let mut widths = share(room, 0, &portions);
    let mut left = room;
    for width in &mut widths {
        *width = (*width).min(left);
        left -= *width;
    }
    widths
}

/// The one-row `span` moved to row `y`.
fn on_row(span: Rect, y: u16) -> Rect {
    Rect::new(span.x, y, span.width, 1)
}

/// Draws `line` into the one-row `span` aligned by `align`, cut at the
/// span's right edge before any character that would cross it.
fn draw_cell(frame: &mut Frame<'_>, span: Rect, line: &Line, align: Align) {
    let width = u16::try_from(line.width()).unwrap_or(u16::MAX);
    let x = match align {
        Align::Right if width < span.width => span.right() - width,
        Align::Left | Align::Right => span.x,
    };
    frame.draw_line(Rect::new(x, span.y, span.right() - x, 1), line);
}

/// Draws `title` and the sort `mark` after it into the one-row `span`, the
/// title cut so the mark always shows.
fn draw_sorted_title(frame: &mut Frame<'_>, span: Rect, title: &Line, mark: &Line, align: Align) {
    let room = span.width.saturating_sub(SORT_MARK_WIDTH);
    let title_width = u16::try_from(title.width()).unwrap_or(u16::MAX).min(room);
    let used = match align {
        Align::Left => title_width,
        Align::Right => room,
    };
    draw_cell(frame, Rect::new(span.x, span.y, room, 1), title, align);
    let mark_area = Rect::new(span.x + used, span.y, span.width - used, 1);
    frame.draw_line(mark_area, mark);
}

/// Draws a separator after every column but the last along `row`.
fn draw_separators(frame: &mut Frame<'_>, row: Rect, spans: &[Rect], theme: &Theme) {
    let style = theme.style(Role::Border);
    for span in spans.iter().take(spans.len().saturating_sub(1)) {
        let at = Rect::new(span.right(), row.y, SEPARATOR_WIDTH, 1).intersection(row);
        frame.draw_str(at, SEPARATOR, style);
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use crate::geometry::{Point, Size};

    use super::*;
    use crate::testing::{TestWindow, draw_widget};
    use crate::ui::{Application, Response};

    /// The screen: a header and four rows, far fewer than `ROWS`.
    const SCREEN: Size = Size::new(20, 5);

    /// The rows the source has.
    const ROWS: usize = 100;

    /// Rows of a name and a number, counting the cells asked for.
    struct Numbers {
        asked: Cell<usize>,
        count: usize,
    }

    impl TableSource for Numbers {
        fn rows(&self) -> usize {
            self.count
        }

        fn cell(&self, row: usize, col: usize, _theme: &Theme) -> Line {
            self.asked.set(self.asked.get() + 1);
            match col {
                0 => Line::raw(format!("Row {row}")),
                _ => Line::raw(row.to_string()),
            }
        }
    }

    /// Cells of fixed text.
    struct Fixed(Vec<Vec<&'static str>>);

    impl TableSource for Fixed {
        fn rows(&self) -> usize {
            self.0.len()
        }

        fn cell(&self, row: usize, col: usize, _theme: &Theme) -> Line {
            Line::raw(self.0[row][col])
        }
    }

    /// An app showing one table over the whole screen, recording what it
    /// reported last.
    struct TableApp {
        response: Option<ListResponse>,
        rows: Numbers,
        table: Table,
    }

    impl Application for TableApp {
        type Message = ();

        fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
            let response = self.table.lend(&self.rows).handle(input, cx);
            if !response.is_ignored() {
                self.response = Some(response);
            }
            cx.request_redraw();
        }

        fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}

        fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
            let area = frame.area();
            self.table.lend(&self.rows).draw(frame, area, theme);
        }
    }

    /// A name column and a right-aligned number column, six cells wide.
    fn columns() -> Vec<Column> {
        vec![
            Column::new("Name", ColumnWidth::Flex(1)),
            Column::new("N", ColumnWidth::Cells(6)).align(Align::Right),
        ]
    }

    /// A window showing a table of `ROWS` rows.
    fn window() -> TestWindow<TableApp> {
        let app = TableApp {
            response: None,
            rows: Numbers {
                asked: Cell::new(0),
                count: ROWS,
            },
            table: Table::new(WidgetId::new("table"), columns()),
        };
        TestWindow::new(app, SCREEN)
    }

    #[test]
    fn test_a_click_on_a_sortable_title_asks_for_its_order_and_again_for_the_other() {
        let mut window = window();
        let columns = columns().into_iter().map(Column::sortable).collect();
        window.app_mut().table.set_columns(columns);
        window.click(Point::new(19, 0));
        let ascending = TableSort {
            column: 1,
            order: SortOrder::Ascending,
        };
        let asked = Some(ListResponse::SortRequested(ascending));
        assert_eq!(window.app().response, asked);
        window.app_mut().table.set_sort(Some(ascending));
        window.click(Point::new(19, 0));
        let descending = TableSort {
            order: SortOrder::Descending,
            ..ascending
        };
        let asked = Some(ListResponse::SortRequested(descending));
        assert_eq!(window.app().response, asked);
        assert_eq!(window.rows()[0], format!("{:<17}N ▲", "Name"));
    }

    #[test]
    fn test_the_sort_mark_shows_in_a_column_too_narrow_for_its_title() {
        let columns = vec![
            Column::new("Moons", ColumnWidth::Cells(5)),
            Column::new("X", ColumnWidth::Flex(1)),
        ];
        let mut table = Table::new(WidgetId::new("table"), columns);
        table.set_sort(Some(TableSort {
            column: 0,
            order: SortOrder::Descending,
        }));
        let shown = rows_of(&mut table, &Fixed(Vec::new()), Size::new(8, 1));
        assert_eq!(shown, ["Moo ▼X"]);
    }

    /// The rows `table` lent `source` draws on a screen of `size`, trailing
    /// blanks dropped.
    fn rows_of(table: &mut Table, source: &Fixed, size: Size) -> Vec<String> {
        let buffer = draw_widget(&mut table.lend(source), size, &Theme::default());
        (0..size.height)
            .map(|y| buffer.row_text(y).trim_end().to_owned())
            .collect()
    }

    #[test]
    fn test_fixed_and_percent_columns_take_their_size_and_flex_ones_share_the_rest() {
        let columns = [
            Column::new("a", ColumnWidth::Cells(4)),
            Column::new("b", ColumnWidth::Percent(50)),
            Column::new("c", ColumnWidth::Flex(1)),
            Column::new("d", ColumnWidth::Flex(2)),
        ];
        assert_eq!(column_widths(&columns, 20, 0), [4, 10, 2, 4]);
        assert_eq!(
            column_widths(&columns, 21, 0),
            [4, 10, 3, 4],
            "the remainder goes to the first flex column"
        );
        assert_eq!(
            column_widths(&columns, 23, 1),
            [4, 10, 2, 4],
            "the separators come off first"
        );
    }

    #[test]
    fn test_columns_past_the_right_edge_are_cut_to_what_is_left() {
        let columns = [
            Column::new("a", ColumnWidth::Cells(8)),
            Column::new("b", ColumnWidth::Cells(8)),
            Column::new("c", ColumnWidth::Flex(1)),
        ];
        assert_eq!(column_widths(&columns, 10, 0), [8, 2, 0]);
    }

    #[test]
    fn test_an_overflowing_cell_is_cut_before_a_wide_character() {
        let columns = vec![
            Column::new("Name", ColumnWidth::Cells(4)),
            Column::new("X", ColumnWidth::Flex(1)),
        ];
        let mut table = Table::new(WidgetId::new("table"), columns).separators(true);
        let source = Fixed(vec![vec!["a中文x", "b"]]);
        let shown = rows_of(&mut table, &source, Size::new(8, 2));
        assert_eq!(shown, ["Name│X", "a中 │b"]);
    }

    #[test]
    fn test_the_header_is_drawn_in_the_title_style_and_cells_align() {
        let mut window = window();
        assert_eq!(window.rows()[0], format!("{:<19}N", "Name"));
        assert_eq!(window.rows()[1], format!("{:<14}{:>6}", "Row 0", 0));
        let title = Theme::default().style(Role::Title);
        assert_eq!(window.cell(Point::new(0, 0)).style, title);
        window.key("<end>");
        assert_eq!(window.rows()[4], format!("{:<14}{:>6}", "Row 99", 99));
    }

    #[test]
    fn test_only_the_rows_on_screen_are_asked_for() {
        let window = window();
        let asked = window.app().rows.asked.get();
        assert_eq!(asked % 8, 0, "two cells for each of four rows per frame");
        assert!(asked < ROWS, "{asked} cells asked for");
    }

    #[test]
    fn test_moving_past_the_bottom_scrolls_the_cursor_into_view() {
        let mut window = window();
        window.key("<down> <down> <down> <down> <down>");
        let cursor = window.find("Row 5").expect("the cursor row is drawn");
        let selection = Theme::default().style(Role::Selection);
        assert_eq!(window.cell(cursor).style, selection);
        assert_eq!(
            window.rows()[0],
            format!("{:<19}N", "Name"),
            "the header stays"
        );
    }

    #[test]
    fn test_a_click_under_the_header_puts_the_cursor_on_that_row() {
        let mut window = window();
        window.wheel(Point::new(0, 2), 10);
        assert_eq!(window.rows()[1], format!("{:<14}{:>6}", "Row 10", 10));
        window.click(Point::new(0, 3));
        assert_eq!(window.app().table.cursor(), 12);
        window.click(Point::new(0, 0));
        assert_eq!(window.app().table.cursor(), 12, "the header is not a row");
    }

    #[test]
    fn test_a_double_click_on_the_last_row_activates_that_row() {
        let mut window = window();
        window.click(Point::new(0, 4)).click(Point::new(0, 4));
        assert_eq!(window.app().response, Some(ListResponse::Activated(3)));
        assert_eq!(window.rows()[1], format!("{:<14}{:>6}", "Row 0", 0));
    }

    #[test]
    fn test_enter_activates_the_row_under_the_cursor() {
        let mut window = window();
        window.key("<down> RET");
        assert_eq!(window.app().response, Some(ListResponse::Activated(1)));
    }

    #[test]
    fn test_space_toggles_a_row_only_with_multi_select() {
        let mut window = window();
        window.key("SPC");
        assert_eq!(window.app().table.state().selected().count(), 0);
        window.app_mut().table.set_multi_select(true);
        window.key("<down> SPC");
        assert_eq!(window.app().response, Some(ListResponse::Toggled(1)));
        let selected: Vec<_> = window.app().table.state().selected().collect();
        assert_eq!(selected, [1]);
        window.app_mut().table.set_multi_select(false);
        assert_eq!(window.app().table.state().selected().count(), 0);
    }
}
