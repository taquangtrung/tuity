//! [`TerminalTraits`]: what the terminal says about itself when asked,
//! before the session opens: the colour behind its text and how it draws
//! pictures. The question ends with one every terminal answers, so a
//! terminal that knows nothing of the rest is not waited for.

use std::env;

use crate::geometry::Size;
use crate::style::Rgb;

use super::graphics::{Graphics, GraphicsProtocol};

// ========================================================================
// Constants
// ========================================================================

/// Asks for the background colour (OSC 11), whether a one-pixel picture
/// could be shown by the kitty protocol, the size of a cell in pixels, then
/// for the primary device attributes (DA1), which every terminal answers,
/// last.
#[cfg(any(unix, windows))]
const QUERY: &[u8] = b"\x1b]11;?\x1b\\\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\\x1b[16t\x1b[c";

/// How long the answers are waited for, at most. Only a terminal that does
/// not answer DA1 takes this long; answers coming later would be read as
/// keys, so it is generous.
#[cfg(any(unix, windows))]
const ANSWER_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(1);

/// The bytes read at a time.
#[cfg(unix)]
const READ_BYTES: usize = 256;

/// Set by Windows Terminal, the one Windows console asked: an older one may
/// print the question.
#[cfg(windows)]
const WINDOWS_TERMINAL: &str = "WT_SESSION";

/// The pause between two looks at whether an answer came.
#[cfg(windows)]
const ANSWER_POLL: std::time::Duration = std::time::Duration::from_millis(5);

/// The console mode in which answers come as the terminal sent them.
#[cfg(windows)]
const VIRTUAL_TERMINAL_INPUT: u32 = 0x0200;

/// What starts the answer to the background question.
const BACKGROUND_REPLY: &str = "\x1b]11;";

/// The answer of a terminal that has the kitty protocol.
const KITTY_REPLY: &str = "\x1b_Gi=31;OK";

/// What starts and ends the answer to the cell size question, the height
/// before the width.
const CELL_REPLY: &str = "\x1b[6;";
const CELL_END: char = 't';

/// The attribute of DA1 that says a terminal has Sixel.
const SIXEL_ATTRIBUTE: &str = "4";

/// What starts and ends the answer to DA1.
const ATTRIBUTES_REPLY: &str = "\x1b[?";
const ATTRIBUTES_END: char = 'c';

/// The characters that end an operating system command's answer.
const REPLY_END: [char; 2] = ['\x07', '\x1b'];

/// The terminals that are not asked, since they print what they do not
/// understand, or show no colour.
const UNASKED_TERMS: [&str; 2] = ["dumb", "linux"];

/// The named colours of `COLORFGBG` that make a light background.
const LIGHT_NAMED: [&str; 2] = ["7", "15"];

/// The colours a named background stands for.
const BLACK: Rgb = Rgb::new(0, 0, 0);
const WHITE: Rgb = Rgb::new(255, 255, 255);

// ========================================================================
// Data Structures
// ========================================================================

/// What a terminal said about itself. Ask with [`TerminalTraits::probe`]
/// before the app runs, and pick the theme from the answer:
///
/// ```no_run
/// use tuity::backend::TerminalTraits;
/// use tuity::style::Theme;
///
/// let theme = Theme::for_background(TerminalTraits::probe().background);
/// ```
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct TerminalTraits {
    /// The colour behind the terminal's text, or `None` when it did not say.
    pub background: Option<Rgb>,
    /// How it draws pictures; pass it to
    /// [`RunOptions::with_graphics`](crate::runtime::RunOptions::with_graphics).
    pub graphics: Graphics,
}

// ========================================================================
// TerminalTraits Implementations
// ========================================================================

impl TerminalTraits {
    /// Asks the terminal, waiting a moment for its answers, and falls back on
    /// the environment for what it leaves out. Call it before
    /// [`run`](crate::runtime::run): keys typed while it waits are lost, and
    /// inside a session the answers would be read as keys. When input or
    /// output is not a terminal, nothing is asked.
    pub fn probe() -> Self {
        let term = env::var("TERM").unwrap_or_default();
        let answers = match UNASKED_TERMS.contains(&term.as_str()) {
            true => String::new(),
            false => ask(),
        };
        let mut traits = Self::from_answers(&answers);
        traits.background = traits.background.or_else(|| {
            let colors = env::var("COLORFGBG").ok()?;
            named_background(&colors)
        });
        traits
    }

    /// What `answers`, the bytes the terminal sent back, say.
    fn from_answers(answers: &str) -> Self {
        Self {
            background: reply_after(answers, BACKGROUND_REPLY).and_then(parse_color),
            graphics: Graphics::new(protocol(answers), cell_size(answers).unwrap_or_default()),
        }
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Sends [`QUERY`] and reads what comes back until DA1 is answered or
/// [`ANSWER_TIMEOUT`] passes. Raw mode is on meanwhile, so the answers are
/// neither shown nor held back until a line ends.
#[cfg(unix)]
fn ask() -> String {
    use std::io::{self, IsTerminal, Write};

    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return String::new();
    }
    let was_raw = crossterm::terminal::is_raw_mode_enabled().unwrap_or(false);
    if !was_raw && crossterm::terminal::enable_raw_mode().is_err() {
        return String::new();
    }
    let mut stdout = io::stdout();
    let sent = stdout.write_all(QUERY).and_then(|()| stdout.flush());
    let answers = match sent {
        Ok(()) => read_answers(),
        Err(_) => Vec::new(),
    };
    if !was_raw {
        // The session about to open sets the mode again and reports failure.
        let _ = crossterm::terminal::disable_raw_mode();
    }
    String::from_utf8_lossy(&answers).into_owned()
}

/// Sends [`QUERY`] to Windows Terminal and reads what comes back; nothing
/// when the console cannot be used.
#[cfg(windows)]
fn ask() -> String {
    use std::io::{self, IsTerminal};

    let can_answer = env::var_os(WINDOWS_TERMINAL).is_some()
        && io::stdin().is_terminal()
        && io::stdout().is_terminal()
        && crossterm::ansi_support::supports_ansi();
    match can_answer {
        true => ask_console().unwrap_or_default(),
        false => String::new(),
    }
}

/// Asks the console, its input mode changed only meanwhile.
#[cfg(windows)]
fn ask_console() -> std::io::Result<String> {
    use std::io::{self, Write};

    use crossterm_winapi::{Console, ConsoleMode, Handle};

    let mode = ConsoleMode::from(Handle::current_in_handle()?);
    let before = mode.mode()?;
    mode.set_mode(before | VIRTUAL_TERMINAL_INPUT)?;
    let mut stdout = io::stdout();
    let answers = stdout
        .write_all(QUERY)
        .and_then(|()| stdout.flush())
        .and_then(|()| read_answers(&Console::from(Handle::current_in_handle()?)));
    mode.set_mode(before)?;
    answers
}

/// Reads the characters `console` gets until [`is_answered`] or
/// [`ANSWER_TIMEOUT`] passes.
#[cfg(windows)]
fn read_answers(console: &crossterm_winapi::Console) -> std::io::Result<String> {
    use std::thread;
    use std::time::Instant;

    use crossterm_winapi::InputRecord;

    let deadline = Instant::now() + ANSWER_TIMEOUT;
    let mut units = Vec::new();
    loop {
        // Never waits: it returns at once when nothing has come.
        for record in console.read_console_input()? {
            if let InputRecord::KeyEvent(key) = record
                && key.key_down
                && key.u_char != 0
            {
                units.push(key.u_char);
            }
        }
        let answers = String::from_utf16_lossy(&units);
        if is_answered(&answers) || Instant::now() >= deadline {
            return Ok(answers);
        }
        thread::sleep(ANSWER_POLL);
    }
}

/// Elsewhere there is no terminal to ask.
#[cfg(not(any(unix, windows)))]
fn ask() -> String {
    String::new()
}

/// Reads standard input until [`is_answered`] or [`ANSWER_TIMEOUT`] passes.
#[cfg(unix)]
fn read_answers() -> Vec<u8> {
    use std::io;
    use std::time::Instant;

    use rustix::event::{PollFd, PollFlags, Timespec, poll};

    let stdin = io::stdin();
    let deadline = Instant::now() + ANSWER_TIMEOUT;
    let mut answers = Vec::new();
    let mut chunk = [0; READ_BYTES];
    while !is_answered(&String::from_utf8_lossy(&answers)) {
        let left = deadline.saturating_duration_since(Instant::now());
        let Ok(timeout) = Timespec::try_from(left) else {
            break;
        };
        let ready = poll(&mut [PollFd::new(&stdin, PollFlags::IN)], Some(&timeout));
        if !matches!(ready, Ok(1..)) {
            break;
        }
        match rustix::io::read(&stdin, &mut chunk) {
            Ok(count @ 1..) => answers.extend_from_slice(&chunk[..count]),
            Ok(0) | Err(_) => break,
        }
    }
    answers
}

/// Whether `answers` holds the whole answer to DA1, the last one asked.
#[cfg(any(unix, windows, test))]
fn is_answered(answers: &str) -> bool {
    attributes(answers).is_some()
}

/// The attributes DA1 was answered with, as sent.
fn attributes(answers: &str) -> Option<&str> {
    let (_, reply) = answers.split_once(ATTRIBUTES_REPLY)?;
    reply.split_once(ATTRIBUTES_END).map(|(list, _)| list)
}

/// The best way of drawing pictures `answers` tell of.
fn protocol(answers: &str) -> GraphicsProtocol {
    let has_sixel = attributes(answers)
        .is_some_and(|list| list.split(';').skip(1).any(|name| name == SIXEL_ATTRIBUTE));
    match (answers.contains(KITTY_REPLY), has_sixel) {
        (true, _) => GraphicsProtocol::Kitty,
        (false, true) => GraphicsProtocol::Sixel,
        (false, false) => GraphicsProtocol::HalfBlocks,
    }
}

/// The size of a cell in pixels, if `answers` tell.
fn cell_size(answers: &str) -> Option<Size> {
    let (_, reply) = answers.split_once(CELL_REPLY)?;
    let (size, _) = reply.split_once(CELL_END)?;
    let (height, width) = size.split_once(';')?;
    Some(Size::new(width.parse().ok()?, height.parse().ok()?))
}

/// What follows `start` in `answers`, up to the end of that answer.
fn reply_after<'a>(answers: &'a str, start: &str) -> Option<&'a str> {
    let (_, reply) = answers.split_once(start)?;
    reply.split_once(REPLY_END).map(|(body, _)| body)
}

/// The colour written `rgb:RRRR/GGGG/BBBB`, as X11 does, each channel one
/// to four hexadecimal digits of its own scale.
fn parse_color(color: &str) -> Option<Rgb> {
    let channels = color
        .strip_prefix("rgb:")
        .or_else(|| color.strip_prefix("rgba:"))?;
    let mut channels = channels.split('/').map(parse_channel);
    Some(Rgb::new(
        channels.next()??,
        channels.next()??,
        channels.next()??,
    ))
}

/// The channel written `digits`, scaled to 0 to 255.
fn parse_channel(digits: &str) -> Option<u8> {
    let bits = 4 * u32::try_from(digits.len()).ok()?;
    let value = u32::from_str_radix(digits, 16).ok()?;
    if !(4..=16).contains(&bits) {
        return None;
    }
    let most = (1 << bits) - 1;
    u8::try_from(value * u32::from(u8::MAX) / most).ok()
}

/// The background `COLORFGBG` names in its last part, as black or white.
fn named_background(colors: &str) -> Option<Rgb> {
    let (_, background) = colors.rsplit_once(';')?;
    background.parse::<u8>().ok()?;
    Some(match LIGHT_NAMED.contains(&background) {
        true => WHITE,
        false => BLACK,
    })
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::Theme;

    /// What xterm sends back, the background white.
    const LIGHT_ANSWER: &str = "\x1b]11;rgb:ffff/ffff/ffff\x1b\\\x1b[?64;1;2;4c";

    #[test]
    fn test_background_is_read_at_every_channel_width() {
        for (answer, expected) in [
            (LIGHT_ANSWER, Rgb::new(255, 255, 255)),
            (
                "\x1b]11;rgb:1e1e/2020/3030\x07\x1b[?6c",
                Rgb::new(30, 32, 48),
            ),
            ("\x1b]11;rgb:f/8/0\x07\x1b[?6c", Rgb::new(255, 136, 0)),
        ] {
            let traits = TerminalTraits::from_answers(answer);
            assert_eq!(traits.background, Some(expected), "{answer:?}");
        }
    }

    #[test]
    fn test_garbled_answers_are_no_background() {
        for answer in [
            "",
            "\x1b[?6c",
            "\x1b]11;rgb:ffff/ffff\x1b\\",
            "\x1b]11;rgb:fffff/0/0\x1b\\",
            "\x1b]11;rgb:zz/00/00\x07",
            "\x1b]11;rgb:ffff/ff",
        ] {
            let traits = TerminalTraits::from_answers(answer);
            assert_eq!(traits.background, None, "{answer:?}");
        }
    }

    #[test]
    fn test_waiting_ends_only_with_the_last_answer() {
        assert!(is_answered(LIGHT_ANSWER));
        let (before, _) = LIGHT_ANSWER.split_at(LIGHT_ANSWER.len() - 1);
        assert!(!is_answered(before));
    }

    #[test]
    fn test_pictures_are_drawn_the_best_way_the_terminal_has() {
        let drawn = |answers| TerminalTraits::from_answers(answers).graphics;
        let kitty = drawn("\x1b_Gi=31;OK\x1b\\\x1b[6;34;17t\x1b[?62;4c");
        let expected = Graphics::new(GraphicsProtocol::Kitty, Size::new(17, 34));
        assert_eq!(kitty, expected);
        assert_eq!(drawn(LIGHT_ANSWER).protocol, GraphicsProtocol::Sixel);
        for without in [
            "\x1b[?4c",
            "\x1b[?62;14;42c",
            "\x1b_Gi=31;ENOTSUP\x1b\\\x1b[?6c",
        ] {
            let protocol = drawn(without).protocol;
            assert_eq!(protocol, GraphicsProtocol::HalfBlocks, "{without:?}");
        }
        let odd = drawn("\x1b[6;0;0t\x1b[?62;4c");
        assert_ne!(odd.cell.area(), 0, "a cell always has a size");
    }

    #[test]
    fn test_colorfgbg_names_the_background_last() {
        assert_eq!(named_background("0;15"), Some(WHITE));
        assert_eq!(named_background("15;0"), Some(BLACK));
        assert_eq!(named_background("0;default;15"), Some(WHITE));
        assert_eq!(named_background("15;default"), None);
        assert_eq!(named_background("15"), None);
    }

    #[test]
    fn test_theme_follows_the_background() {
        let theme = |r, g, b| Theme::for_background(Some(Rgb::new(r, g, b)));
        assert_eq!(theme(253, 246, 227), Theme::light(), "Solarized Light");
        assert_eq!(theme(0, 43, 54), Theme::dark(), "Solarized Dark");
        assert_eq!(theme(0, 0, 255), Theme::dark(), "blue is dark to the eye");
        assert_eq!(Theme::for_background(None), Theme::dark());
    }
}
