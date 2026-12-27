//! A [`ContextMenu`] popover opened where the mouse clicks: a click or Enter picks, a click
//! elsewhere moves it, Escape closes it, `q` or `C-c` quits. `cargo run --example context_menu`.

use tuity::backend::TerminalError;
use tuity::input::Input;
use tuity::key::{Key, KeyCode, Mods};
use tuity::runtime::{RunOptions, run};
use tuity::style::{Role, Theme};
use tuity::ui::{Application, EventCx, Frame, Response, Widget, WidgetId};
use tuity::widgets::{ContextMenu, MenuItem, MenuResponse};

// ========================================================================
// Constants
// ========================================================================

/// The menu's id.
const MENU: WidgetId = WidgetId::new("menu");

/// The menu's items, top first.
const LABELS: [&str; 3] = ["Copy", "Cut", "Paste"];

/// The index of the item shown disabled, which the cursor skips.
const DISABLED: usize = 1;

/// What shows before any item is chosen.
const HINT: &str = "press the mouse anywhere";

// ========================================================================
// Data Structures
// ========================================================================

/// The label of the item last chosen, and the menu while open.
#[derive(Default)]
struct App {
    /// The label of the item last chosen.
    chosen: Option<&'static str>,
    /// The menu, while open.
    menu: Option<ContextMenu>,
}

// ========================================================================
// App Implementations
// ========================================================================

impl Application for App {
    type Message = ();

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
        cx.request_redraw();
        let quit = [Key::char('q'), Key::new(KeyCode::Char('c'), Mods::CTRL)];
        let mut response = None;
        if let Some(menu) = self.menu.as_mut() {
            cx.dispatch(input, |id, input, cx| {
                id == MENU && menu.handle(input, cx).keep(&mut response)
            });
        } else if let Input::PointerButton(button) = input {
            let mut items = LABELS.map(MenuItem::new).to_vec();
            items[DISABLED].enabled = false;
            self.menu = Some(ContextMenu::new(MENU, button.position, items));
            cx.focus().open_popover(MENU);
        } else if matches!(input, Input::Key(key) if quit.contains(key)) {
            cx.quit();
        }
        if let Some(MenuResponse::Chosen(index)) = response {
            self.chosen = Some(LABELS[index]);
        }
        let closing =
            response.is_some_and(|answer| !answer.is_ignored() && answer != MenuResponse::Used);
        if closing || cx.focus().take_dismissed().contains(&MENU) {
            self.menu = None;
            cx.focus().close_trap(MENU);
        }
    }

    fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}

    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        let chosen = self.chosen.map(|label| format!("chose {label}"));
        let (area, status) = (frame.area(), chosen.as_deref().unwrap_or(HINT));
        frame.draw_str(area, status, theme.style(Role::Text));
        if let Some(menu) = self.menu.as_mut() {
            menu.draw(frame, area, theme);
        }
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Runs the example until it quits.
fn main() -> Result<(), TerminalError> {
    run(RunOptions::default(), |_waker| App::default())?;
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

    const SIZE: Size = Size::new(30, 8);
    const ANCHOR: Point = Point::new(2, 1);

    #[test]
    fn test_a_click_or_enter_chooses_an_item_and_closes_the_menu() {
        let mut window = TestWindow::new(App::default(), SIZE);
        window.click(ANCHOR);
        window.click(window.find("Paste").expect("the menu opened"));
        assert_eq!(window.rows()[0], "chose Paste");
        assert_eq!(window.find("Copy"), None, "the menu closed");
        window.click(ANCHOR).key("<up> <up> <cr>");
        assert_eq!(window.rows()[0], "chose Copy", "Cut is skipped");
    }
}
