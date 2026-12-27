//! A copy under way, with a [`Progress`](tuity::widgets::Progress) bar, and
//! a toast when it ends: Space starts it, `t` raises a notice of each kind,
//! and `q` quits. Run with `cargo run --example notices`.

use std::thread;
use std::time::Duration;

use tuity::backend::TerminalError;
use tuity::key::{Key, KeyCode};
use tuity::runtime::{RunOptions, Waker};
use tuity::text::Line;
use tuity::ui::EventCx;
use tuity::view::controls::{progress, toasts};
use tuity::view::{App, Element, Update, column, run_app, text};
use tuity::widgets::{Toast, Toasts};

// ========================================================================
// Constants
// ========================================================================

/// The steps the copy takes, and how long each does.
const STEPS: u16 = 40;
const STEP: Duration = Duration::from_millis(50);

// ========================================================================
// Data Structures
// ========================================================================

/// Pretends to copy something.
struct Copying {
    /// The steps done, while a copy runs.
    done: Option<u16>,
    /// The notices raised.
    notices: Toasts,
    /// Reaches the app from the copy's thread, when there is one.
    waker: Option<Waker<Update<Self>>>,
}

// ========================================================================
// Copying Implementations
// ========================================================================

impl Copying {
    /// Nothing under way.
    fn new(waker: Option<Waker<Update<Self>>>) -> Self {
        Self {
            done: None,
            notices: Toasts::new(),
            waker,
        }
    }

    /// Starts a copy on its own thread, unless one runs.
    fn start(&mut self) {
        if self.done.is_some() {
            return;
        }
        self.done = Some(0);
        if let Some(waker) = self.waker.clone() {
            thread::spawn(move || {
                for _ in 0..STEPS {
                    thread::sleep(STEP);
                    if waker.send(Box::new(Self::step)).is_err() {
                        return;
                    }
                }
            });
        }
    }

    /// Takes in one step done, the last with a notice.
    fn step(&mut self) {
        let done = self.done.map_or(1, |done| done + 1);
        self.done = Some(done).filter(|done| *done < STEPS);
        if self.done.is_none() {
            self.notices.push(Toast::success("Copied"));
        }
    }
}

impl App for Copying {
    fn view(&self) -> Element<'_, Self> {
        let ratio = self.done.map(|done| f32::from(done) / f32::from(STEPS));
        let bar = progress(ratio.unwrap_or(0.0)).label("Copying");
        column([
            text(Line::raw("Space copies, t shows notices, q quits")),
            bar.into(),
            toasts(&self.notices).into(),
        ])
    }

    fn key(&mut self, key: Key, cx: &mut EventCx<'_>) -> bool {
        match key.code {
            KeyCode::Char(' ') => self.start(),
            KeyCode::Char('t') => {
                self.notices.push(Toast::info("A newer version is out"));
                self.notices.push(Toast::warning("The disk is almost full"));
                self.notices
                    .push(Toast::error("Could not reach the server"));
            }
            KeyCode::Char('q') => cx.quit(),
            _ => return false,
        }
        true
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Runs the example until it quits.
fn main() -> Result<(), TerminalError> {
    run_app(RunOptions::default(), |waker| Copying::new(Some(waker)))?;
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
    fn test_the_bar_follows_the_copy_and_a_toast_ends_it() {
        let mut window = TreeWindow::new(Copying::new(None), Size::new(40, 8));
        window.key("SPC");
        for _ in 0..STEPS / 2 {
            window.deliver(Copying::step);
        }
        assert!(window.find("50%").is_some(), "{:?}", window.rows());
        for _ in 0..STEPS / 2 {
            window.deliver(Copying::step);
        }
        assert!(window.find("Copied").is_some(), "{:?}", window.rows());
    }
}
