//! Text with ANSI escape sequences, as a program writes to a terminal,
//! read into styled [`Text`]: SGR sequences (`ESC [ ... m`) become the
//! styles of the spans after them, OSC 8 hyperlinks (`ESC ] 8 ; ; URL ST`)
//! become the links of the spans after them until an empty URL closes them,
//! and every other escape sequence is dropped. A malformed or unfinished
//! sequence is skipped; nothing of an escape is ever left in the text.

use std::sync::Arc;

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

/// The OSC command number of a hyperlink.
const OSC_HYPERLINK: &str = "8";

/// The SGR parameter that picks a 256-colour palette entry after 38 or 48.
const SGR_INDEXED: u16 = 5;

/// The SGR parameter that picks an RGB colour after 38 or 48.
const SGR_RGB: u16 = 2;

/// The bytes that open a private CSI's parameters (`ESC [ > 4 ; 2 m`),
/// which is not SGR even when it ends in `m`.
const PRIVATE_MARKERS: [char; 4] = ['<', '=', '>', '?'];

/// The sub-parameters after a colon RGB colour's 2 when a colour space id
/// comes before the channels (`38:2::255:0:0`).
const RGB_WITH_COLOUR_SPACE: usize = 4;

// ========================================================================
// Data Structures
// ========================================================================

/// What an escape sequence asks of the text after it.
enum Escape<'a> {
    /// An OSC 8 hyperlink to its URL, or the end of one when it is empty.
    Link(&'a str),
    /// Nothing: the sequence is dropped.
    Other,
    /// An SGR sequence with its parameters.
    Sgr(&'a str),
}

// ========================================================================
// Functions
// ========================================================================

/// `text` read into styled spans, as the module describes. Tabs and other
/// control characters are sanitized as [`sanitize`](super::sanitize) does.
pub fn parse_ansi(text: &str) -> Text {
    let options = SanitizeOptions::default();
    let mut spans = Vec::new();
    let mut style = Style::new();
    let mut link: Option<Arc<str>> = None;
    let mut column = 0;
    let mut rest = text;
    while !rest.is_empty() {
        let plain_end = rest.find(ESC).unwrap_or(rest.len());
        if plain_end > 0 {
            let (clean, end) = sanitize_from(&rest[..plain_end], column, options);
            column = end;
            let mut span = Span::styled(clean.into_owned(), style);
            span.link = link.clone();
            spans.push(span);
        }
        rest = &rest[plain_end..];
        if rest.is_empty() {
            break;
        }
        let (escape, after) = skip_escape(rest);
        match escape {
            Escape::Link(url) => link = link_target(url),
            Escape::Other => {}
            Escape::Sgr(params) => style = apply_sgr(style, params),
        }
        rest = after;
    }
    Text::from_spans(spans)
}

/// Skips the escape sequence `text` opens with; returns what it asks of
/// the text after it, and that text.
fn skip_escape(text: &str) -> (Escape<'_>, &str) {
    let body = &text[ESC.len_utf8()..];
    let mut chars = body.char_indices();
    match chars.next() {
        Some((_, '[')) => {
            let (sgr, rest) = skip_csi(&body[1..]);
            (sgr.map_or(Escape::Other, Escape::Sgr), rest)
        }
        Some((_, ']')) => {
            let (osc, rest) = skip_string(&body[1..]);
            (osc.and_then(hyperlink).unwrap_or(Escape::Other), rest)
        }
        Some((_, 'P' | '_' | '^' | 'X')) => (Escape::Other, skip_string(&body[1..]).1),
        Some((index, c)) => (Escape::Other, &body[index + c.len_utf8()..]),
        None => (Escape::Other, body),
    }
}

/// The hyperlink the OSC body `osc` (`8;params;URL`) sets, or `None` when
/// it is another OSC.
fn hyperlink(osc: &str) -> Option<Escape<'_>> {
    let mut fields = osc.splitn(3, ';');
    if fields.next() != Some(OSC_HYPERLINK) {
        return None;
    }
    let _params = fields.next()?;
    Some(Escape::Link(fields.next()?))
}

/// The link the spans after an OSC 8 with `url` carry: `None` for an empty
/// URL, which closes the link. Control characters are dropped from it.
fn link_target(url: &str) -> Option<Arc<str>> {
    let clean: String = url.chars().filter(|c| !c.is_control()).collect();
    (!clean.is_empty()).then(|| Arc::from(clean))
}

/// Skips a CSI sequence's parameters and final byte; returns its parameters
/// when the final byte is `m` and they are not private. A byte outside the
/// CSI ranges ends the malformed sequence there, leaving the byte as text.
fn skip_csi(text: &str) -> (Option<&str>, &str) {
    for (index, c) in text.char_indices() {
        match c {
            '\u{20}'..='\u{3f}' => {}
            'm' => {
                let params = &text[..index];
                let sgr = (!params.starts_with(PRIVATE_MARKERS)).then_some(params);
                return (sgr, &text[index + 1..]);
            }
            '\u{40}'..='\u{7e}' => return (None, &text[index + 1..]),
            _ => return (None, &text[index..]),
        }
    }
    (None, "")
}

/// Skips a string sequence (OSC, DCS) up to its BEL or `ESC \` terminator,
/// or to the end of the text when unterminated; returns its body when it
/// was terminated, and the text after it.
fn skip_string(text: &str) -> (Option<&str>, &str) {
    let mut chars = text.char_indices().peekable();
    while let Some((index, c)) = chars.next() {
        if c == BEL {
            return (Some(&text[..index]), &text[index + 1..]);
        }
        if c == ESC {
            let terminator = chars.peek().filter(|(_, next)| *next == '\\');
            return match terminator {
                Some((next, _)) => (Some(&text[..index]), &text[next + 1..]),
                None => (None, &text[index..]),
            };
        }
    }
    (None, "")
}

/// `style` changed by the SGR parameters `params` (`1;38;5;208`). Each
/// `;`-separated parameter is one code; a `:` inside it starts that code's
/// sub-parameters (`4:3`, `38:2::255:0:0`), which never act as codes.
fn apply_sgr(style: Style, params: &str) -> Style {
    if params.is_empty() {
        return Style::new();
    }
    let mut groups = params.split(';');
    let mut style = style;
    while let Some(group) = groups.next() {
        let (code, subs) = match group.split_once(':') {
            Some((code, subs)) => (parse_code(code), Some(subs)),
            None => (parse_code(group), None),
        };
        style = match code {
            0 => Style::new(),
            1 => style.with(Attributes::BOLD),
            2 => style.with(Attributes::DIM),
            3 => style.with(Attributes::ITALIC),
            4 => match subs.map(parse_code) {
                Some(kind) => {
                    underline_style(kind).map_or(style, |underline| Style { underline, ..style })
                }
                None => style.underlined(UnderlineStyle::Single),
            },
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
            38 => sgr_color(subs, &mut groups).map_or(style, |color| style.fg(color)),
            39 => Style { fg: None, ..style },
            40..=47 => style.bg(Color::Indexed((code - 40) as u8)),
            48 => sgr_color(subs, &mut groups).map_or(style, |color| style.bg(color)),
            49 => Style { bg: None, ..style },
            // An underline colour: `Style` has none, so its tail is read
            // only to keep it from acting as codes.
            58 => {
                sgr_color(subs, &mut groups);
                style
            }
            90..=97 => style.fg(Color::Indexed((code - 90 + 8) as u8)),
            100..=107 => style.bg(Color::Indexed((code - 100 + 8) as u8)),
            _ => style,
        };
    }
    style
}

/// One SGR parameter (or sub-parameter) as a number; empty or malformed
/// is 0, as terminals read it.
fn parse_code(param: &str) -> u16 {
    param.parse().unwrap_or(0)
}

/// The colour after 38, 48, or 58: from the code's sub-parameters `subs`
/// when it had any (`38:5:208`), otherwise read from the parameters after
/// it in `groups` (`38;5;208`).
fn sgr_color<'a>(subs: Option<&str>, groups: &mut impl Iterator<Item = &'a str>) -> Option<Color> {
    match subs {
        Some(subs) => colon_color(subs),
        None => {
            let mut codes = groups.map(parse_code);
            extended_color(codes.next()?, &mut codes)
        }
    }
}

/// The colour of a colon tail `subs` (`5:208`, `2:r:g:b`, or `2:cs:r:g:b`
/// with a colour space id, often empty, before the channels).
fn colon_color(subs: &str) -> Option<Color> {
    let (kind, rest) = subs.split_once(':')?;
    let kind = parse_code(kind);
    let channels = match kind == SGR_RGB && rest.split(':').count() >= RGB_WITH_COLOUR_SPACE {
        true => rest.split_once(':')?.1,
        false => rest,
    };
    extended_color(kind, &mut channels.split(':').map(parse_code))
}

/// The underline sub-parameter `kind` of `4:kind`: `Some(None)` for 0,
/// which turns the underline off, and `None` for an unknown kind.
fn underline_style(kind: u16) -> Option<Option<UnderlineStyle>> {
    match kind {
        0 => Some(None),
        1 => Some(Some(UnderlineStyle::Single)),
        2 => Some(Some(UnderlineStyle::Double)),
        3 => Some(Some(UnderlineStyle::Curly)),
        4 => Some(Some(UnderlineStyle::Dotted)),
        5 => Some(Some(UnderlineStyle::Dashed)),
        _ => None,
    }
}

/// The colour of a `38;5;n` or `38;2;r;g;b` tail of `kind` 5 or 2, its
/// index or channels read from `codes`.
fn extended_color(kind: u16, codes: &mut impl Iterator<Item = u16>) -> Option<Color> {
    let channel = |code: Option<u16>| code.and_then(|value| u8::try_from(value).ok());
    match kind {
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

    /// The style of the first span of `text` read as ANSI.
    fn first_style(text: &str) -> Style {
        parse_ansi(text).lines[0].spans[0].style
    }

    #[test]
    fn test_colon_underline_picks_its_style_and_sets_no_other_attribute() {
        let curly = Style::new().underlined(UnderlineStyle::Curly);
        assert_eq!(first_style("\x1b[4:3mx"), curly);
        assert_eq!(
            first_style("\x1b[4:2mx"),
            Style::new().underlined(UnderlineStyle::Double)
        );
        assert_eq!(
            first_style("\x1b[4:4mx"),
            Style::new().underlined(UnderlineStyle::Dotted)
        );
        assert_eq!(
            first_style("\x1b[4:5mx"),
            Style::new().underlined(UnderlineStyle::Dashed)
        );
        assert_eq!(
            first_style("\x1b[1;4:3;4:0mx"),
            Style::new().with(Attributes::BOLD)
        );
    }

    #[test]
    fn test_colon_colour_with_an_empty_colour_space_is_one_parameter() {
        let red = Style::new().fg(Color::Rgb(Rgb::new(255, 0, 0)));
        assert_eq!(first_style("\x1b[38:2::255:0:0mx"), red);
        assert_eq!(first_style("\x1b[38:2:255:0:0mx"), red);
        assert_eq!(
            first_style("\x1b[1;48:5:208mx"),
            Style::new().with(Attributes::BOLD).bg(Color::Indexed(208))
        );
    }

    #[test]
    fn test_underline_colour_tail_is_consumed_and_ignored() {
        let bold = Style::new().with(Attributes::BOLD);
        assert_eq!(first_style("\x1b[1;58;2;255;0;0mx"), bold);
        assert_eq!(first_style("\x1b[1;58;5;9mx"), bold);
        assert_eq!(first_style("\x1b[1;58:2::255:0:0mx"), bold);
        assert_eq!(first_style("\x1b[1;59mx"), bold);
    }

    #[test]
    fn test_private_csi_ending_in_m_is_not_sgr() {
        let text = parse_ansi("\x1b[1ma\x1b[>4;2mb\x1b[?1mc");
        assert_eq!(text.plain(), "abc");
        assert!(
            text.lines[0]
                .spans
                .iter()
                .all(|span| span.style == Style::new().with(Attributes::BOLD))
        );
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
    fn test_osc8_links_the_text_until_an_empty_url_closes_it() {
        let text =
            parse_ansi("a\x1b]8;id=1;https://a.example\x1b\\\x1b[1mlink\x1b]8;;\x07b\x1b]2;t\x07c");
        assert_eq!(text.plain(), "alinkbc");
        let spans = &text.lines[0].spans;
        let links: Vec<Option<&str>> = spans.iter().map(|span| span.link.as_deref()).collect();
        assert_eq!(links, [None, Some("https://a.example"), None, None]);
        assert_eq!(spans[1].style, Style::new().with(Attributes::BOLD));
    }

    #[test]
    fn test_osc8_url_loses_its_control_characters() {
        let text = parse_ansi("\x1b]8;;https://a\u{9b}.example\x07x");
        let link = text.lines[0].spans[0].link.as_deref();
        assert_eq!(link, Some("https://a.example"));
    }

    #[test]
    fn test_tabs_stop_at_the_line_column_across_styled_spans() {
        assert_eq!(parse_ansi("ab\x1b[1m\tc\nd").plain(), "ab  c\nd");
    }
}
