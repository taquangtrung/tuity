//! A long form inside a [`scroll`] container on the view tier: twenty
//! labelled fields, more than fit on screen. Tab moves through them and
//! scrolls each one into view as it takes the keyboard; the wheel, PageUp,
//! PageDown, and Ctrl+Home or Ctrl+End scroll too. Escape quits.
//! Run with `cargo run --example scroll`.

use tuity::backend::TerminalError;
use tuity::key::{Key, KeyCode};
use tuity::runtime::RunOptions;
use tuity::text::Line;
use tuity::ui::EventCx;
use tuity::view::controls::text_field;
use tuity::view::layout::Extent;
use tuity::view::{App, Element, column, row, run_app, scroll, text};

// ========================================================================
// Constants
// ========================================================================

/// The fields of the form.
const FIELDS: usize = 20;

/// The columns of the label before each field.
const LABEL_WIDTH: u16 = 10;

// ========================================================================
// Data Structures
// ========================================================================

/// The text of each field.
struct Survey {
    /// The text in each field, by index.
    answers: Vec<String>,
    /// Whether Escape was pressed.
    quit: bool,
}

// ========================================================================
// Survey Implementations
// ========================================================================

impl Survey {
    /// The survey with every field empty.
    fn new() -> Self {
        Self {
            answers: vec![String::new(); FIELDS],
            quit: false,
        }
    }
}

impl App for Survey {
    fn view(&self) -> Element<'_, Self> {
        let fields = self.answers.iter().enumerate().map(|(index, answer)| {
            row([
                text(Line::raw(format!("Field {index}"))).width(Extent::Cells(LABEL_WIDTH)),
                Element::from(
                    text_field(answer)
                        .on_change(move |app: &mut Self, value| app.answers[index] = value),
                )
                .width(Extent::Flex(1)),
            ])
        });
        let filled = self
            .answers
            .iter()
            .filter(|answer| !answer.is_empty())
            .count();
        column([
            text(Line::raw("A long survey")),
            scroll(column(fields)).height(Extent::Flex(1)),
            text(Line::raw(format!("{filled} of {FIELDS} filled"))),
        ])
    }

    fn key(&mut self, key: Key, _cx: &mut EventCx<'_>) -> bool {
        self.quit |= key.code == KeyCode::Escape;
        self.quit
    }

    fn should_quit(&self) -> bool {
        self.quit
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Runs the example until it quits.
fn main() -> Result<(), TerminalError> {
    run_app(RunOptions::default(), |_| Survey::new()).map(drop)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use tuity::geometry::Size;
    use tuity::testing::TreeWindow;

    use super::*;

    #[test]
    fn test_tab_to_a_field_below_the_fold_scrolls_it_into_view() {
        let mut window = TreeWindow::new(Survey::new(), Size::new(30, 8));
        assert!(window.find("Field 15").is_none(), "{:?}", window.rows());
        window.key(&["<tab>"; 16].join(" ")).type_text("late");
        assert!(window.find("Field 15").is_some(), "{:?}", window.rows());
        assert!(window.find("late").is_some(), "{:?}", window.rows());
        assert_eq!(window.app().answers[15], "late");
        assert!(window.find("1 of 20 filled").is_some());
    }
}
