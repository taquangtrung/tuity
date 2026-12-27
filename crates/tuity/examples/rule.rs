//! A [`Rule`] titled with the selected section over a [`Fill`] row per
//! section, the selected one banded to the right edge: Up and Down move,
//! `q` or `C-c` quits. Run with `cargo run --example rule`.

use tuity::backend::TerminalError;
use tuity::geometry::Rect;
use tuity::input::Input;
use tuity::key::{KeyCode, Mods};
use tuity::runtime::{RunOptions, run};
use tuity::style::{Role, Theme};
use tuity::text::Line;
use tuity::ui::{Application, EventCx, Frame, Widget, WidgetId};
use tuity::widgets::{Fill, Rule};

// ========================================================================
// Constants
// ========================================================================

/// The rule's id.
const RULE: WidgetId = WidgetId::new("rule");

/// The parent of each section row's id.
const SECTION_ROWS: WidgetId = WidgetId::new("sections");

/// The sections listed, top first.
const SECTIONS: [&str; 3] = ["Alpha", "Beta", "Gamma"];

/// The rows a rule or a fill takes.
const ROW_HEIGHT: u16 = 1;

// ========================================================================
// Data Structures
// ========================================================================

/// Lists the sections under a rule naming the selected one.
struct App {
    /// The index of the selected section.
    selected: usize,
}

// ========================================================================
// App Implementations
// ========================================================================

impl Application for App {
    type Message = ();

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
        let Input::Key(key) = input else {
            return;
        };
        match (key.code, key.mods) {
            (KeyCode::Char('q'), Mods::NONE) | (KeyCode::Char('c'), Mods::CTRL) => cx.quit(),
            (KeyCode::Up, Mods::NONE) => self.selected = self.selected.saturating_sub(1),
            (KeyCode::Down, Mods::NONE) => {
                self.selected = (self.selected + 1).min(SECTIONS.len() - 1);
            }
            _ => return,
        }
        cx.request_redraw();
    }

    fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}

    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        let (rule_row, rest) = frame.area().split_top(ROW_HEIGHT);
        Rule::new(RULE)
            .title(Line::raw(SECTIONS[self.selected]))
            .draw(frame, rule_row, theme);
        let rows = (rest.y..rest.bottom()).map(|y| Rect::new(rest.x, y, rest.width, ROW_HEIGHT));
        for (index, (name, row)) in SECTIONS.iter().zip(rows).enumerate() {
            let role = match index == self.selected {
                true => Role::Selection,
                false => Role::Text,
            };
            let line = Line::raw(*name);
            Fill::new(SECTION_ROWS.child(index), line, theme.style(role)).draw(frame, row, theme);
        }
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Runs the example until it quits.
fn main() -> Result<(), TerminalError> {
    run(RunOptions::default(), |_waker| App { selected: 0 })?;
    Ok(())
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use tuity::geometry::{Point, Size};
    use tuity::testing::TestWindow;

    use super::*;

    const SIZE: Size = Size::new(20, 4);
    const ALPHA_ROW: u16 = 1;
    const BETA_ROW: u16 = 2;

    #[test]
    fn test_down_retitles_the_rule_and_moves_the_band_to_the_right_edge() {
        let mut window = TestWindow::new(App { selected: 0 }, SIZE);
        window.key("<down>");
        assert_eq!(window.rows()[0], "── Beta ────────────");
        let band = Theme::dark().style(Role::Selection).bg;
        let right_edge = |row| window.cell(Point::new(SIZE.width - 1, row)).style.bg;
        assert_eq!(right_edge(BETA_ROW), band);
        assert_ne!(right_edge(ALPHA_ROW), band);
    }
}
