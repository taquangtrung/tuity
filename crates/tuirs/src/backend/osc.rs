//! Pure builders for the escape sequences outside the cell grid: the
//! window title, OSC 52 clipboard copy (wrapped for tmux), OSC 8
//! hyperlinks, the cursor shape, and desktop notifications. Text put in a
//! sequence is stripped of control characters, so it cannot end the
//! sequence early or inject another.

use std::env;

use tuirs_core::cell::CursorShape;

// ========================================================================
// Constants
// ========================================================================

/// Opens an operating system command.
const OSC: &str = "\x1b]";

/// Ends an operating system command (ST).
const ST: &str = "\x1b\\";

/// The base64 alphabet.
const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// What pads base64 to a whole group.
const BASE64_PAD: char = '=';

/// The DECSCUSR shapes of a steady bar, block, and underline cursor.
const SHAPE_BAR: u8 = 6;
const SHAPE_BLOCK: u8 = 2;
const SHAPE_UNDERLINE: u8 = 4;

// ========================================================================
// Functions
// ========================================================================

/// Whether this process runs inside tmux.
pub fn is_tmux() -> bool {
    env::var_os("TMUX").is_some_and(|value| !value.is_empty())
}

/// Copies `text` to the system clipboard (OSC 52), wrapped in a tmux
/// passthrough when `in_tmux`.
pub fn copy_sequence(text: &str, in_tmux: bool) -> Vec<u8> {
    let osc52 = format!("{OSC}52;c;{}{ST}", base64(text.as_bytes()));
    if !in_tmux {
        return osc52.into_bytes();
    }
    let escaped = osc52.replace('\x1b', "\x1b\x1b");
    format!("\x1bPtmux;{escaped}{ST}").into_bytes()
}

/// Sets the window title.
pub fn title_sequence(title: &str) -> Vec<u8> {
    format!("{OSC}0;{}{ST}", strip_controls(title)).into_bytes()
}

/// Sets the cursor's shape (DECSCUSR), steady.
pub fn cursor_shape_sequence(shape: CursorShape) -> Vec<u8> {
    let code = match shape {
        CursorShape::Bar => SHAPE_BAR,
        CursorShape::Block => SHAPE_BLOCK,
        CursorShape::Underline => SHAPE_UNDERLINE,
    };
    format!("\x1b[{code} q").into_bytes()
}

/// Shows a desktop notification (OSC 9, as iTerm2, kitty, and others read it).
pub fn notify_sequence(message: &str) -> Vec<u8> {
    format!("{OSC}9;{}{ST}", strip_controls(message)).into_bytes()
}

/// Opens a hyperlink to `url` (OSC 8); the text after it is the link.
pub fn hyperlink_open(url: &str) -> Vec<u8> {
    format!("{OSC}8;;{}{ST}", strip_controls(url)).into_bytes()
}

/// Closes the open hyperlink.
pub fn hyperlink_close() -> Vec<u8> {
    format!("{OSC}8;;{ST}").into_bytes()
}

/// `text` without control characters.
fn strip_controls(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

/// `bytes` in standard base64, padded.
fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let group = chunk.iter().enumerate().fold(0u32, |group, (index, byte)| {
            group | u32::from(*byte) << (16 - 8 * index)
        });
        for index in 0..4 {
            if index <= chunk.len() {
                let sextet = (group >> (18 - 6 * index)) & 0x3f;
                out.push(char::from(BASE64[sextet as usize]));
            } else {
                out.push(BASE64_PAD);
            }
        }
    }
    out
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_base64_matches_the_standard_vectors() {
        let vectors = [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foobar", "Zm9vYmFy"),
        ];
        for (plain, encoded) in vectors {
            assert_eq!(base64(plain.as_bytes()), encoded, "{plain:?}");
        }
    }

    #[test]
    fn test_osc52_payload_is_base64_and_wrapped_for_tmux_when_in_tmux() {
        let plain = String::from_utf8(copy_sequence("hi", false)).unwrap();
        assert_eq!(plain, "\x1b]52;c;aGk=\x1b\\");
        let tmux = String::from_utf8(copy_sequence("hi", true)).unwrap();
        assert_eq!(tmux, "\x1bPtmux;\x1b\x1b]52;c;aGk=\x1b\x1b\\\x1b\\");
    }

    #[test]
    fn test_hyperlink_open_and_close_bracket_the_text() {
        let mut bytes = hyperlink_open("https://example.com");
        bytes.extend_from_slice(b"site");
        bytes.extend(hyperlink_close());
        let text = String::from_utf8(bytes).unwrap();
        assert_eq!(text, "\x1b]8;;https://example.com\x1b\\site\x1b]8;;\x1b\\");
    }

    #[test]
    fn test_title_with_control_characters_is_sanitized() {
        let title = String::from_utf8(title_sequence("a\x1b]0;evil\x07b")).unwrap();
        assert_eq!(title, "\x1b]0;a]0;evilb\x1b\\");
    }
}
