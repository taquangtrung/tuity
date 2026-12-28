//! An app inside an async program: a tokio task counts and the app shows
//! each count as it comes. `C-z` stops the app until the shell's `fg`, and
//! `q` quits.
//! Run with `cargo run --example async_loop --features event-stream`.

use std::time::Duration;

use tokio::sync::mpsc::{self, Sender};
use tokio::time;
use tokio_stream::wrappers::ReceiverStream;
use tuity::backend::TerminalError;
use tuity::input::Input;
use tuity::key::{KeyCode, Mods};
use tuity::runtime::{RunOptions, run_async};
use tuity::style::{Role, Theme};
use tuity::ui::{Application, EventCx, Frame};

// ========================================================================
// Constants
// ========================================================================

/// The counts that may wait for the app before the task waits too.
const CHANNEL_CAPACITY: usize = 16;

/// The time between two counts.
const COUNT_INTERVAL: Duration = Duration::from_millis(500);

/// The keys, shown on the last row.
const HELP: &str = "C-z stop, q quit";

// ========================================================================
// Data Structures
// ========================================================================

/// Shows the last count the task sent.
#[derive(Default)]
struct App {
    /// The last count.
    count: u64,
}

// ========================================================================
// App Implementations
// ========================================================================

impl Application for App {
    type Message = u64;

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
        let Input::Key(key) = input else { return };
        match (key.code, key.mods) {
            #[cfg(unix)]
            (KeyCode::Char('z'), Mods::CTRL) => cx.suspend(|| {
                // A process that cannot be stopped goes on.
                let _ = tuity::backend::stop_process();
            }),
            (KeyCode::Char('q'), Mods::NONE) => cx.quit(),
            _ => {}
        }
    }

    fn update(&mut self, count: u64, cx: &mut EventCx<'_>) {
        self.count = count;
        cx.request_redraw();
    }

    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        let (body, help) = frame.area().split_bottom(1);
        let text = format!("counted to {}", self.count);
        frame.draw_str(body, &text, theme.style(Role::Text));
        frame.draw_str(help, HELP, theme.style(Role::Dim));
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Runs the example until it quits.
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), TerminalError> {
    let (sender, counts) = mpsc::channel(CHANNEL_CAPACITY);
    tokio::spawn(count_up(sender));
    let counts = ReceiverStream::new(counts);
    run_async(RunOptions::default(), App::default(), counts, time::sleep).await?;
    Ok(())
}

/// Sends a higher count each interval until the app has quit.
async fn count_up(sender: Sender<u64>) {
    let mut interval = time::interval(COUNT_INTERVAL);
    for count in 0.. {
        interval.tick().await;
        if sender.send(count).await.is_err() {
            return;
        }
    }
}
