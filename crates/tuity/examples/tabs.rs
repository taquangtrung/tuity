//! A [`Tabs`] row over the page of the selected tab: Left and Right (or
//! Ctrl+PageUp and Ctrl+PageDown) move between tabs, a click selects one,
//! and `q` or `C-c` quits. Narrow the terminal to see the titles scroll.
//! Run with `cargo run --example tabs`.

use tuity::backend::TerminalError;
use tuity::input::Input;
use tuity::key::{KeyCode, Mods};
use tuity::runtime::{RunOptions, run};
use tuity::style::{Role, Theme};
use tuity::text::Line;
use tuity::ui::{Application, EventCx, Frame, Widget, WidgetId};
use tuity::widgets::{Tabs, TabsResponse};

// ========================================================================
// Constants
// ========================================================================

/// The tabs' id.
const TABS: WidgetId = WidgetId::new("tabs");

/// Each tab's title and the page it shows.
const PAGES: [(&str, &str); 5] = [
    ("Overview", "Everything at a glance."),
    ("Files", "The files of the project."),
    ("Search", "Find anything by name."),
    ("History", "What changed, and when."),
    ("Settings", "How it all behaves."),
];

/// The rows the tab row takes.
const TAB_ROWS: u16 = 1;

// ========================================================================
// Data Structures
// ========================================================================

/// Shows the page of the selected tab.
struct App {
    /// The tab row, which always has the keyboard.
    tabs: Tabs,
}

// ========================================================================
// App Implementations
// ========================================================================

impl App {
    /// The example with the first tab selected.
    fn new() -> Self {
        let titles = PAGES.iter().map(|(title, _)| Line::raw(*title)).collect();
        let mut tabs = Tabs::new(TABS, titles);
        tabs.set_focused(true);
        Self { tabs }
    }
}

impl Application for App {
    type Message = ();

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
        if let Input::Key(key) = input
            && matches!(
                (key.code, key.mods),
                (KeyCode::Char('q'), Mods::NONE) | (KeyCode::Char('c'), Mods::CTRL)
            )
        {
            cx.quit();
            return;
        }
        if let TabsResponse::Selected(_) = self.tabs.handle(input, cx) {
            cx.request_redraw();
        }
    }

    fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}

    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        let (tab_row, page) = frame.area().split_top(TAB_ROWS);
        self.tabs.draw(frame, tab_row, theme);
        let (_, body) = PAGES[self.tabs.selected()];
        frame.draw_str(page, body, theme.style(Role::Text));
    }
}

// ========================================================================
// Functions
// ========================================================================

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

    #[test]
    fn test_keys_and_clicks_switch_the_page_and_a_narrow_row_scrolls() {
        let mut window = TestWindow::new(App::new(), Size::new(60, 2));
        window.key("<right>");
        assert_eq!(window.rows()[1].trim_end(), "The files of the project.");
        let search = window.find("Search").expect("the Search title shows");
        window.click(search);
        assert_eq!(window.rows()[1].trim_end(), "Find anything by name.");
        window.key("C-<next>").key("C-<next>");
        assert_eq!(window.app().tabs.selected(), 4);
        window.resize(Size::new(20, 2));
        let row = window.rows()[0].clone();
        assert!(row.contains("Settings") && row.starts_with('‹'), "{row:?}");
    }
}
