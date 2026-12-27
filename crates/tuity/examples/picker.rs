//! A [`Picker`] lent fruits as a [`PickerSource`]: type to filter, Up and
//! Down move, Enter picks, Escape or `C-c` quits.
//! Run with `cargo run --example picker`.

use tuity::backend::TerminalError;
use tuity::input::Input;
use tuity::key::{Key, KeyCode, Mods};
use tuity::runtime::{RunOptions, run};
use tuity::style::{Role, Theme};
use tuity::ui::{Application, EventCx, Frame, Widget, WidgetId};
use tuity::widgets::{Picker, PickerResponse, PickerSource};

// ========================================================================
// Constants
// ========================================================================

/// The picker's id.
const PICKER: WidgetId = WidgetId::new("picker");

/// The fruits, matched against the query.
const FRUITS: [&str; 6] = ["apple", "banana", "cherry", "lemon", "lime", "melon"];

/// The rows the fruit picked is shown in, under the picker.
const PICK_ROWS: u16 = 1;

// ========================================================================
// Data Structures
// ========================================================================

/// The picker, the only widget, so it takes every input, and its pick.
struct App {
    /// The fruit Enter last picked.
    pick: Option<&'static str>,
    /// The picker.
    picker: Picker,
}

/// The fruits, lent to the picker for each call.
struct Fruits;

// ========================================================================
// App Implementations
// ========================================================================

impl Application for App {
    type Message = ();

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
        let response = self.picker.lend(&Fruits).handle(input, cx);
        if let PickerResponse::Chosen(index) = response {
            self.pick = Some(FRUITS[index]);
        }
        let ctrl_c = Input::Key(Key::new(KeyCode::Char('c'), Mods::CTRL));
        if response == PickerResponse::Cancelled || *input == ctrl_c {
            cx.quit();
        }
        cx.request_redraw();
    }

    fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}

    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        let (list, pick) = frame.area().split_bottom(PICK_ROWS);
        let mut picker = self.picker.lend(&Fruits);
        picker.set_focused(true);
        picker.draw(frame, list, theme);
        let text = self.pick.map(|fruit| format!("picked {fruit}"));
        frame.draw_str(pick, &text.unwrap_or_default(), theme.style(Role::Accent));
    }
}

// ========================================================================
// Fruits Implementations
// ========================================================================

impl PickerSource for Fruits {
    fn len(&self) -> usize {
        FRUITS.len()
    }

    fn label(&self, index: usize) -> &str {
        FRUITS[index]
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Runs the example until it quits.
fn main() -> Result<(), TerminalError> {
    let picker = Picker::new(PICKER);
    run(RunOptions::default(), |_waker| App { pick: None, picker })?;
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

    const SIZE: Size = Size::new(24, 8);

    #[test]
    fn test_typing_filters_the_list_and_enter_picks_the_match() {
        let picker = Picker::new(PICKER);
        let mut window = TestWindow::new(App { pick: None, picker }, SIZE);
        window.type_text("me");
        assert_eq!(window.rows()[..4], ["me", "melon", "lime", ""]);
        window.key("<down> <cr>");
        assert_eq!(window.rows()[7], "picked lime");
    }
}
