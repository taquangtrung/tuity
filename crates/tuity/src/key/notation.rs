//! The key notation: how a [`Key`] is written in keymaps, docs, and help.
//!
//! A key is written in either of two spellings, and both read to the same
//! key:
//!
//! - **Emacs:** modifiers, each a letter and a dash (`C-` Control, `M-`
//!   Alt, `S-` Shift, `s-` Super), then one character or a named key in
//!   angle brackets: `x`, `G`, `C-x`, `C-S-f`, `M-?`, `S-<tab>`, `<esc>`.
//!   The bare Emacs names `RET`, `TAB`, `SPC`, `ESC`, and `DEL` are read too.
//!   As in Emacs, a bare `DEL` is Backspace, while `<del>` and `<delete>`
//!   are the Delete key; and a capital letter is that character, so `A` is
//!   not `a`, the key Shift turns into `A`.
//! - **Vim:** everything inside angle brackets, modifiers in either case
//!   (`c-` Control, `m-` or `a-` Alt, `s-` Shift, `d-` Super): `<c-x>`,
//!   `<C-S-Tab>`, `<M-CR>`.
//!
//! A character with no visible form, such as a tab character or an
//! ideographic space, is written by its code point in hex: `<U+3000>`.
//!
//! A sequence is keys separated by spaces: `C-x C-s`, `g g`. Formatting
//! always writes the canonical Emacs spelling, with modifiers in the order
//! `C-M-S-s-`, so every key reads back as itself.

use std::fmt;
use std::str::FromStr;

use thiserror::Error;

use super::{Key, KeyCode, Mods};

// ========================================================================
// Constants
// ========================================================================

/// The Emacs modifier prefixes, in the order a key is written with them.
const MODIFIER_PREFIXES: [(char, Mods); 4] = [
    ('C', Mods::CTRL),
    ('M', Mods::ALT),
    ('S', Mods::SHIFT),
    ('s', Mods::SUPER),
];

/// The Vim modifier prefixes, matched ignoring case inside angle brackets.
const VIM_PREFIXES: [(char, Mods); 5] = [
    ('a', Mods::ALT),
    ('c', Mods::CTRL),
    ('d', Mods::SUPER),
    ('m', Mods::ALT),
    ('s', Mods::SHIFT),
];

/// The named keys, as written between angle brackets. The first name listed
/// for a key is the one it is formatted with.
const NAMED_KEYS: [(&str, KeyCode); 15] = [
    ("bs", KeyCode::Backspace),
    ("cr", KeyCode::Enter),
    ("del", KeyCode::Delete),
    ("down", KeyCode::Down),
    ("end", KeyCode::End),
    ("esc", KeyCode::Escape),
    ("home", KeyCode::Home),
    ("insert", KeyCode::Insert),
    ("left", KeyCode::Left),
    ("pagedown", KeyCode::PageDown),
    ("pageup", KeyCode::PageUp),
    ("right", KeyCode::Right),
    ("space", KeyCode::Char(' ')),
    ("tab", KeyCode::Tab),
    ("up", KeyCode::Up),
];

/// Other spellings of named keys, accepted when parsing but never written.
const NAME_ALIASES: [(&str, KeyCode); 9] = [
    ("backspace", KeyCode::Backspace),
    ("delete", KeyCode::Delete),
    ("enter", KeyCode::Enter),
    ("escape", KeyCode::Escape),
    ("next", KeyCode::PageDown),
    ("prior", KeyCode::PageUp),
    ("return", KeyCode::Enter),
    ("lt", KeyCode::Char('<')),
    ("ins", KeyCode::Insert),
];

/// The Emacs names written bare, matched only as the whole rest of a token
/// and with their case exactly as listed. `DEL` is Backspace, as in Emacs.
const BARE_NAMES: [(&str, KeyCode); 5] = [
    ("DEL", KeyCode::Backspace),
    ("ESC", KeyCode::Escape),
    ("RET", KeyCode::Enter),
    ("SPC", KeyCode::Char(' ')),
    ("TAB", KeyCode::Tab),
];

/// The highest function key the notation names (`<f24>`).
const MAX_FUNCTION_KEY: u8 = 24;

/// The prefix of a key written by its code point, as in `<U+3000>`, matched
/// ignoring case.
const CODE_POINT_PREFIX: &str = "u+";

/// The fewest hex digits a code point is written with.
const CODE_POINT_DIGITS: usize = 4;

/// The radix code points are written in.
const HEX: u32 = 16;

/// The byte length of a modifier prefix: a letter and a dash.
const PREFIX_LEN: usize = 2;

// ========================================================================
// Data Structures
// ========================================================================

/// Keys pressed one after another, such as `C-x C-s`.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq)]
pub struct KeySequence(Vec<Key>);

/// A token that is not valid key notation.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
#[error("{reason} in key notation {token:?}")]
#[non_exhaustive]
pub struct NotationError {
    /// What is wrong with it.
    pub reason: NotationReason,
    /// The token that could not be read.
    pub token: String,
}

/// What is wrong with a token of key notation.
#[derive(Clone, Copy, Debug, Eq, Error, Hash, PartialEq)]
#[non_exhaustive]
pub enum NotationReason {
    /// Nothing was written.
    #[error("no key given")]
    Empty,
    /// Modifiers were written with no key after them, as in `C-`.
    #[error("no key after the modifiers")]
    MissingKey,
    /// More than one character where one key was expected, as in `ab`.
    #[error("more than one key; separate keys with spaces")]
    MultipleChars,
    /// An angle-bracketed name that names no key, as in `<nope>`.
    #[error("no key has this name")]
    UnknownName,
}

// ========================================================================
// Key Implementations
// ========================================================================

impl fmt::Display for Key {
    /// Writes the key in its canonical form: `C-S-f`, `M-?`, `S-<tab>`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (letter, modifier) in MODIFIER_PREFIXES {
            if self.mods.contains(modifier) {
                write!(f, "{letter}-")?;
            }
        }
        match self.code {
            KeyCode::Char(' ') => f.write_str("<space>"),
            KeyCode::Char(c) if c.is_whitespace() || c.is_control() => {
                write!(
                    f,
                    "<U+{:0width$X}>",
                    u32::from(c),
                    width = CODE_POINT_DIGITS
                )
            }
            KeyCode::Char(c) => write!(f, "{c}"),
            KeyCode::F(n) => write!(f, "<f{n}>"),
            KeyCode::Backspace
            | KeyCode::Delete
            | KeyCode::Down
            | KeyCode::End
            | KeyCode::Enter
            | KeyCode::Escape
            | KeyCode::Home
            | KeyCode::Insert
            | KeyCode::Left
            | KeyCode::PageDown
            | KeyCode::PageUp
            | KeyCode::Right
            | KeyCode::Tab
            | KeyCode::Up => write!(f, "<{}>", name_of(self.code)),
        }
    }
}

impl FromStr for Key {
    type Err = NotationError;

    fn from_str(token: &str) -> Result<Self, Self::Err> {
        parse_key(token)
    }
}

// ========================================================================
// KeySequence Implementations
// ========================================================================

impl KeySequence {
    /// The sequence of `keys`, in order.
    pub fn new(keys: Vec<Key>) -> Self {
        Self(keys)
    }

    /// The keys, first pressed first.
    pub fn keys(&self) -> &[Key] {
        &self.0
    }
}

impl fmt::Display for KeySequence {
    /// Writes the keys in canonical spelling, separated by spaces.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, key) in self.0.iter().enumerate() {
            if index > 0 {
                f.write_str(" ")?;
            }
            write!(f, "{key}")?;
        }
        Ok(())
    }
}

impl FromStr for KeySequence {
    type Err = NotationError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        parse_sequence(text)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Reads a sequence of keys separated by whitespace, such as `C-x C-s`.
pub fn parse_sequence(text: &str) -> Result<KeySequence, NotationError> {
    let keys = text
        .split_whitespace()
        .map(parse_key)
        .collect::<Result<Vec<_>, _>>()?;
    if keys.is_empty() {
        return Err(error(NotationReason::Empty, text));
    }
    Ok(KeySequence(keys))
}

/// Reads one key, such as `C-x`, `<c-x>`, `G`, or `S-<tab>`.
pub fn parse_key(token: &str) -> Result<Key, NotationError> {
    if token.is_empty() {
        return Err(error(NotationReason::Empty, token));
    }
    let (mods, rest) = split_modifiers(token, &MODIFIER_PREFIXES, char::eq);
    if is_dangling_modifier(rest) {
        return Err(error(NotationReason::MissingKey, token));
    }
    let (inner_mods, code) = parse_code(rest).map_err(|reason| error(reason, token))?;
    Ok(Key::new(code, mods | inner_mods))
}

/// The modifiers `token` opens with, each one of `prefixes` matched by
/// `matches`, and the rest of it. A prefix counts only with a key after it,
/// so in `C--` the last `-` is the key.
fn split_modifiers<'a>(
    token: &'a str,
    prefixes: &[(char, Mods)],
    matches: impl Fn(&char, &char) -> bool,
) -> (Mods, &'a str) {
    let mut mods = Mods::NONE;
    let mut rest = token;
    loop {
        let mut chars = rest.chars();
        let (Some(letter), Some('-'), Some(_)) = (chars.next(), chars.next(), chars.next()) else {
            return (mods, rest);
        };
        let Some((_, modifier)) = prefixes.iter().find(|(prefix, _)| matches(prefix, &letter))
        else {
            return (mods, rest);
        };
        mods |= *modifier;
        rest = &rest[PREFIX_LEN..];
    }
}

/// Whether `rest` is a modifier prefix with nothing after it, as in `C-`.
fn is_dangling_modifier(rest: &str) -> bool {
    let mut chars = rest.chars();
    match (chars.next(), chars.next(), chars.next()) {
        (Some(letter), Some('-'), None) => MODIFIER_PREFIXES
            .iter()
            .any(|(prefix, _)| *prefix == letter),
        _ => false,
    }
}

/// The key `rest` names, and any Vim modifiers written inside its brackets:
/// one character, a bare Emacs name, or a bracketed name.
fn parse_code(rest: &str) -> Result<(Mods, KeyCode), NotationReason> {
    if let Some((_, code)) = BARE_NAMES.iter().find(|(bare, _)| *bare == rest) {
        return Ok((Mods::NONE, *code));
    }
    if let Some(inner) = rest.strip_prefix('<').and_then(|r| r.strip_suffix('>')) {
        return parse_bracketed(inner);
    }
    single_char(rest).map(|c| (Mods::NONE, KeyCode::Char(c)))
}

/// The key a bracketed `inner` names: a name (`esc`, `F5`) or Vim
/// modifiers and then a name or one character (`c-x`, `S-Tab`).
fn parse_bracketed(inner: &str) -> Result<(Mods, KeyCode), NotationReason> {
    if let Some(code) = parse_name(inner) {
        return Ok((Mods::NONE, code));
    }
    let ignoring_case = |prefix: &char, letter: &char| prefix.eq_ignore_ascii_case(letter);
    let (mods, rest) = split_modifiers(inner, &VIM_PREFIXES, ignoring_case);
    if mods.is_empty() {
        return Err(NotationReason::UnknownName);
    }
    if let Some(code) = parse_name(rest) {
        return Ok((mods, code));
    }
    match single_char(rest) {
        Ok(c) => Ok((mods, KeyCode::Char(c))),
        Err(_) => Err(NotationReason::UnknownName),
    }
}

/// The key `name` names, ignoring case: `esc`, `F5`, `PageUp`, `next`,
/// `U+3000`.
fn parse_name(name: &str) -> Option<KeyCode> {
    let lower = name.to_ascii_lowercase();
    if let Some(hex) = lower.strip_prefix(CODE_POINT_PREFIX) {
        if hex.is_empty() || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        return u32::from_str_radix(hex, HEX)
            .ok()
            .and_then(char::from_u32)
            .map(KeyCode::Char);
    }
    let mut known_names = NAMED_KEYS.iter().chain(NAME_ALIASES.iter());
    if let Some((_, code)) = known_names.find(|(known, _)| *known == lower) {
        return Some(*code);
    }
    lower
        .strip_prefix('f')
        .and_then(|digits| digits.parse::<u8>().ok())
        .filter(|n| (1..=MAX_FUNCTION_KEY).contains(n))
        .map(KeyCode::F)
}

/// The one character `text` is.
fn single_char(text: &str) -> Result<char, NotationReason> {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Ok(c),
        (Some(_), Some(_)) => Err(NotationReason::MultipleChars),
        (None, _) => Err(NotationReason::MissingKey),
    }
}

/// The name a named key is written with. Only called for keys in
/// [`NAMED_KEYS`], so the lookup always finds one.
fn name_of(code: KeyCode) -> &'static str {
    NAMED_KEYS
        .iter()
        .find(|(_, named)| *named == code)
        .map_or("?", |(name, _)| name)
}

/// The error for `token`, failing for `reason`.
fn error(reason: NotationReason, token: &str) -> NotationError {
    NotationError {
        reason,
        token: token.to_string(),
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn key(token: &str) -> Key {
        parse_key(token).unwrap_or_else(|err| panic!("{token:?}: {err}"))
    }

    #[test]
    fn test_parses_emacs_and_vim_spellings_to_the_same_key() {
        assert_eq!(parse_sequence("C-x"), parse_sequence("<c-x>"));
        assert_eq!(key("C-x"), key("<C-x>"));
        assert_eq!(key("S-<tab>"), key("<S-Tab>"));
        assert_eq!(key("M-<cr>"), key("<a-CR>"));
        assert_eq!(key("C-M-x"), key("<m-c-x>"));
        assert_eq!(key("s-a"), key("<d-a>"), "vim d- is super");
    }

    #[test]
    fn test_sequence_round_trips_through_display() {
        for text in [
            "g g",
            "C-x C-s",
            "<esc>",
            "C-M-S-s-<f24>",
            "C--",
            "<space> M-?",
            "C-x <U+0009>",
            "M-<U+3000>",
        ] {
            let sequence = parse_sequence(text).unwrap_or_else(|err| panic!("{err}"));
            assert_eq!(sequence.to_string(), text);
        }
        assert_eq!(
            parse_sequence("<c-x> <C-s>").map(|s| s.to_string()),
            Ok("C-x C-s".into())
        );
    }

    #[test]
    fn test_unknown_key_name_is_an_error_naming_the_token() {
        let error = parse_sequence("C-x <nope> y").unwrap_err();
        assert_eq!(error.token, "<nope>");
        assert_eq!(error.reason, NotationReason::UnknownName);
        assert!(error.to_string().contains("<nope>"));
        assert_eq!(
            parse_key("<x-a>").unwrap_err().reason,
            NotationReason::UnknownName
        );
        assert_eq!(
            parse_key("<f25>").unwrap_err().reason,
            NotationReason::UnknownName
        );
    }

    #[test]
    fn test_malformed_tokens_say_what_is_wrong() {
        assert_eq!(
            parse_sequence("   ").unwrap_err().reason,
            NotationReason::Empty
        );
        assert_eq!(
            parse_key("ab").unwrap_err().reason,
            NotationReason::MultipleChars
        );
        assert_eq!(
            parse_key("C-").unwrap_err().reason,
            NotationReason::MissingKey
        );
        assert_eq!(parse_key("C-M-").unwrap_err().token, "C-M-");
    }

    #[test]
    fn test_emacs_bare_names_parse_to_the_canonical_keys() {
        for (alias, canonical) in [("RET", "<cr>"), ("DEL", "<bs>"), ("C-SPC", "C-<space>")] {
            assert_eq!(key(alias).to_string(), canonical, "{alias}");
        }
        assert_eq!(
            key("<del>").code,
            KeyCode::Delete,
            "bracketed del is Delete"
        );
    }

    #[test]
    fn test_shift_is_normalized_the_way_key_new_does() {
        assert_eq!(key("S-g"), key("G"));
        assert_eq!(key("C-F").to_string(), "C-S-f");
        assert_eq!(key("<c-F>").to_string(), "C-S-f");
    }
}
