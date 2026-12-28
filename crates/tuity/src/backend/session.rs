//! The terminal session: [`TerminalSession::enter`] puts the terminal in
//! raw mode and turns on the requested features, and dropping the session
//! (or a panic on the thread that entered it, while it is open) puts
//! everything back.
//!
//! The bytes that turn features on and off come from the pure builders
//! [`enter_sequence`] and [`leave_sequence`], and the steps that open and
//! restore a session run against a [`TerminalSteps`], so both are tested
//! without a terminal.

use std::env;
use std::ffi::OsStr;
use std::io::{self, IsTerminal, Write};
use std::panic;
use std::sync::{Mutex, MutexGuard, Once};
use std::thread::{self, ThreadId};
#[cfg(unix)]
use std::time::{Duration, Instant};

use crate::geometry::Size;
use crate::style::ColorDepth;
use crossterm::terminal;

use super::error::TerminalError;

// ========================================================================
// Constants
// ========================================================================

/// How long to wait to be stopped: a process no shell could continue never
/// is.
#[cfg(unix)]
const STOP_PATIENCE: Duration = Duration::from_secs(1);

/// The pause between two looks at whether the shell continued the process.
#[cfg(unix)]
const STOP_POLL: Duration = Duration::from_millis(5);

/// Switches to the alternate screen.
const ALT_SCREEN_ON: &[u8] = b"\x1b[?1049h";

/// Saves the window title on the terminal's title stack.
const TITLE_PUSH: &[u8] = b"\x1b[22;0t";

/// Restores the window title saved last.
const TITLE_POP: &[u8] = b"\x1b[23;0t";

/// Switches back to the main screen.
const ALT_SCREEN_OFF: &[u8] = b"\x1b[?1049l";

/// Turns bracketed paste on.
const PASTE_ON: &[u8] = b"\x1b[?2004h";

/// Turns bracketed paste off.
const PASTE_OFF: &[u8] = b"\x1b[?2004l";

/// Reports button presses and drags in SGR encoding.
const MOUSE_ON: &[u8] = b"\x1b[?1000h\x1b[?1002h\x1b[?1006h";

/// Stops reporting the mouse.
const MOUSE_OFF: &[u8] = b"\x1b[?1006l\x1b[?1002l\x1b[?1000l";

/// Reports the pointer moving with no button held, on top of [`MOUSE_ON`].
const MOTION_ON: &[u8] = b"\x1b[?1003h";

/// Stops reporting the pointer moving with no button held.
const MOTION_OFF: &[u8] = b"\x1b[?1003l";

/// Reports focus gained and lost.
const FOCUS_ON: &[u8] = b"\x1b[?1004h";

/// Stops reporting focus.
const FOCUS_OFF: &[u8] = b"\x1b[?1004l";

/// Pushes the kitty keyboard flag that disambiguates escape codes.
const KITTY_ON: &[u8] = b"\x1b[>1u";

/// Pops the kitty keyboard flags pushed on entering.
const KITTY_OFF: &[u8] = b"\x1b[<u";

/// Hides the cursor until a frame places it.
const CURSOR_HIDE: &[u8] = b"\x1b[?25l";

/// Shows the cursor in the terminal's default shape.
const CURSOR_RESTORE: &[u8] = b"\x1b[0 q\x1b[?25h";

/// Resets every SGR attribute.
const SGR_RESET: &[u8] = b"\x1b[0m";

/// The `TERM` of a terminal that shows no colours.
const TERM_DUMB: &str = "dumb";

/// What restoring the open session undoes, or `None` when none is open.
/// The panic hook and [`Drop`] both restore through it, whichever is first.
static OPEN_SESSION: Mutex<Option<OpenSession>> = Mutex::new(None);

/// Guards installing the panic hook once per process.
static PANIC_HOOK: Once = Once::new();

// ========================================================================
// Data Structures
// ========================================================================

/// The real terminal: standard output and crossterm's raw mode.
struct Console;

/// What restoring an open session undoes.
#[derive(Debug)]
struct OpenSession {
    /// The bytes that turn its features off.
    leave: Vec<u8>,
    /// Whether it turned the mouse on.
    mouse: bool,
    /// The thread that opened it, the only one whose panic restores it.
    owner: ThreadId,
}

/// The features a session turns on.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub struct SessionOptions {
    /// Draw on the alternate screen, leaving the shell's screen untouched.
    pub alternate_screen: bool,
    /// Deliver a paste as one [`Input::Paste`](super::Input::Paste).
    pub bracketed_paste: bool,
    /// Report focus gained and lost.
    pub focus_events: bool,
    /// Write linked text as OSC 8 hyperlinks. Most terminals show them or
    /// ignore them; turn this off for one that prints them as garbage.
    pub hyperlinks: bool,
    /// Ask a kitty-protocol terminal to disambiguate keys such as `C-i`
    /// and Tab.
    pub kitty_keyboard: bool,
    /// Which mouse events the terminal reports.
    pub mouse: MouseMode,
}

/// Which mouse events the terminal reports.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum MouseMode {
    /// Presses, releases, drags, the wheel, and the pointer moving with no
    /// button held, for hover effects. Busier than [`ButtonsAndDrag`]: every
    /// cell the pointer crosses is an input.
    ///
    /// [`ButtonsAndDrag`]: MouseMode::ButtonsAndDrag
    AllMotion,
    /// Presses, releases, drags, and the wheel.
    #[default]
    ButtonsAndDrag,
    /// None: the terminal's own selection works.
    Off,
}

/// Where an app draws.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum Viewport {
    /// The whole terminal, on the alternate screen.
    #[default]
    Fullscreen,
    /// A live region below the shell's prompt, with finished rows left in
    /// the terminal's own scrollback.
    Inline(InlineOptions),
    /// Finished rows printed once as plain text, above the line being
    /// typed, for a screen reader.
    Plain,
}

/// How an inline viewport is bounded.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub struct InlineOptions {
    /// The most rows the live region takes, whatever the app asks for.
    pub max_rows: u16,
}

/// An open terminal session. Dropping it restores the terminal.
#[derive(Debug)]
pub struct TerminalSession {
    /// The features turned on.
    options: SessionOptions,
}

// ========================================================================
// Traits
// ========================================================================

/// The steps that open and restore a session, each of which can fail on
/// its own.
trait TerminalSteps {
    /// Turns raw mode on or off.
    fn raw_mode(&mut self, on: bool) -> Result<(), TerminalError>;

    /// Turns the console's mouse input on or off.
    fn console_mouse(&mut self, on: bool) -> Result<(), TerminalError>;

    /// Writes `bytes` to the terminal and flushes them.
    fn write(&mut self, bytes: &[u8]) -> Result<(), TerminalError>;
}

// ========================================================================
// Console Implementations
// ========================================================================

impl TerminalSteps for Console {
    fn raw_mode(&mut self, on: bool) -> Result<(), TerminalError> {
        match on {
            true => {
                enable_escapes()?;
                terminal::enable_raw_mode()?;
            }
            false => terminal::disable_raw_mode()?,
        }
        Ok(())
    }

    fn console_mouse(&mut self, on: bool) -> Result<(), TerminalError> {
        console_mouse(on)
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), TerminalError> {
        let mut stdout = io::stdout();
        stdout.write_all(bytes)?;
        stdout.flush()?;
        Ok(())
    }
}

// ========================================================================
// SessionOptions Implementations
// ========================================================================

impl Default for SessionOptions {
    /// A fullscreen session with every feature on.
    fn default() -> Self {
        Self {
            alternate_screen: true,
            bracketed_paste: true,
            focus_events: true,
            hyperlinks: true,
            kitty_keyboard: true,
            mouse: MouseMode::ButtonsAndDrag,
        }
    }
}

impl SessionOptions {
    /// An inline session: the main screen, and the mouse left to the
    /// terminal so its own selection and scrollback keep working.
    pub fn inline() -> Self {
        Self {
            alternate_screen: false,
            mouse: MouseMode::Off,
            ..Self::default()
        }
    }
}

// ========================================================================
// InlineOptions Implementations
// ========================================================================

impl InlineOptions {
    /// An inline viewport whose live region takes at most `max_rows` rows.
    pub const fn new(max_rows: u16) -> Self {
        Self { max_rows }
    }
}

// ========================================================================
// MouseMode Implementations
// ========================================================================

impl MouseMode {
    /// Whether the terminal reports the mouse at all.
    fn is_on(self) -> bool {
        match self {
            Self::AllMotion | Self::ButtonsAndDrag => true,
            Self::Off => false,
        }
    }
}

// ========================================================================
// TerminalSession Implementations
// ========================================================================

impl TerminalSession {
    /// Enters raw mode and the features of `options`, and installs a panic
    /// hook that restores the terminal before the panic message prints. Only
    /// a panic on the thread that entered restores it; a panic on a worker
    /// thread, which the app may catch and report, leaves the screen alone.
    pub fn enter(options: SessionOptions) -> Result<Self, TerminalError> {
        if !io::stdout().is_terminal() {
            return Err(TerminalError::NotATerminal);
        }
        install_panic_hook();
        open(&options)?;
        Ok(Self { options })
    }

    /// The features turned on.
    pub fn options(&self) -> SessionOptions {
        self.options
    }

    /// The terminal's size in cells.
    pub fn size(&self) -> Result<Size, TerminalError> {
        let (width, height) = terminal::size()?;
        Ok(Size::new(width, height))
    }

    /// Leaves the session, runs `f` (an external editor, a shell), and
    /// enters it again. Repaint the whole screen afterwards.
    pub fn suspend<T>(&mut self, f: impl FnOnce() -> T) -> Result<T, TerminalError> {
        restore()?;
        let result = f();
        open(&self.options)?;
        Ok(result)
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        // Nothing useful can be done with a failure while dropping.
        let _ = restore();
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The colour depth the environment's `NO_COLOR`, `COLORTERM`, and `TERM`
/// announce. An empty `NO_COLOR` counts as unset (<https://no-color.org>).
/// A Windows console sets no `TERM`; every one that reads escape sequences
/// shows all colours.
fn detect_color_depth(
    no_color: Option<&OsStr>,
    colorterm: Option<&str>,
    term: Option<&str>,
    on_windows: bool,
) -> ColorDepth {
    if no_color.is_some_and(|value| !value.is_empty()) || term == Some(TERM_DUMB) {
        return ColorDepth::Monochrome;
    }
    let colorterm = colorterm.unwrap_or_default().to_ascii_lowercase();
    if colorterm == "truecolor" || colorterm == "24bit" {
        return ColorDepth::TrueColor;
    }
    if on_windows && term.is_none() {
        return ColorDepth::TrueColor;
    }
    let term = term.unwrap_or_default().to_ascii_lowercase();
    if term.ends_with("-direct") {
        return ColorDepth::TrueColor;
    }
    if term.contains("256color") {
        return ColorDepth::Indexed256;
    }
    ColorDepth::Ansi16
}

/// The colour depth this process's environment announces; none when the
/// user set `NO_COLOR`.
pub fn color_depth_from_env() -> ColorDepth {
    let colorterm = env::var("COLORTERM").ok();
    let term = env::var("TERM").ok();
    let no_color = env::var_os("NO_COLOR");
    detect_color_depth(
        no_color.as_deref(),
        colorterm.as_deref(),
        term.as_deref(),
        cfg!(windows),
    )
}

/// Stops this process and the rest of its shell job, as Ctrl+Z at a shell
/// does, and returns once the shell continues it. Call it only while the
/// terminal is given up, as from [`EventCx::suspend`](crate::ui::EventCx::suspend).
#[cfg(unix)]
pub fn stop_process() -> Result<(), TerminalError> {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use rustix::process::{Signal, kill_current_process_group};
    use signal_hook::{consts::SIGCONT, flag, low_level};

    let continued = Arc::new(AtomicBool::new(false));
    let handler = flag::register(SIGCONT, Arc::clone(&continued))?;
    let sent = Instant::now();
    let stopped = kill_current_process_group(Signal::TSTP);
    // Any thread may take the signal, and this one runs on until it does.
    while stopped.is_ok() && !continued.load(Ordering::SeqCst) && sent.elapsed() < STOP_PATIENCE {
        thread::sleep(STOP_POLL);
    }
    low_level::unregister(handler);
    stopped.map_err(io::Error::from)?;
    Ok(())
}

/// The bytes that turn on the features of `options`.
fn enter_sequence(options: &SessionOptions) -> Vec<u8> {
    let mut out = Vec::new();
    let mut add = |on: bool, bytes: &[u8]| {
        if on {
            out.extend_from_slice(bytes);
        }
    };
    add(options.alternate_screen, ALT_SCREEN_ON);
    add(true, TITLE_PUSH);
    add(true, CURSOR_HIDE);
    add(options.bracketed_paste, PASTE_ON);
    add(options.focus_events, FOCUS_ON);
    add(options.mouse.is_on(), MOUSE_ON);
    add(options.mouse == MouseMode::AllMotion, MOTION_ON);
    add(options.kitty_keyboard, KITTY_ON);
    out
}

/// The bytes that turn the features of `options` off again, in the
/// reverse order of [`enter_sequence`].
fn leave_sequence(options: &SessionOptions) -> Vec<u8> {
    let mut out = Vec::new();
    let mut add = |on: bool, bytes: &[u8]| {
        if on {
            out.extend_from_slice(bytes);
        }
    };
    add(options.kitty_keyboard, KITTY_OFF);
    add(options.mouse == MouseMode::AllMotion, MOTION_OFF);
    add(options.mouse.is_on(), MOUSE_OFF);
    add(options.focus_events, FOCUS_OFF);
    add(options.bracketed_paste, PASTE_OFF);
    add(true, SGR_RESET);
    add(true, CURSOR_RESTORE);
    add(true, TITLE_POP);
    add(options.alternate_screen, ALT_SCREEN_OFF);
    out
}

/// Enters raw mode and writes the enter sequence of `options`, recording
/// what [`restore`] undoes.
fn open(options: &SessionOptions) -> Result<(), TerminalError> {
    let session = open_with(&mut Console, options)?;
    *lock_open_session() = Some(session);
    Ok(())
}

/// Enters raw mode and the features of `options` through `terminal`,
/// returning what restoring undoes. When a step after raw mode fails, what
/// it turned on is undone before the error returns, so a failed open
/// leaves no raw mode behind.
fn open_with(
    terminal: &mut impl TerminalSteps,
    options: &SessionOptions,
) -> Result<OpenSession, TerminalError> {
    terminal.raw_mode(true)?;
    let session = OpenSession {
        leave: leave_sequence(options),
        mouse: options.mouse.is_on(),
        owner: thread::current().id(),
    };
    let entered = terminal
        .write(&enter_sequence(options))
        .and_then(|()| match session.mouse {
            true => terminal.console_mouse(true),
            false => Ok(()),
        });
    match entered {
        Ok(()) => Ok(session),
        Err(error) => {
            // The open error is the one worth reporting.
            let _ = restore_with(terminal, &session);
            Err(error)
        }
    }
}

/// Writes the open session's leave sequence and leaves raw mode; does
/// nothing when no session is open.
fn restore() -> Result<(), TerminalError> {
    let Some(open) = lock_open_session().take() else {
        return Ok(());
    };
    restore_with(&mut Console, &open)
}

/// Undoes `open` through `terminal`: turns the console mouse off, writes
/// the leave sequence, and leaves raw mode. Every step runs even when one
/// before it failed, so a failed write still leaves raw mode; the first
/// error is returned.
fn restore_with(
    terminal: &mut impl TerminalSteps,
    open: &OpenSession,
) -> Result<(), TerminalError> {
    let mouse = match open.mouse {
        true => terminal.console_mouse(false),
        false => Ok(()),
    };
    let leave = terminal.write(&open.leave);
    let raw = terminal.raw_mode(false);
    mouse.and(leave).and(raw)
}

/// Has the console read escape sequences rather than show them. A Windows
/// console does so only when asked, and the shell may not have asked.
#[cfg(windows)]
fn enable_escapes() -> Result<(), TerminalError> {
    use crossterm::ansi_support::supports_ansi;

    match supports_ansi() {
        true => Ok(()),
        false => Err(io::Error::from(io::ErrorKind::Unsupported).into()),
    }
}

/// Elsewhere a terminal always reads them.
#[cfg(not(windows))]
fn enable_escapes() -> Result<(), TerminalError> {
    Ok(())
}

/// Turns the console's mouse input on or off. A Windows console ignores
/// the mouse escape sequences, so crossterm's console path does it there.
#[cfg(windows)]
fn console_mouse(on: bool) -> Result<(), TerminalError> {
    use crossterm::event::{DisableMouseCapture, EnableMouseCapture};
    use crossterm::execute;

    let mut stdout = io::stdout();
    match on {
        true => execute!(stdout, EnableMouseCapture)?,
        false => execute!(stdout, DisableMouseCapture)?,
    }
    Ok(())
}

/// Elsewhere the enter and leave sequences already turn the mouse on and
/// off.
#[cfg(not(windows))]
fn console_mouse(_on: bool) -> Result<(), TerminalError> {
    Ok(())
}

/// Restores the open session when the panicking thread is the one that
/// opened it. A panic on another thread, a worker the app catches and
/// reports, leaves the terminal as the app's own thread still draws it.
fn restore_after_panic() -> Result<(), TerminalError> {
    let owned = lock_open_session()
        .as_ref()
        .is_some_and(|open| open.owner == thread::current().id());
    match owned {
        true => restore(),
        false => Ok(()),
    }
}

/// The open session, even after a panic poisoned it.
fn lock_open_session() -> MutexGuard<'static, Option<OpenSession>> {
    OPEN_SESSION
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Installs, once, a panic hook that restores the terminal and then runs
/// the hook that was there before.
fn install_panic_hook() {
    PANIC_HOOK.call_once(|| {
        let previous = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            let _ = restore_after_panic();
            previous(info);
        }));
    });
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// A step of [`TerminalSteps`], as the fake records it.
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    enum Step {
        MouseOff,
        MouseOn,
        RawOff,
        RawOn,
        Write,
    }

    /// A terminal recording the steps run on it, failing the ones in
    /// `failing` with an error naming the step.
    #[derive(Default)]
    struct FakeTerminal {
        failing: Vec<Step>,
        steps: Vec<Step>,
    }

    impl FakeTerminal {
        fn failing(failing: &[Step]) -> Self {
            Self {
                failing: failing.to_vec(),
                steps: Vec::new(),
            }
        }

        fn run(&mut self, step: Step) -> Result<(), TerminalError> {
            self.steps.push(step);
            match self.failing.contains(&step) {
                true => Err(io::Error::other(format!("{step:?}")).into()),
                false => Ok(()),
            }
        }
    }

    impl TerminalSteps for FakeTerminal {
        fn raw_mode(&mut self, on: bool) -> Result<(), TerminalError> {
            self.run(if on { Step::RawOn } else { Step::RawOff })
        }

        fn console_mouse(&mut self, on: bool) -> Result<(), TerminalError> {
            self.run(if on { Step::MouseOn } else { Step::MouseOff })
        }

        fn write(&mut self, _bytes: &[u8]) -> Result<(), TerminalError> {
            self.run(Step::Write)
        }
    }

    /// The step an error from [`FakeTerminal`] names.
    fn failed_step(error: TerminalError) -> String {
        match error {
            TerminalError::Io(error) => error.to_string(),
            error => panic!("not a fake step error: {error:?}"),
        }
    }

    fn open_session(mouse: bool) -> OpenSession {
        OpenSession {
            leave: Vec::new(),
            mouse,
            owner: thread::current().id(),
        }
    }

    fn contains(haystack: &[u8], needle: &[u8]) -> bool {
        haystack
            .windows(needle.len())
            .any(|window| window == needle)
    }

    #[test]
    fn test_panic_on_another_thread_leaves_the_session_open() {
        let worker = thread::spawn(|| thread::current().id()).join().unwrap();
        *lock_open_session() = Some(OpenSession {
            leave: Vec::new(),
            mouse: false,
            owner: worker,
        });
        restore_after_panic().unwrap();
        assert!(lock_open_session().take().is_some(), "still open");
    }

    #[test]
    fn test_restore_runs_every_step_and_returns_the_first_error() {
        let mut terminal = FakeTerminal::failing(&[Step::MouseOff, Step::Write]);
        let error = restore_with(&mut terminal, &open_session(true)).unwrap_err();
        assert_eq!(
            terminal.steps,
            [Step::MouseOff, Step::Write, Step::RawOff],
            "raw mode is left though the steps before it failed"
        );
        assert_eq!(failed_step(error), "MouseOff");
    }

    #[test]
    fn test_restore_skips_the_console_mouse_when_the_session_left_it_off() {
        let mut terminal = FakeTerminal::default();
        restore_with(&mut terminal, &open_session(false)).unwrap();
        assert_eq!(terminal.steps, [Step::Write, Step::RawOff]);
    }

    #[test]
    fn test_a_failed_enter_write_undoes_raw_mode_and_reports_the_write() {
        let mut terminal = FakeTerminal::failing(&[Step::Write]);
        let error = open_with(&mut terminal, &SessionOptions::default()).unwrap_err();
        assert_eq!(
            terminal.steps,
            [
                Step::RawOn,
                Step::Write,
                Step::MouseOff,
                Step::Write,
                Step::RawOff
            ]
        );
        assert_eq!(failed_step(error), "Write");
    }

    #[test]
    fn test_a_failed_console_mouse_undoes_the_enter_sequence_and_raw_mode() {
        let mut terminal = FakeTerminal::failing(&[Step::MouseOn]);
        assert!(open_with(&mut terminal, &SessionOptions::default()).is_err());
        assert_eq!(terminal.steps.last(), Some(&Step::RawOff));
        assert!(terminal.steps.contains(&Step::MouseOff));
    }

    #[test]
    fn test_a_failed_raw_mode_runs_no_other_step() {
        let mut terminal = FakeTerminal::failing(&[Step::RawOn]);
        assert!(open_with(&mut terminal, &SessionOptions::default()).is_err());
        assert_eq!(terminal.steps, [Step::RawOn]);
    }

    #[test]
    fn test_enter_sequence_contains_each_requested_feature_and_leave_reverses_them() {
        let options = SessionOptions::default();
        let enter = enter_sequence(&options);
        let leave = leave_sequence(&options);
        for (on, off) in [
            (ALT_SCREEN_ON, ALT_SCREEN_OFF),
            (PASTE_ON, PASTE_OFF),
            (FOCUS_ON, FOCUS_OFF),
            (MOUSE_ON, MOUSE_OFF),
            (KITTY_ON, KITTY_OFF),
            (TITLE_PUSH, TITLE_POP),
        ] {
            assert!(contains(&enter, on) && contains(&leave, off));
        }
        assert!(
            leave.ends_with(ALT_SCREEN_OFF),
            "the main screen comes back last"
        );
        assert!(
            leave.starts_with(KITTY_OFF),
            "the last feature on is the first off"
        );
    }

    #[test]
    fn test_features_not_requested_are_left_alone() {
        let options = SessionOptions {
            alternate_screen: false,
            bracketed_paste: false,
            focus_events: false,
            hyperlinks: false,
            kitty_keyboard: false,
            mouse: MouseMode::Off,
        };
        assert_eq!(enter_sequence(&options), [TITLE_PUSH, CURSOR_HIDE].concat());
        assert!(!contains(&leave_sequence(&options), ALT_SCREEN_OFF));
        assert!(!contains(&leave_sequence(&options), MOUSE_OFF));
    }

    #[test]
    fn test_all_motion_adds_motion_reports_and_buttons_and_drag_does_not() {
        let all_motion = SessionOptions {
            mouse: MouseMode::AllMotion,
            ..SessionOptions::default()
        };
        let enter = enter_sequence(&all_motion);
        let leave = leave_sequence(&all_motion);
        assert!(contains(&enter, MOUSE_ON) && contains(&enter, MOTION_ON));
        assert!(contains(&leave, MOTION_OFF) && contains(&leave, MOUSE_OFF));
        let leave_at = |bytes: &[u8]| leave.windows(bytes.len()).position(|w| w == bytes);
        assert!(
            leave_at(MOTION_OFF) < leave_at(MOUSE_OFF),
            "motion reports stop before the buttons they build on"
        );
        let default = SessionOptions::default();
        assert!(!contains(&enter_sequence(&default), MOTION_ON));
        assert!(!contains(&leave_sequence(&default), MOTION_OFF));
    }

    #[test]
    fn test_colour_depth_is_read_from_colorterm_and_term() {
        let cases = [
            (Some("truecolor"), Some("xterm"), ColorDepth::TrueColor),
            (Some("24bit"), None, ColorDepth::TrueColor),
            (None, Some("xterm-direct"), ColorDepth::TrueColor),
            (None, Some("xterm-256color"), ColorDepth::Indexed256),
            (Some(""), Some("screen-256color"), ColorDepth::Indexed256),
            (None, Some("xterm"), ColorDepth::Ansi16),
            (None, Some("dumb"), ColorDepth::Monochrome),
            (None, None, ColorDepth::Ansi16),
        ];
        for (colorterm, term, depth) in cases {
            assert_eq!(
                detect_color_depth(None, colorterm, term, false),
                depth,
                "{colorterm:?} {term:?}"
            );
        }
    }

    #[test]
    fn test_a_windows_console_shows_all_colours_unless_term_says_otherwise() {
        let depth = |term| detect_color_depth(None, None, term, true);
        assert_eq!(depth(None), ColorDepth::TrueColor);
        assert_eq!(depth(Some("xterm-256color")), ColorDepth::Indexed256);
        assert_eq!(depth(Some("dumb")), ColorDepth::Monochrome);
    }

    #[test]
    fn test_no_color_wins_over_a_colourful_terminal_unless_empty() {
        let depth = |no_color: &str| {
            detect_color_depth(Some(OsStr::new(no_color)), Some("truecolor"), None, false)
        };
        assert_eq!(depth("1"), ColorDepth::Monochrome);
        assert_eq!(depth(""), ColorDepth::TrueColor);
    }
}
