//! A [`Sparkline`](tuity::widgets::Sparkline) growing over
//! time and a [`BarChart`](tuity::widgets::BarChart); `q` quits. Run with
//! `cargo run --example charts`.

use std::thread;
use std::time::Duration;

use tuity::backend::TerminalError;
use tuity::key::{Key, KeyCode};
use tuity::runtime::RunOptions;
use tuity::style::Role;
use tuity::ui::EventCx;
use tuity::view::controls::{bar_chart, sparkline};
use tuity::view::layout::Extent;
use tuity::view::{App, Element, column, run_app};
use tuity::widgets::Bar;

// ========================================================================
// Constants
// ========================================================================

/// How often a value arrives.
const SAMPLE_INTERVAL: Duration = Duration::from_millis(300);

/// The value that fills the sparkline.
const FULL: f64 = 100.0;

/// The rows the sparkline and its border take.
const LOAD_ROWS: u16 = 6;

// ========================================================================
// Data Structures
// ========================================================================

/// Shows made-up numbers.
struct Monitor {
    /// The disks and how full they are.
    disks: Vec<Bar>,
    /// The load over time.
    load: Vec<f64>,
}

// ========================================================================
// Monitor Implementations
// ========================================================================

impl Monitor {
    /// A monitor that has seen no load.
    fn new() -> Self {
        Self {
            disks: vec![
                Bar::new("/", 61.0).text("61%"),
                Bar::new("/home", 87.5).text("87.5%").role(Role::Warning),
                Bar::new("/var", 23.0).text("23%"),
            ],
            load: Vec::new(),
        }
    }

    /// Takes in the next value, two waves laid over each other.
    fn sample(&mut self) {
        let at = self.load.len() as f64;
        let wave = (at / 9.0).sin() * 30.0 + (at / 2.3).sin() * 12.0;
        self.load.push(50.0 + wave);
    }
}

impl App for Monitor {
    fn view(&self) -> Element<'_, Self> {
        let load: Element<'_, Self> = sparkline(&self.load).most(FULL).into();
        let disks: Element<'_, Self> = bar_chart(&self.disks).most(FULL).into();
        column([
            load.bordered("Load").height(Extent::Cells(LOAD_ROWS)),
            disks.bordered("Disks"),
        ])
    }

    fn key(&mut self, key: Key, cx: &mut EventCx<'_>) -> bool {
        let quits = key == Key::new(KeyCode::Char('q'), key.mods);
        if quits {
            cx.quit();
        }
        quits
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Runs the example until it quits.
fn main() -> Result<(), TerminalError> {
    run_app(RunOptions::default(), |waker| {
        thread::spawn(move || {
            while waker.send(Box::new(Monitor::sample)).is_ok() {
                thread::sleep(SAMPLE_INTERVAL);
            }
        });
        Monitor::new()
    })?;
    Ok(())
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
    fn test_the_load_grows_from_the_right_edge() {
        let mut window = TreeWindow::new(Monitor::new(), Size::new(30, 11));
        let filled = |window: &TreeWindow<Monitor>| {
            let row = &window.rows()[4];
            row.chars().filter(|c| *c == '█').count()
        };
        assert_eq!(filled(&window), 0);
        window.deliver(Monitor::sample).deliver(Monitor::sample);
        assert_eq!(filled(&window), 2);
        assert!(window.rows()[4].ends_with("██│"), "{:?}", window.rows());
    }
}
