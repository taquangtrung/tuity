//! Text with ANSI escape sequences, as a program writes to a terminal,
//! read into styled [`Text`]: SGR sequences (`ESC [ ... m`) become the
//! styles of the spans after them, and every other escape sequence is
//! dropped. A malformed or unfinished sequence is skipped; nothing of an
//! escape is ever left in the text.

use super::sanitize::{SanitizeOptions, sanitize_from};
use super::styled::{Span, Text};
use crate::style::{Attributes, Color, Rgb, Style, UnderlineStyle};

// ========================================================================
// Constants
// ========================================================================

/// The escape character that opens every sequence.
const ESC: char = '\u{1b}';

/// The bell, which may end an OSC sequence.
const BEL: char = '\u{7}';

/// The SGR parameter that picks a 256-colour palette entry after 38 or 48.
const SGR_INDEXED: u16 = 5;

/// The SGR parameter that picks an RGB colour after 38 or 48.
const SGR_RGB: u16 = 2;

// ========================================================================
// Functions
// ========================================================================

/// `text` read into styled spans, as the module describes. Tabs and other
/// control characters are sanitized as [`sanitize`](super::sanitize) does.
pub fn parse_ansi(text: &str) -> Text {
    let options = SanitizeOptions::default();
    let mut spans = Vec::new();
    let mut style = Style::new();
    let mut column = 0;
    let mut rest = text;
    while !rest.is_empty() {
        let plain_end = rest.find(ESC).unwrap_or(rest.len());
        if plain_end > 0 {
            let (clean, end) = sanitize_from(&rest[..plain_end], column, options);
            column = end;
            spans.push(Span::styled(clean.into_owned(), style));
        }
        rest = &rest[plain_end..];
        if rest.is_empty() {
            break;
        }
        let (sgr, after) = skip_escape(rest);
        if let Some(params) = sgr {
            style = apply_sgr(style, params);
        }
        rest = after;
    }
    Text::from_spans(spans)
}

/// Skips the escape sequence `text` opens with; returns its SGR parameters
/// when it is an SGR sequence, and the text after it.
fn skip_escape(text: &str) -> (Option<&str>, &str) {
    let body = &text[ESC.len_utf8()..];
    let mut chars = body.char_indices();
    match chars.next() {
        Some((_, '[')) => skip_csi(&body[1..]),
        Some((_, ']')) => (None, skip_string(&body[1..])),
        Some((_, 'P' | '_' | '^' | 'X')) => (None, skip_string(&body[1..])),
        Some((index, c)) => (None, &body[index + c.len_utf8()..]),
        None => (None, body),
    }
}

/// Skips a CSI sequence's parameters and final byte; returns its parameters
/// when the final byte is `m`. A byte outside the CSI ranges ends the
/// malformed sequence there, leaving the byte as text.
fn skip_csi(text: &str) -> (Option<&str>, &str) {
    for (index, c) in text.char_indices() {
        match c {
            '\u{20}'..='\u{3f}' => {}
            'm' => return (Some(&text[..index]), &text[index + 1..]),
            '\u{40}'..='\u{7e}' => return (None, &text[index + 1..]),
            _ => return (None, &text[index..]),
        }
    }
    (None, "")
}

/// Skips a string sequence (OSC, DCS) up to its BEL or `ESC \` terminator,
/// or to the end of the text when unterminated.
fn skip_string(text: &str) -> &str {
    let mut chars = text.char_indices().peekable();
    while let Some((index, c)) = chars.next() {
        if c == BEL {
            return &text[index + 1..];
        }
        if c == ESC {
            let terminator = chars.peek().filter(|(_, next)| *next == '\\');
            return match terminator {
                Some((next, _)) => &text[next + 1..],
                None => &text[index..],
            };
        }
    }
    ""
}

/// `style` changed by the SGR parameters `params` (`1;38;5;208`).
fn apply_sgr(style: Style, params: &str) -> Style {
    let mut codes = params
        .split([';', ':'])
        .map(|param| param.parse::<u16>().unwrap_or(0))
        .peekable();
    if codes.peek().is_none() {
        return Style::new();
    }
    let mut style = style;
    while let Some(code) = codes.next() {
        style = match code {
            0 => Style::new(),
            1 => style.with(Attributes::BOLD),
            2 => style.with(Attributes::DIM),
            3 => style.with(Attributes::ITALIC),
            4 => style.underlined(UnderlineStyle::Single),
            7 => style.with(Attributes::REVERSED),
            8 => style.with(Attributes::HIDDEN),
            9 => style.with(Attributes::STRIKE),
            21 => style.underlined(UnderlineStyle::Double),
            22 => without(style, Attributes::BOLD | Attributes::DIM),
            23 => without(style, Attributes::ITALIC),
            24 => Style {
                underline: None,
                ..style
            },
            27 => without(style, Attributes::REVERSED),
            28 => without(style, Attributes::HIDDEN),
            29 => without(style, Attributes::STRIKE),
            30..=37 => style.fg(Color::Indexed((code - 30) as u8)),
            38 => extended_color(&mut codes).map_or(style, |color| style.fg(color)),
            39 => Style { fg: None, ..style },
            40..=47 => style.bg(Color::Indexed((code - 40) as u8)),
            48 => extended_color(&mut codes).map_or(style, |color| style.bg(color)),
            49 => Style { bg: None, ..style },
            90..=97 => style.fg(Color::Indexed((code - 90 + 8) as u8)),
            100..=107 => style.bg(Color::Indexed((code - 100 + 8) as u8)),
            _ => style,
        };
    }
    style
}

/// The colour of a `38;5;n` or `38;2;r;g;b` tail, read from `codes`.
fn extended_color(codes: &mut impl Iterator<Item = u16>) -> Option<Color> {
    let channel = |code: Option<u16>| code.and_then(|value| u8::try_from(value).ok());
    match codes.next()? {
        SGR_INDEXED => channel(codes.next()).map(Color::Indexed),
        SGR_RGB => {
            let (r, g, b) = (
                channel(codes.next())?,
                channel(codes.next())?,
                channel(codes.next())?,
            );
            Some(Color::Rgb(Rgb::new(r, g, b)))
        }
        _ => None,
    }
}

/// `style` with `attributes` taken out.
fn without(style: Style, attributes: Attributes) -> Style {
    Style {
        attributes: style.attributes.without(attributes),
        ..style
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sgr_sequence_becomes_a_styled_span_and_leaves_no_escape_text() {
        let text = parse_ansi("\x1b[31mred\x1b[0m plain");
        assert_eq!(text.plain(), "red plain");
        let spans = &text.lines[0].spans;
        assert_eq!(
            spans[0],
            Span::styled("red", Style::new().fg(Color::Indexed(1)))
        );
        assert_eq!(spans[1], Span::raw(" plain"));
    }

    #[test]
    fn test_extended_colours_and_attribute_resets() {
        let text = parse_ansi("\x1b[1;38;5;208;48;2;1;2;3mx\x1b[22my");
        let spans = &text.lines[0].spans;
        let orange_on = Style::new()
            .fg(Color::Indexed(208))
            .bg(Color::Rgb(Rgb::new(1, 2, 3)));
        assert_eq!(spans[0].style, orange_on.with(Attributes::BOLD));
        assert_eq!(spans[1].style, orange_on);
    }

    #[test]
    fn test_malformed_escape_is_skipped_without_panicking() {
        assert_eq!(parse_ansi("a\x1b[12").plain(), "a", "unfinished CSI");
        assert_eq!(parse_ansi("a\x1b").plain(), "a", "lone ESC at the end");
        assert_eq!(
            parse_ansi("a\x1b[1\x07b").plain(),
            "a\u{FFFD}b",
            "bad byte ends the CSI"
        );
        assert_eq!(parse_ansi("\x1b]0;title\x07x").plain(), "x", "OSC with BEL");
        assert_eq!(parse_ansi("\x1b]8;;url\x1b\\x\x1b[2Ky").plain(), "xy");
        assert_eq!(
            parse_ansi("\x1b[38;2;999mz").plain(),
            "z",
            "out-of-range colour"
        );
    }

    #[test]
    fn test_tabs_stop_at_the_line_column_across_styled_spans() {
        assert_eq!(parse_ansi("ab\x1b[1m\tc\nd").plain(), "ab  c\nd");
    }
}
