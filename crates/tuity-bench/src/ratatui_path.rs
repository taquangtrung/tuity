//! The ratatui render path: a `Paragraph` per item, wrapped by ratatui and
//! drawn through its own terminal, which writes only the changed cells.

use ratatui::backend::CrosstermBackend;
#[cfg(test)]
use ratatui::buffer::Cell;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Wrap};
use ratatui::{CompletedFrame, Frame, Terminal, TerminalOptions, Viewport};
use tuity::geometry::Size;
#[cfg(test)]
use tuity::text::width::width;

use super::{Fixture, Item, RenderPath, RowKind, item_rows};

// ========================================================================
// Data Structures
// ========================================================================

/// The ratatui path: an app that keeps nothing between frames but the
/// terminal's last screen.
#[derive(Debug)]
pub struct RatatuiPath {
    /// The items measured each frame.
    measured: Measured,
    /// The terminal drawn into.
    terminal: Terminal<CrosstermBackend<Vec<u8>>>,
}

/// Which items a frame builds and wraps to find those in view.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Measured {
    /// All of them, as an app that shows a scroll position does.
    All,
    /// Those from the bottom up to the top of the view, as an app that
    /// only follows the newest rows can.
    InView,
}

// ========================================================================
// RatatuiPath Implementations
// ========================================================================

impl RatatuiPath {
    /// A ratatui path drawing into an in-memory terminal of `size`.
    pub fn new(size: Size, measured: Measured) -> Self {
        let options = TerminalOptions {
            viewport: Viewport::Fixed(screen_area(size)),
        };
        let backend = CrosstermBackend::new(Vec::new());
        let terminal = Terminal::with_options(backend, options).expect("a fixed viewport");
        Self { measured, terminal }
    }

    /// Draws a frame and returns what the terminal shows.
    fn draw(&mut self, fixture: &Fixture, size: Size, scroll: usize) -> CompletedFrame<'_> {
        let area = screen_area(size);
        if self.terminal.get_frame().area() != area {
            self.terminal.resize(area).expect("an in-memory write");
        }
        let measured = self.measured;
        self.terminal
            .draw(|frame| draw_items(frame, fixture, measured, scroll))
            .expect("an in-memory write")
    }

    /// Draws a frame and returns its rows, without the blanks at their ends.
    #[cfg(test)]
    pub(crate) fn draw_rows(
        &mut self,
        fixture: &Fixture,
        size: Size,
        scroll: usize,
    ) -> Vec<String> {
        let shown = self.draw(fixture, size, scroll);
        let row_text = |cells: &[Cell]| {
            let mut text = String::new();
            let mut column = 0;
            while let Some(cell) = cells.get(column) {
                text.push_str(cell.symbol());
                // A wide character leaves a blank cell after it.
                column += width(cell.symbol()).max(1);
            }
            text.trim_end().to_owned()
        };
        shown
            .buffer
            .content
            .chunks(usize::from(size.width))
            .map(row_text)
            .collect()
    }
}

impl RenderPath for RatatuiPath {
    fn frame(&mut self, fixture: &Fixture, size: Size, scroll: usize) {
        self.draw(fixture, size, scroll);
        self.terminal.backend_mut().writer_mut().clear();
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The whole of a terminal of `size`.
fn screen_area(size: Size) -> Rect {
    Rect::new(0, 0, size.width, size.height)
}

/// Draws the rows of `fixture` that end `scroll` rows above the bottom, or
/// the top rows when the transcript is shorter.
fn draw_items(frame: &mut Frame<'_>, fixture: &Fixture, measured: Measured, scroll: usize) {
    let area = frame.area();
    let wanted = usize::from(area.height) + scroll;
    let mut total = 0;
    let mut blocks = Vec::new();
    for item in fixture.items.iter().rev() {
        if measured == Measured::InView && total >= wanted {
            break;
        }
        let paragraph = item_paragraph(item);
        let rows = paragraph.line_count(area.width);
        total += rows;
        blocks.push((paragraph, rows));
    }
    let mut hidden = total.saturating_sub(wanted);
    let mut y = 0;
    for (paragraph, rows) in blocks.into_iter().rev() {
        if y == area.height {
            break;
        }
        if hidden >= rows {
            hidden -= rows;
            continue;
        }
        let left = area.height - y;
        let shown = u16::try_from(rows - hidden).map_or(left, |rows| rows.min(left));
        let skipped = u16::try_from(hidden).expect("an item of few rows");
        frame.render_widget(
            paragraph.scroll((skipped, 0)),
            Rect::new(0, y, area.width, shown),
        );
        hidden = 0;
        y += shown;
    }
}

/// The paragraph of `item`, borrowing its text, with a blank line after it.
fn item_paragraph(item: &Item) -> Paragraph<'_> {
    let mut lines: Vec<Line<'_>> = item_rows(item)
        .map(|(kind, text)| Line::styled(text, ratatui_style(kind)))
        .collect();
    lines.push(Line::default());
    Paragraph::new(lines).wrap(Wrap { trim: false })
}

/// The ratatui style of a row of `kind`.
fn ratatui_style(kind: RowKind) -> Style {
    match kind {
        RowKind::Added => Style::new().fg(Color::Indexed(2)),
        RowKind::Code => Style::new().fg(Color::Indexed(6)).bg(Color::Indexed(236)),
        RowKind::Dim => Style::new().add_modifier(Modifier::DIM),
        RowKind::Plain => Style::new(),
        RowKind::Prompt => Style::new()
            .fg(Color::Indexed(4))
            .add_modifier(Modifier::BOLD),
        RowKind::Removed => Style::new().fg(Color::Indexed(1)),
    }
}
