//! The terminal session: [`TerminalSession::enter`] puts the terminal in
//! raw mode and turns on the requested features, and dropping the session
//! (or a panic while it is open) puts everything back.
//!
//! The bytes that turn features on and off come from the pure builders
//! [`enter_sequence`] and [`leave_sequence`], so they are tested without a
//! terminal.

use std::env;
use std::io::{self, IsTerminal, Write};
use std::panic;
use std::sync::{Mutex, MutexGuard, Once};

use crossterm::terminal;
use tuirs_core::geometry::Size;
use tuirs_core::style::ColorDepth;

use super::error::TerminalError;

// ========================================================================
// Constants
// ========================================================================

/// Switches to the alternate screen.
const ALT_SCREEN_ON: &[u8] = b"\x1b[?1049h";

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

/// The leave sequence of the open session, or `None` when none is open.
/// The panic hook and [`Drop`] both restore through it, whichever is first.
static OPEN_SESSION: Mutex<Option<Vec<u8>>> = Mutex::new(None);

/// Guards installing the panic hook once per process.
static PANIC_HOOK: Once = Once::new();

// ========================================================================
// Data Structures
// ========================================================================

/// The features a session turns on.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct SessionOptions {
    /// Draw on the alternate screen, leaving the shell's screen untouched.
    pub alternate_screen: bool,
    /// Deliver a paste as one [`Input::Paste`](super::Input::Paste).
    pub bracketed_paste: bool,
    /// Report focus gained and lost.
    pub focus_events: bool,
    /// Ask a kitty-protocol terminal to disambiguate keys such as `C-i`
    /// and Tab.
    pub kitty_keyboard: bool,
    /// Which mouse events the terminal reports.
    pub mouse: MouseMode,
}

/// Which mouse events the terminal reports.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum MouseMode {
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
}

/// How an inline viewport is bounded.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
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
// SessionOptions Implementations
// ========================================================================

impl Default for SessionOptions {
    /// A fullscreen session with every feature on.
    fn default() -> Self {
        Self {
            alternate_screen: true,
            bracketed_paste: true,
            focus_events: true,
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
// TerminalSession Implementations
// ========================================================================

impl TerminalSession {
    /// Enters raw mode and the features of `options`, and installs a panic
    /// hook that restores the terminal before the panic message prints.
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

/// The colour depth the environment's `COLORTERM` and `TERM` announce.
pub fn detect_color_depth(colorterm: Option<&str>, term: Option<&str>) -> ColorDepth {
    let colorterm = colorterm.unwrap_or_default().to_ascii_lowercase();
    if colorterm == "truecolor" || colorterm == "24bit" {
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

/// The colour depth this process's environment announces.
pub fn color_depth_from_env() -> ColorDepth {
    let colorterm = env::var("COLORTERM").ok();
    let term = env::var("TERM").ok();
    detect_color_depth(colorterm.as_deref(), term.as_deref())
}

/// The bytes that turn on the features of `options`.
pub fn enter_sequence(options: &SessionOptions) -> Vec<u8> {
    let mut out = Vec::new();
    let mut add = |on: bool, bytes: &[u8]| {
        if on {
            out.extend_from_slice(bytes);
        }
    };
    add(options.alternate_screen, ALT_SCREEN_ON);
    add(true, CURSOR_HIDE);
    add(options.bracketed_paste, PASTE_ON);
    add(options.focus_events, FOCUS_ON);
    add(options.mouse == MouseMode::ButtonsAndDrag, MOUSE_ON);
    add(options.kitty_keyboard, KITTY_ON);
    out
}

/// The bytes that turn the features of `options` off again, in the
/// reverse order of [`enter_sequence`].
pub fn leave_sequence(options: &SessionOptions) -> Vec<u8> {
    let mut out = Vec::new();
    let mut add = |on: bool, bytes: &[u8]| {
        if on {
            out.extend_from_slice(bytes);
        }
    };
    add(options.kitty_keyboard, KITTY_OFF);
    add(options.mouse == MouseMode::ButtonsAndDrag, MOUSE_OFF);
    add(options.focus_events, FOCUS_OFF);
    add(options.bracketed_paste, PASTE_OFF);
    add(true, SGR_RESET);
    add(true, CURSOR_RESTORE);
    add(options.alternate_screen, ALT_SCREEN_OFF);
    out
}

/// Enters raw mode and writes the enter sequence of `options`, recording
/// its leave sequence for [`restore`].
fn open(options: &SessionOptions) -> Result<(), TerminalError> {
    terminal::enable_raw_mode()?;
    *lock_open_session() = Some(leave_sequence(options));
    let mut stdout = io::stdout();
    stdout.write_all(&enter_sequence(options))?;
    stdout.flush()?;
    Ok(())
}

/// Writes the open session's leave sequence and leaves raw mode; does
/// nothing when no session is open.
fn restore() -> Result<(), TerminalError> {
    let Some(leave) = lock_open_session().take() else {
        return Ok(());
    };
    let mut stdout = io::stdout();
    stdout.write_all(&leave)?;
    stdout.flush()?;
    terminal::disable_raw_mode()?;
    Ok(())
}

/// The open session's leave sequence, even after a panic poisoned it.
fn lock_open_session() -> MutexGuard<'static, Option<Vec<u8>>> {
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
            let _ = restore();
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

    fn contains(haystack: &[u8], needle: &[u8]) -> bool {
        haystack
            .windows(needle.len())
            .any(|window| window == needle)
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
            kitty_keyboard: false,
            mouse: MouseMode::Off,
        };
        assert_eq!(enter_sequence(&options), CURSOR_HIDE);
        assert!(!contains(&leave_sequence(&options), ALT_SCREEN_OFF));
        assert!(!contains(&leave_sequence(&options), MOUSE_OFF));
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
            (None, Some("dumb"), ColorDepth::Ansi16),
            (None, None, ColorDepth::Ansi16),
        ];
        for (colorterm, term, depth) in cases {
            assert_eq!(
                detect_color_depth(colorterm, term),
                depth,
                "{colorterm:?} {term:?}"
            );
        }
    }
}
