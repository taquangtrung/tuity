//! An app in a real terminal, started from a real shell: what it does to the
//! terminal when it gives it up, which no in-memory screen shows. The app
//! runs in the library's own loop, and in an async loop of its own.

#![cfg(any(target_os = "linux", target_os = "macos"))]

use std::env;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::process::{Child, Command};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::{Winsize, tcsetwinsize};
use tuity::backend::stop_process;
use tuity::input::Input;
use tuity::key::{KeyCode, Mods};
use tuity::runtime::{RunOptions, run};
use tuity::style::{Role, Theme};
use tuity::ui::{Application, EventCx, Frame};

// ========================================================================
// Constants
// ========================================================================

/// Set for the process that is the app rather than the test.
const APP_VARIABLE: &str = "TUITY_TERMINAL_TEST_APP";

/// How long to wait for the terminal to show something.
const PATIENCE: Duration = Duration::from_secs(20);

/// The command that starts a shell with the terminal as its own: `setsid`
/// makes the terminal given the shell's, `script` gives it another.
#[cfg(target_os = "linux")]
const SHELL: [&str; 7] = [
    "setsid",
    "--ctty",
    "--wait",
    "bash",
    "--norc",
    "--noprofile",
    "-i",
];
#[cfg(target_os = "macos")]
const SHELL: [&str; 7] = [
    "script",
    "-q",
    "/dev/null",
    "bash",
    "--norc",
    "--noprofile",
    "-i",
];

/// What the shell shows when it is ready.
const PROMPT: &str = "READY> ";

/// What the app draws.
const DRAWN: &str = "live app";

/// The program the app lends the terminal to: it reads one line.
const ASKER: &str = "printf 'ask'; printf 'ing '; read line; echo \"[$line]\"";

/// Switches to the alternate screen, and back.
const ALT_SCREEN_ON: &str = "\x1b[?1049h";
const ALT_SCREEN_OFF: &str = "\x1b[?1049l";

/// Ctrl+Z, as a terminal sends it.
const CTRL_Z: &str = "\x1a";

// ========================================================================
// Data Structures
// ========================================================================

/// The app: `e` lends the terminal to a program, `C-z` stops the app, and
/// `q` quits.
struct App;

/// A shell in a terminal of its own.
struct Shell {
    /// The shell, killed with the test.
    child: Child,
    /// What the terminal got, as it comes.
    output: Receiver<Vec<u8>>,
    /// What the terminal got and no wait has passed yet.
    pending: String,
    /// The end of the terminal the user types at.
    terminal: File,
}

// ========================================================================
// App Implementations
// ========================================================================

impl Application for App {
    type Message = ();

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
        let Input::Key(key) = input else { return };
        match (key.code, key.mods) {
            (KeyCode::Char('e'), Mods::NONE) => cx.suspend(|| {
                let asked = Command::new("sh").args(["-c", ASKER]).status();
                assert!(asked.is_ok_and(|status| status.success()));
            }),
            (KeyCode::Char('z'), Mods::CTRL) => cx.suspend(|| stop_process().unwrap()),
            (KeyCode::Char('q'), Mods::NONE) => cx.quit(),
            _ => {}
        }
    }

    fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}

    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        frame.draw_str(frame.area(), DRAWN, theme.style(Role::Text));
    }
}

// ========================================================================
// Shell Implementations
// ========================================================================

impl Shell {
    /// An interactive shell, its prompt shown.
    fn start() -> Self {
        let user = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        grantpt(&user).unwrap();
        unlockpt(&user).unwrap();
        let path = ptsname(&user, Vec::new()).unwrap().into_string().unwrap();
        let shown = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .unwrap();
        let size = Winsize {
            ws_col: 40,
            ws_row: 10,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        // macOS sizes a terminal only at the end a program shows itself on.
        tcsetwinsize(&shown, size).unwrap();
        let child = Command::new(SHELL[0])
            .args(&SHELL[1..])
            .env(APP_VARIABLE, "1")
            .env("HISTFILE", "/dev/null")
            .env("PS1", PROMPT)
            .env("TERM", "xterm-256color")
            .stdin(shown.try_clone().unwrap())
            .stdout(shown.try_clone().unwrap())
            .stderr(shown)
            .spawn()
            .unwrap();
        let terminal = File::from(user);
        let mut reader = terminal.try_clone().unwrap();
        let (sender, output) = mpsc::channel();
        thread::spawn(move || {
            let mut chunk = [0; 4096];
            while let Ok(read @ 1..) = reader.read(&mut chunk) {
                if sender.send(chunk[..read].to_vec()).is_err() {
                    return;
                }
            }
        });
        let mut shell = Self {
            child,
            output,
            pending: String::new(),
            terminal,
        };
        shell.wait_for(PROMPT);
        shell
    }

    /// Types `text`.
    fn send(&mut self, text: &str) {
        self.terminal.write_all(text.as_bytes()).unwrap();
    }

    /// Waits until the terminal gets `wanted`, after what the last wait
    /// found, and returns what came before it.
    fn wait_for(&mut self, wanted: &str) -> String {
        let deadline = Instant::now() + PATIENCE;
        loop {
            if let Some(at) = self.pending.find(wanted) {
                let before = self.pending[..at].to_owned();
                self.pending.drain(..at + wanted.len());
                return before;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            match self.output.recv_timeout(left) {
                Ok(chunk) => self.pending.push_str(&String::from_utf8_lossy(&chunk)),
                Err(_) => panic!("no {wanted:?} in {:?}", self.pending),
            }
        }
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        // It may have ended by itself.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// ========================================================================
// Async Loop
// ========================================================================

/// The app in a loop of its own, as an async app writes it.
#[cfg(feature = "event-stream")]
mod async_loop {
    use std::future;
    use std::io;

    use tokio::runtime::Builder;
    use tokio::time;
    use tokio_stream::StreamExt;
    use tuity::backend::{
        Screen, SessionOptions, Surface, TerminalError, TerminalSession, color_depth_from_env,
        input_stream,
    };
    use tuity::runtime::{Clock, DEFAULT_FRAME_INTERVAL, Driver};

    use super::App;

    /// Runs the app until it quits.
    pub(super) fn run_app() -> Result<(), TerminalError> {
        let runtime = Builder::new_current_thread().enable_time().build().unwrap();
        let mut session = TerminalSession::enter(SessionOptions::default())?;
        let screen = Screen::new(io::stdout(), session.size()?, color_depth_from_env());
        let mut driver = Driver::new(App, screen, Clock::System, DEFAULT_FRAME_INTERVAL);
        runtime.block_on(run_loop(&mut driver, &mut session))?;
        driver.screen_mut().leave()
    }

    /// Turns `driver` and feeds it input until the app quits.
    async fn run_loop<S: Surface>(
        driver: &mut Driver<App, S>,
        session: &mut TerminalSession,
    ) -> Result<(), TerminalError> {
        let mut input = input_stream();
        while !driver.should_quit() {
            let next = driver.turn()?;
            if driver.wants_suspend() {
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
                event = input.next() => driver.input(event.expect("the terminal is open")?),
                () = next_turn => {}
            }
        }
        driver.finish()
    }
}

// ========================================================================
// Tests
// ========================================================================

/// The app itself, when a shell runs this binary for a test below.
#[test]
fn test_app() {
    if env::var_os(APP_VARIABLE).is_some() {
        run(RunOptions::default(), |_waker| App).unwrap();
    }
}

/// The app in an async loop, when a shell runs this binary for a test below.
#[cfg(feature = "event-stream")]
#[test]
fn test_async_app() {
    if env::var_os(APP_VARIABLE).is_some() {
        async_loop::run_app().unwrap();
    }
}

#[test]
fn test_the_terminal_is_given_up_to_a_program_and_to_the_shell_and_taken_back() {
    check_the_terminal_is_given_up_and_taken_back("test_app");
}

#[cfg(feature = "event-stream")]
#[test]
fn test_an_async_loop_gives_the_terminal_up_and_takes_it_back() {
    check_the_terminal_is_given_up_and_taken_back("test_async_app");
}

/// Runs the app that the test `app` is from a shell, and has it lend the
/// terminal to a program and to the shell.
fn check_the_terminal_is_given_up_and_taken_back(app: &str) {
    if env::var_os(APP_VARIABLE).is_some() {
        return;
    }
    let mut shell = Shell::start();
    let binary = env::current_exe().unwrap();
    shell.send(&format!(
        "'{}' --exact {app} --nocapture\n",
        binary.display()
    ));
    shell.wait_for(ALT_SCREEN_ON);
    shell.wait_for(DRAWN);

    shell.send("e");
    shell.wait_for(ALT_SCREEN_OFF);
    shell.wait_for("asking ");
    // The app would quit on the `q` if it still read the terminal.
    shell.send("quite\n");
    shell.wait_for("[quite]");
    shell.wait_for(ALT_SCREEN_ON);
    shell.wait_for(DRAWN);

    for _ in 0..3 {
        shell.send(CTRL_Z);
        shell.wait_for(ALT_SCREEN_OFF);
        let stopped = shell.wait_for(PROMPT);
        assert!(
            !stopped.contains(ALT_SCREEN_ON),
            "the shell has the terminal: {stopped:?}"
        );
        shell.send("fg\n");
        shell.wait_for(ALT_SCREEN_ON);
        shell.wait_for(DRAWN);
    }

    shell.send("q");
    shell.wait_for(ALT_SCREEN_OFF);
    shell.wait_for(PROMPT);
}
