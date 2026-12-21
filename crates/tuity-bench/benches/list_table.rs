//! The cost of a frame of a [`List`] and a [`Table`] lent 100,000 rows:
//! only the rows on screen are asked for, so a frame at the top and one
//! at the last row should cost the same as a screenful would.

use std::hint::black_box;
use std::time::Instant;

use criterion::{Criterion, criterion_group, criterion_main};
use tuity::backend::{Screen, Surface};
use tuity::geometry::Size;
use tuity::style::{ColorDepth, Role, Theme};
use tuity::text::Line;
use tuity::ui::{FocusTree, Frame, Overlay, Widget, WidgetId};
use tuity::widgets::{Align, Column, ColumnWidth, List, ListSource, Table, TableSource};

// ========================================================================
// Constants
// ========================================================================

/// The screen the widgets are drawn on.
const SIZE: Size = Size::new(120, 40);

/// The rows each source has.
const ROWS: usize = 100_000;

/// The column of ids, in cells.
const ID_WIDTH: u16 = 8;

/// The column of sizes, as a percent of the table.
const SIZE_PERCENT: u8 = 20;

// ========================================================================
// Data Structures
// ========================================================================

/// A source of numbered rows, built on demand.
struct Rows;

// ========================================================================
// Rows Implementations
// ========================================================================

impl ListSource for Rows {
    fn len(&self) -> usize {
        ROWS
    }

    fn line(&self, index: usize, _theme: &Theme) -> Line {
        Line::raw(format!(
            "Row {index}: the list asks only for the rows on screen"
        ))
    }
}

impl TableSource for Rows {
    fn rows(&self) -> usize {
        ROWS
    }

    fn cell(&self, row: usize, col: usize, theme: &Theme) -> Line {
        match col {
            0 => Line::raw(row.to_string()),
            1 => Line::raw(format!("file-{row}.txt")),
            _ => Line::styled(format!("{} KiB", row % 4096), theme.style(Role::Dim)),
        }
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Draws `widget` as one whole frame into `screen` and presents it.
fn draw_frame(
    widget: &mut impl Widget,
    screen: &mut Screen<Vec<u8>>,
    focus: &mut FocusTree,
    overlay: &mut Overlay,
    theme: &Theme,
) {
    let buffer = screen.begin_frame(0);
    focus.begin_frame();
    let mut frame = Frame::new(buffer, overlay, focus, Instant::now());
    let area = frame.area();
    widget.draw(&mut frame, area, theme);
    frame.finish();
    focus.end_frame();
    screen.present().expect("an in-memory write");
    screen.writer_mut().clear();
}

/// The table's columns: id, name, and a right-aligned size.
fn columns() -> Vec<Column> {
    vec![
        Column::new("Id", ColumnWidth::Cells(ID_WIDTH)),
        Column::new("Name", ColumnWidth::Flex(1)),
        Column::new("Size", ColumnWidth::Percent(SIZE_PERCENT)).align(Align::Right),
    ]
}

fn list_table(criterion: &mut Criterion) {
    let mut group = criterion.benchmark_group("list_table");
    let theme = Theme::dark();
    let mut screen = Screen::new(Vec::new(), SIZE, ColorDepth::TrueColor);
    let mut focus = FocusTree::new();
    let mut overlay = Overlay::new();

    let mut list = List::new(WidgetId::new("list"));
    let mut table = Table::new(WidgetId::new("table"), columns());
    for (place, row) in [("top", 0), ("end", ROWS - 1)] {
        list.state_mut().set_count(ROWS);
        list.state_mut().set_cursor(row);
        group.bench_function(format!("list/{place}"), |bench| {
            bench.iter(|| {
                let mut lent = list.lend(black_box(&Rows));
                draw_frame(&mut lent, &mut screen, &mut focus, &mut overlay, &theme);
            });
        });
        table.state_mut().set_count(ROWS);
        table.state_mut().set_cursor(row);
        group.bench_function(format!("table/{place}"), |bench| {
            bench.iter(|| {
                let mut lent = table.lend(black_box(&Rows));
                draw_frame(&mut lent, &mut screen, &mut focus, &mut overlay, &theme);
            });
        });
    }
    group.finish();
}

criterion_group!(benches, list_table);
criterion_main!(benches);
