//! Property tests for the code that reads untrusted input: ANSI text, key
//! notation, hyperlink URLs, field edits, drawing strings into cells, and
//! fuzzy matching. Each property holds for any input, not only the
//! examples the unit tests pick.

use std::time::Instant;

use proptest::prelude::*;
use proptest::test_runner::Config;

use tuity::backend::{Screen, Surface};
use tuity::cell::{CellBuffer, CellWidth};
use tuity::geometry::{Rect, Size};
use tuity::key::{Key, KeyCode, KeySequence, Keymap, Mods, parse_key, parse_sequence};
use tuity::model::{Case, LineEdit, fuzzy};
use tuity::style::{ColorDepth, Style};
use tuity::text::parse_ansi;
use tuity::ui::{FocusTree, Frame, Overlay};

// ========================================================================
// Constants
// ========================================================================

/// The cases a fast property runs.
const CASES: u32 = 256;

/// The cases a property with large buffers runs.
const FEW_CASES: u32 = 64;

/// The pieces untrusted text is built from: escapes and their parts,
/// controls, C1 characters, separators, and clusters of several chars.
const PIECES: [&str; 34] = [
    "\x1b",
    "\x1b[",
    "\x1b]",
    "\x1b]8;;",
    "\x1b]8;id=1;",
    "\x1b\\",
    "\x07",
    "\x1bP",
    "\x1b_",
    "\u{9b}",
    "\u{9d}",
    "\u{85}",
    "\u{9c}",
    "\x7f",
    "\t",
    "\n",
    "\r",
    ";",
    ":",
    "m",
    "38",
    "48",
    "2",
    "5",
    "255",
    "<",
    "?",
    "\u{301}",
    "\u{200d}",
    "\u{1f468}",
    "\u{1f469}",
    "\u{1f1e6}",
    "\u{4e2d}",
    "https://a.example/x",
];

/// The longest text, in pieces, a strategy builds.
const MAX_PIECES: usize = 40;

/// The most operations one edit sequence runs.
const MAX_OPS: usize = 60;

/// What opens an OSC 8 hyperlink in the bytes a screen writes.
const OSC8_OPEN: &[u8] = b"\x1b]8;;";

/// What ends an OSC sequence (ST).
const ST: &[u8] = b"\x1b\\";

/// The highest function key the notation names.
const MAX_FUNCTION_KEY: u8 = 24;

/// The named keys a key strategy picks from, besides characters and
/// function keys.
const NAMED_CODES: [KeyCode; 14] = [
    KeyCode::Backspace,
    KeyCode::Delete,
    KeyCode::Down,
    KeyCode::End,
    KeyCode::Enter,
    KeyCode::Escape,
    KeyCode::Home,
    KeyCode::Insert,
    KeyCode::Left,
    KeyCode::PageDown,
    KeyCode::PageUp,
    KeyCode::Right,
    KeyCode::Tab,
    KeyCode::Up,
];

// ========================================================================
// Data Structures
// ========================================================================

/// One operation on a [`LineEdit`], with its arguments.
#[derive(Clone, Debug)]
enum EditOp {
    AddCountDigit(u32),
    CellsTo(usize),
    ChangeCase(u8),
    CopyRegion,
    DeleteBackward,
    DeleteForward,
    DropRegion,
    ExchangeMark,
    Insert(String),
    InsertNewline,
    JustOneSpace,
    Kill(usize, usize),
    KillToEnd,
    KillToStart,
    KillWordBackward,
    KillWordForward,
    MoveLeft(bool),
    MoveRight(bool),
    MoveTo(usize, bool),
    MoveToIndentation(bool),
    MoveWordLeft(bool),
    MoveWordRight(bool),
    OffsetAtCells(usize),
    Redo,
    SelectAll,
    SelectWordAt(usize),
    SetMark,
    SetSecret(bool),
    SetText(String),
    TransposeChars,
    TransposeWords,
    TypeChar(char),
    Undo,
    Yank,
    YankPop,
}

// ========================================================================
// Strategies
// ========================================================================

/// Text that mixes arbitrary characters with escape sequences, controls,
/// and multi-char clusters.
fn untrusted_text() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        any::<char>().prop_map(String::from),
        proptest::sample::select(&PIECES[..]).prop_map(String::from),
    ];
    proptest::collection::vec(piece, 0..MAX_PIECES).prop_map(|pieces| pieces.concat())
}

/// Text to draw: untrusted, or a few clusters that are often wide.
fn drawn_text() -> impl Strategy<Value = String> {
    prop_oneof![untrusted_text(), "[a\u{4e2d}\u{1f468}\u{301}]{0,4}"]
}

/// An offset anywhere from inside a short text to far past any text.
fn offset() -> impl Strategy<Value = usize> {
    prop_oneof![0..64usize, any::<usize>()]
}

/// Any key the notation can write: a character, a function key it names,
/// or a named key, with any modifiers.
fn notation_key() -> impl Strategy<Value = Key> {
    let code = prop_oneof![
        any::<char>().prop_map(KeyCode::Char),
        (1..=MAX_FUNCTION_KEY).prop_map(KeyCode::F),
        proptest::sample::select(&NAMED_CODES[..]),
    ];
    (code, any::<[bool; 4]>()).prop_map(|(code, held)| {
        let all = [Mods::CTRL, Mods::ALT, Mods::SHIFT, Mods::SUPER];
        let mods = all
            .into_iter()
            .zip(held)
            .filter(|(_, on)| *on)
            .fold(Mods::NONE, |mods, (modifier, _)| mods | modifier);
        Key::new(code, mods)
    })
}

/// An operation on a [`LineEdit`], with arbitrary arguments.
fn edit_op() -> impl Strategy<Value = EditOp> {
    prop_oneof![
        (0..10u32).prop_map(EditOp::AddCountDigit),
        offset().prop_map(EditOp::CellsTo),
        (0..3u8).prop_map(EditOp::ChangeCase),
        Just(EditOp::CopyRegion),
        Just(EditOp::DeleteBackward),
        Just(EditOp::DeleteForward),
        Just(EditOp::DropRegion),
        Just(EditOp::ExchangeMark),
        untrusted_text().prop_map(EditOp::Insert),
        Just(EditOp::InsertNewline),
        Just(EditOp::JustOneSpace),
        (offset(), offset()).prop_map(|(start, end)| EditOp::Kill(start, end)),
        Just(EditOp::KillToEnd),
        Just(EditOp::KillToStart),
        Just(EditOp::KillWordBackward),
        Just(EditOp::KillWordForward),
        any::<bool>().prop_map(EditOp::MoveLeft),
        any::<bool>().prop_map(EditOp::MoveRight),
        (offset(), any::<bool>()).prop_map(|(at, extend)| EditOp::MoveTo(at, extend)),
        any::<bool>().prop_map(EditOp::MoveToIndentation),
        any::<bool>().prop_map(EditOp::MoveWordLeft),
        any::<bool>().prop_map(EditOp::MoveWordRight),
        offset().prop_map(EditOp::OffsetAtCells),
        Just(EditOp::Redo),
        Just(EditOp::SelectAll),
        offset().prop_map(EditOp::SelectWordAt),
        Just(EditOp::SetMark),
        any::<bool>().prop_map(EditOp::SetSecret),
        untrusted_text().prop_map(EditOp::SetText),
        Just(EditOp::TransposeChars),
        Just(EditOp::TransposeWords),
        any::<char>().prop_map(EditOp::TypeChar),
        Just(EditOp::Undo),
        Just(EditOp::Yank),
        Just(EditOp::YankPop),
    ]
}

/// A buffer size: small, empty, or reaching up to `u16::MAX` columns on
/// a row or two.
fn buffer_size() -> impl Strategy<Value = Size> {
    prop_oneof![
        (0..40u16, 0..10u16).prop_map(|(width, height)| Size::new(width, height)),
        (u16::MAX - 1..=u16::MAX, 0..3u16).prop_map(|(width, height)| Size::new(width, height)),
    ]
}

/// A coordinate: small, near `u16::MAX`, or anywhere.
fn coordinate() -> impl Strategy<Value = u16> {
    prop_oneof![0..4u16, u16::MAX - 2..=u16::MAX, any::<u16>()]
}

/// A rect with any corner and size, near the edges of `u16` too.
fn area() -> impl Strategy<Value = Rect> {
    (coordinate(), coordinate(), coordinate(), 0..3u16)
        .prop_map(|(x, y, width, height)| Rect::new(x, y, width, height))
}

// ========================================================================
// Functions
// ========================================================================

/// The config of a property running `cases` cases, saving no failures to
/// files: a failure found is kept as a unit test instead.
fn config(cases: u32) -> Config {
    Config {
        cases,
        failure_persistence: None,
        ..Config::default()
    }
}

/// Runs `op` on `edit`, checking what it reads back is in range.
fn apply(edit: &mut LineEdit, op: EditOp) {
    match op {
        EditOp::AddCountDigit(digit) => edit.add_count_digit(digit),
        EditOp::CellsTo(at) => {
            edit.cells_to(at);
        }
        EditOp::ChangeCase(kind) => {
            let case = match kind {
                0 => Case::Capitalize,
                1 => Case::Lower,
                _ => Case::Upper,
            };
            edit.change_case(case);
        }
        EditOp::CopyRegion => {
            edit.copy_region();
        }
        EditOp::DeleteBackward => {
            edit.delete_backward();
        }
        EditOp::DeleteForward => {
            edit.delete_forward();
        }
        EditOp::DropRegion => {
            edit.drop_region();
        }
        EditOp::ExchangeMark => {
            edit.exchange_mark();
        }
        EditOp::Insert(text) => {
            edit.insert(&text);
        }
        EditOp::InsertNewline => {
            edit.insert_newline();
        }
        EditOp::JustOneSpace => {
            edit.just_one_space();
        }
        EditOp::Kill(start, end) => {
            edit.kill(start..end);
        }
        EditOp::KillToEnd => {
            edit.kill_to_end();
        }
        EditOp::KillToStart => {
            edit.kill_to_start();
        }
        EditOp::KillWordBackward => {
            edit.kill_word_backward();
        }
        EditOp::KillWordForward => {
            edit.kill_word_forward();
        }
        EditOp::MoveLeft(extend) => {
            edit.move_left(extend);
        }
        EditOp::MoveRight(extend) => {
            edit.move_right(extend);
        }
        EditOp::MoveTo(at, extend) => {
            edit.move_to(at, extend);
        }
        EditOp::MoveToIndentation(extend) => {
            edit.move_to_indentation(extend);
        }
        EditOp::MoveWordLeft(extend) => {
            edit.move_word_left(extend);
        }
        EditOp::MoveWordRight(extend) => {
            edit.move_word_right(extend);
        }
        EditOp::OffsetAtCells(cells) => {
            let offset = edit.offset_at_cells(cells);
            assert!(edit.text().is_char_boundary(offset));
        }
        EditOp::Redo => {
            edit.redo();
        }
        EditOp::SelectAll => {
            edit.select_all();
        }
        EditOp::SelectWordAt(at) => {
            edit.select_word_at(at);
        }
        EditOp::SetMark => {
            edit.set_mark();
        }
        EditOp::SetSecret(secret) => edit.set_secret(secret),
        EditOp::SetText(text) => edit.set_text(&text),
        EditOp::TransposeChars => {
            edit.transpose_chars();
        }
        EditOp::TransposeWords => {
            edit.transpose_words();
        }
        EditOp::TypeChar(c) => {
            edit.type_char(c);
        }
        EditOp::Undo => {
            edit.undo();
        }
        EditOp::Yank => {
            edit.yank();
        }
        EditOp::YankPop => {
            edit.yank_pop();
        }
    }
}

/// Checks that `edit`'s caret and selection lie on char boundaries within
/// its text, and the text holds no control character it leaves out.
fn assert_consistent(edit: &LineEdit, multiline: bool) {
    let text = edit.text();
    assert!(edit.caret() <= text.len());
    assert!(text.is_char_boundary(edit.caret()));
    if let Some(range) = edit.selection() {
        assert!(range.end <= text.len());
        assert!(text.is_char_boundary(range.start));
        assert!(text.is_char_boundary(range.end));
        assert!(edit.selected_text().is_some());
    }
    let kept = |c: char| !c.is_control() || (multiline && c == '\n');
    assert!(text.chars().all(kept), "control character in {text:?}");
}

/// Checks that every wide cell of `buffer` has its continuation to its
/// right and every continuation its wide cell to its left.
fn assert_no_dangling_halves(buffer: &CellBuffer) {
    for y in 0..buffer.size().height {
        let row = buffer.row(y);
        for (x, cell) in row.iter().enumerate() {
            match cell.width {
                CellWidth::Wide => {
                    let right = row.get(x + 1).map(|cell| cell.width);
                    assert_eq!(right, Some(CellWidth::Continuation), "wide at {x},{y}");
                }
                CellWidth::Continuation => {
                    let left = x.checked_sub(1).map(|x| row[x].width);
                    assert_eq!(left, Some(CellWidth::Wide), "continuation at {x},{y}");
                }
                CellWidth::Single => {}
            }
        }
    }
}

/// The OSC 8 targets in `bytes`, in order, an empty one for each close.
fn osc8_targets(bytes: &[u8]) -> Vec<&[u8]> {
    let mut targets = Vec::new();
    let mut rest = bytes;
    while let Some(start) = find(rest, OSC8_OPEN) {
        let body = &rest[start + OSC8_OPEN.len()..];
        let end = find(body, ST).expect("an OSC 8 without its terminator");
        targets.push(&body[..end]);
        rest = &body[end + ST.len()..];
    }
    targets
}

/// Where `needle` first occurs in `haystack`.
fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

// ========================================================================
// Properties
// ========================================================================

proptest! {
    #![proptest_config(config(CASES))]

    #[test]
    fn test_parse_ansi_leaves_no_control_characters(text in untrusted_text()) {
        let parsed = parse_ansi(&text);
        for span in parsed.lines.iter().flat_map(|line| &line.spans) {
            prop_assert!(
                !span.content.chars().any(char::is_control),
                "control character in span {:?}",
                span.content
            );
            if let Some(link) = &span.link {
                prop_assert!(!link.is_empty());
                prop_assert!(!link.chars().any(char::is_control), "control in link {link:?}");
            }
        }
    }

    #[test]
    fn test_parse_key_and_sequence_never_panic(text in untrusted_text()) {
        let _ = parse_key(&text);
        let _ = parse_sequence(&text);
        let mut keymap = Keymap::new();
        let _ = keymap.bind_notation(&text, 0u8);
        let _ = keymap.rebind_notation(&text, 1u8);
        let _ = keymap.unbind_notation(&text);
    }

    #[test]
    fn test_a_formatted_key_parses_back_to_itself(key in notation_key()) {
        let written = key.to_string();
        prop_assert_eq!(parse_key(&written), Ok(key), "written as {:?}", written);
    }

    #[test]
    fn test_a_formatted_sequence_parses_back_to_itself(
        keys in proptest::collection::vec(notation_key(), 1..4),
    ) {
        let sequence = KeySequence::new(keys);
        let written = sequence.to_string();
        prop_assert_eq!(parse_sequence(&written), Ok(sequence), "written as {:?}", written);
    }

    #[test]
    fn test_line_edit_keeps_its_caret_on_a_char_boundary(
        multiline in any::<bool>(),
        initial in untrusted_text(),
        ops in proptest::collection::vec(edit_op(), 0..MAX_OPS),
    ) {
        let mut edit = match multiline {
            true => LineEdit::multiline(&initial),
            false => LineEdit::with_text(&initial),
        };
        assert_consistent(&edit, multiline);
        for op in ops {
            apply(&mut edit, op);
            assert_consistent(&edit, multiline);
        }
    }

    #[test]
    fn test_fuzzy_positions_are_ascending_char_indices(
        query in untrusted_text(),
        text in untrusted_text(),
    ) {
        let Some(found) = fuzzy::score(&query, &text) else {
            return Ok(());
        };
        let chars = text.chars().count();
        prop_assert!(found.positions.windows(2).all(|pair| pair[0] < pair[1]));
        prop_assert!(found.positions.iter().all(|&position| position < chars));
    }
}

proptest! {
    #![proptest_config(config(FEW_CASES))]

    #[test]
    fn test_hyperlinks_carry_no_controls_and_always_close(
        rows in proptest::collection::vec(
            (untrusted_text(), proptest::option::of(untrusted_text())),
            1..4,
        ),
    ) {
        let width = 12;
        let height = u16::try_from(rows.len()).expect("a few rows");
        let size = Size::new(width, height);
        let mut screen = Screen::new(Vec::new(), size, ColorDepth::TrueColor);
        let buffer = screen.begin_frame(height);
        for (y, (text, url)) in (0..).zip(&rows) {
            let style = match url {
                Some(url) => Style::new().link(buffer.insert_link(url)),
                None => Style::new(),
            };
            buffer.set_str(Rect::new(0, y, width, 1), text, style);
        }
        screen.present().expect("writing to a Vec cannot fail");
        let mut open = false;
        for target in osc8_targets(screen.writer()) {
            let target = String::from_utf8_lossy(target);
            prop_assert!(!target.chars().any(char::is_control), "control in {target:?}");
            prop_assert!(!target.contains('\u{fffd}'), "invalid UTF-8 in {target:?}");
            prop_assert!(target.is_empty() || !open, "{target:?} opened inside a link");
            open = !target.is_empty();
        }
        prop_assert!(!open, "a hyperlink left open");
    }

    #[test]
    fn test_drawing_a_string_leaves_no_dangling_wide_half(
        size in buffer_size(),
        draws in proptest::collection::vec((area(), drawn_text(), any::<bool>()), 1..4),
    ) {
        let mut base = CellBuffer::new(size);
        let mut overlay = Overlay::default();
        let mut focus = FocusTree::new();
        let mut frame = Frame::new(&mut base, &mut overlay, &mut focus, Instant::now());
        for (area, text, on_top) in &draws {
            match on_top {
                true => frame.overlay(|frame| frame.draw_str(*area, text, Style::new())),
                false => frame.draw_str(*area, text, Style::new()),
            };
        }
        frame.finish();
        assert_no_dangling_halves(&base);
        for (area, text, _) in &draws {
            base.set_str(*area, text, Style::new());
        }
        assert_no_dangling_halves(&base);
    }

    #[test]
    fn test_set_str_near_the_right_edge_leaves_no_dangling_wide_half(
        size in buffer_size(),
        from_right in 0..4u16,
        y in 0..3u16,
        width in coordinate(),
        text in drawn_text(),
    ) {
        let mut buffer = CellBuffer::new(size);
        let x = size.width.saturating_sub(from_right);
        buffer.set_str(Rect::new(x, y, width, 1), &text, Style::new());
        assert_no_dangling_halves(&buffer);
    }
}
