//! An app that owns its event loop: a tokio task counts, the terminal's
//! input is a stream, and one `select!` waits for both and for the next
//! frame. `C-z` stops the app until the shell's `fg`, and `q` quits.
//! Run with `cargo run --example async_loop --features event-stream`.

use std::future;
use std::io;
use std::time::Duration;

use tokio::sync::mpsc::{self, Receiver, Sender};
use tokio::time;
use tokio_stream::StreamExt;
use tuity::backend::{
    Screen, SessionOptions, Surface, TerminalError, TerminalSession, color_depth_from_env,
    input_stream,
};
use tuity::input::Input;
use tuity::key::{KeyCode, Mods};
use tuity::runtime::{Clock, DEFAULT_FRAME_INTERVAL, Driver};
use tuity::style::{Role, Theme};
use tuity::ui::{Application, EventCx, Frame};

// ========================================================================
// Constants
// ========================================================================

/// The counts that may wait for the loop before the task waits too.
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
    let (sender, mut counts) = mpsc::channel(CHANNEL_CAPACITY);
    tokio::spawn(count_up(sender));

    let mut session = TerminalSession::enter(SessionOptions::default())?;
    let screen = Screen::new(io::stdout(), session.size()?, color_depth_from_env());
    let mut driver = Driver::new(
        App::default(),
        screen,
        Clock::System,
        DEFAULT_FRAME_INTERVAL,
    );
    let result = run_loop(&mut driver, &mut session, &mut counts).await;
    driver.screen_mut().leave()?;
    result
}

/// Sends a higher count each interval until the loop has ended.
async fn count_up(sender: Sender<u64>) {
    let mut interval = time::interval(COUNT_INTERVAL);
    for count in 0.. {
        interval.tick().await;
        if sender.send(count).await.is_err() {
            return;
        }
    }
}

/// Turns `driver` and feeds it input and `counts` until the app quits.
async fn run_loop<S: Surface>(
    driver: &mut Driver<App, S>,
    session: &mut TerminalSession,
    counts: &mut Receiver<u64>,
) -> Result<(), TerminalError> {
    let mut input = input_stream();
    while !driver.should_quit() {
        let next = driver.turn()?;
        if driver.wants_suspend() {
            // Nothing else may read the terminal while it is lent.
            drop(input);
            driver.suspend(session)?;
            input = input_stream();
            continue;
        }
        let next_turn = async {
            match next {
                Some(at) => time::sleep_until(at.into()).await,
                None => future::pending().await,
            }
        };
        tokio::select! {
            Some(count) = counts.recv() => driver.message(count),
            event = input.next() => match event {
                Some(event) => driver.input(event?),
                None => break,
            },
            () = next_turn => {}
        }
    }
    driver.finish()
}
