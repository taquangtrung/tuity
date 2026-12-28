//! A [`Table`] lent planets as a [`TableSource`], with a fixed, a flexible,
//! and a right-aligned percent column: Up and Down move, PageUp and
//! PageDown page, Enter or a double click picks, the wheel scrolls, a click
//! on a title sorts, and Escape or `C-c` quits.
//! Run with `cargo run --example table`.

use tuity::backend::TerminalError;
use tuity::input::Input;
use tuity::key::{Key, KeyCode, Mods};
use tuity::runtime::{RunOptions, run};
use tuity::style::{Role, Theme};
use tuity::text::Line;
use tuity::ui::{Application, EventCx, Frame, Widget, WidgetId};
use tuity::widgets::{
    Align, Column, ColumnWidth, ListResponse, SortOrder, Table, TableSort, TableSource,
};

// ========================================================================
// Constants
// ========================================================================

/// The table's id.
const TABLE: WidgetId = WidgetId::new("table");

/// Each planet's name, kind, and moons.
const PLANETS: [(&str, &str, u16); 8] = [
    ("Mercury", "terrestrial", 0),
    ("Venus", "terrestrial", 0),
    ("Earth", "terrestrial", 1),
    ("Mars", "terrestrial", 2),
    ("Jupiter", "gas giant", 95),
    ("Saturn", "gas giant", 146),
    ("Uranus", "ice giant", 28),
    ("Neptune", "ice giant", 16),
];

/// The column of names, in cells.
const NAME_WIDTH: u16 = 10;

/// The column of moon counts, as a percent of the table.
const MOONS_PERCENT: u8 = 25;

/// The rows the planet picked is shown in, under the table.
const PICK_ROWS: u16 = 1;

// ========================================================================
// Data Structures
// ========================================================================

/// The table, the only widget, so it takes every input, and its pick.
struct App {
    /// The planet Enter last picked.
    pick: Option<&'static str>,
    /// The planets, in the order shown.
    planets: Planets,
    /// The table.
    table: Table,
}

/// The planets, lent to the table for each call.
struct Planets(Vec<(&'static str, &'static str, u16)>);

// ========================================================================
// App Implementations
// ========================================================================

impl App {
    /// The planets from the sun outward, none picked.
    fn new() -> Self {
        Self {
            pick: None,
            planets: Planets(PLANETS.to_vec()),
            table: new_table(),
        }
    }
}

impl Application for App {
    type Message = ();

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
        match self.table.lend(&self.planets).handle(input, cx) {
            ListResponse::Activated(row) => self.pick = Some(self.planets.0[row].0),
            ListResponse::SortRequested(sort) => {
                self.planets.sort(sort);
                self.table.set_sort(Some(sort));
            }
            _ => {}
        }
        let escape = Input::Key(Key::new(KeyCode::Escape, Mods::NONE));
        let ctrl_c = Input::Key(Key::new(KeyCode::Char('c'), Mods::CTRL));
        if *input == escape || *input == ctrl_c {
            cx.quit();
        }
        cx.request_redraw();
    }

    fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}

    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        let (rows, pick) = frame.area().split_bottom(PICK_ROWS);
        let mut table = self.table.lend(&self.planets);
        table.set_focused(true);
        table.draw(frame, rows, theme);
        let text = self.pick.map(|planet| format!("picked {planet}"));
        frame.draw_str(pick, &text.unwrap_or_default(), theme.style(Role::Accent));
    }
}

// ========================================================================
// Planets Implementations
// ========================================================================

impl Planets {
    /// Puts the planets in the order `sort` asks for.
    fn sort(&mut self, sort: TableSort) {
        match sort.column {
            0 => self.0.sort_by_key(|planet| planet.0),
            1 => self.0.sort_by_key(|planet| planet.1),
            _ => self.0.sort_by_key(|planet| planet.2),
        }
        if sort.order == SortOrder::Descending {
            self.0.reverse();
        }
    }
}

impl TableSource for Planets {
    fn rows(&self) -> usize {
        self.0.len()
    }

    fn cell(&self, row: usize, col: usize, theme: &Theme) -> Line {
        let (name, kind, moons) = self.0[row];
        match col {
            0 => Line::raw(name),
            1 => Line::styled(kind, theme.style(Role::Dim)),
            _ => Line::raw(moons.to_string()),
        }
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The table's columns: name, kind, and moons.
fn new_table() -> Table {
    let columns = vec![
        Column::new("Planet", ColumnWidth::Cells(NAME_WIDTH)).sortable(),
        Column::new("Kind", ColumnWidth::Flex(1)).sortable(),
        Column::new("Moons", ColumnWidth::Percent(MOONS_PERCENT))
            .align(Align::Right)
            .sortable(),
    ];
    Table::new(TABLE, columns).separators(true)
}

/// Runs the example until it quits.
fn main() -> Result<(), TerminalError> {
    run(RunOptions::default(), |_waker| App::new())?;
    Ok(())
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use tuity::geometry::Size;
    use tuity::testing::TestWindow;

    use super::*;

    const SIZE: Size = Size::new(40, 10);

    #[test]
    fn test_the_header_shows_and_enter_picks_the_row_under_the_cursor() {
        let mut window = TestWindow::new(App::new(), SIZE);
        assert!(window.rows()[0].starts_with("Planet    │Kind"));
        window.key("<down> <down> <cr>");
        assert_eq!(window.rows()[9], "picked Earth");
    }

    #[test]
    fn test_two_clicks_on_moons_put_the_most_first_and_enter_picks_from_that_order() {
        let mut window = TestWindow::new(App::new(), SIZE);
        let moons = window.find("Moons").expect("the title is drawn");
        window.click(moons).click(moons);
        assert!(window.rows()[0].ends_with("Moons ▼"));
        assert!(window.rows()[1].starts_with("Saturn"));
        window.key("<cr>");
        assert_eq!(window.rows()[9], "picked Saturn");
    }
}
