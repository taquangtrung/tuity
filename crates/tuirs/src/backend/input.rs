//! Terminal input as tuirs's own [`Input`]: [`InputReader`] reads
//! crossterm's events and translates them, so no crossterm type leaves
//! this module. Behind the `event-stream` feature, [`input_stream`] yields
//! the same inputs as an async stream.

#[cfg(feature = "event-stream")]
use std::pin::Pin;
#[cfg(feature = "event-stream")]
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

#[cfg(feature = "event-stream")]
use crossterm::event::EventStream;
use crossterm::event::{
    self, Event, KeyCode as CtKeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton,
    MouseEvent, MouseEventKind,
};
#[cfg(feature = "event-stream")]
use futures_core::Stream;
use tuirs_core::geometry::{Point, Size};
use tuirs_core::key::{Key, KeyCode, Mods};

use super::error::TerminalError;

// ========================================================================
// Constants
// ========================================================================

/// The modifiers crossterm reports and the tuirs modifier each becomes.
const MOD_MAP: [(KeyModifiers, Mods); 4] = [
    (KeyModifiers::ALT, Mods::ALT),
    (KeyModifiers::CONTROL, Mods::CTRL),
    (KeyModifiers::SHIFT, Mods::SHIFT),
    (KeyModifiers::SUPER, Mods::SUPER),
];

// ========================================================================
// Data Structures
// ========================================================================

/// One input from the terminal.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum Input {
    /// The terminal window gained focus.
    FocusGained,
    /// The terminal window lost focus.
    FocusLost,
    /// A key was pressed.
    Key(Key),
    /// Text was pasted, all of it at once.
    Paste(String),
    /// A pointer button was pressed or released.
    PointerButton(ButtonInput),
    /// The pointer moved, with or without a button held.
    PointerMoved(PointerMove),
    /// The terminal changed size.
    Resized(Size),
    /// The wheel turned.
    Wheel(WheelInput),
}

/// A pointer button pressed or released.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ButtonInput {
    /// The button.
    pub button: PointerButton,
    /// The modifiers held.
    pub mods: Mods,
    /// The cell under the pointer.
    pub position: Point,
    /// Pressed (`true`) or released.
    pub pressed: bool,
}

/// A pointer button.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum PointerButton {
    /// The primary button.
    Left,
    /// The wheel button.
    Middle,
    /// The secondary button.
    Right,
}

/// The pointer moving.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct PointerMove {
    /// The button held while moving (a drag), or `None`.
    pub button: Option<PointerButton>,
    /// The modifiers held.
    pub mods: Mods,
    /// The cell the pointer moved to.
    pub position: Point,
}

/// The wheel turning.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct WheelInput {
    /// The modifiers held.
    pub mods: Mods,
    /// The cell under the pointer.
    pub position: Point,
    /// The rows to scroll: positive scrolls toward the end.
    pub rows: i16,
}

/// Reads the terminal's input.
#[derive(Debug, Default)]
pub struct InputReader;

/// The terminal's input as an async stream of [`Input`]s.
#[cfg(feature = "event-stream")]
#[derive(Debug, Default)]
pub struct InputStream {
    /// crossterm's event stream.
    events: EventStream,
}

// ========================================================================
// InputReader Implementations
// ========================================================================

impl InputReader {
    /// A reader of the terminal's input.
    pub fn new() -> Self {
        Self
    }

    /// Blocks until an input arrives or `timeout` passes; `None` blocks
    /// without limit. Events tuirs does not report (key releases, the
    /// horizontal wheel) are skipped without ending the wait.
    pub fn read(&mut self, timeout: Option<Duration>) -> Result<Option<Input>, TerminalError> {
        let deadline = timeout.map(|timeout| Instant::now() + timeout);
        loop {
            if let Some(deadline) = deadline {
                let left = deadline.saturating_duration_since(Instant::now());
                if !event::poll(left)? {
                    return Ok(None);
                }
            }
            if let Some(input) = translate(event::read()?) {
                return Ok(Some(input));
            }
        }
    }

    /// Discards pending input (typeahead before a prompt).
    pub fn drain(&mut self) -> Result<(), TerminalError> {
        while event::poll(Duration::ZERO)? {
            event::read()?;
        }
        Ok(())
    }
}

// ========================================================================
// InputStream Implementations
// ========================================================================

#[cfg(feature = "event-stream")]
impl Stream for InputStream {
    type Item = Result<Input, TerminalError>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        loop {
            match Pin::new(&mut self.events).poll_next(cx) {
                Poll::Ready(Some(Ok(event))) => {
                    if let Some(input) = translate(event) {
                        return Poll::Ready(Some(Ok(input)));
                    }
                }
                Poll::Ready(Some(Err(error))) => return Poll::Ready(Some(Err(error.into()))),
                Poll::Ready(None) => return Poll::Ready(None),
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The terminal's input as an async stream.
#[cfg(feature = "event-stream")]
pub fn input_stream() -> InputStream {
    InputStream::default()
}

/// The tuirs input a crossterm event is, or `None` for one tuirs does not
/// report.
fn translate(event: Event) -> Option<Input> {
    match event {
        Event::FocusGained => Some(Input::FocusGained),
        Event::FocusLost => Some(Input::FocusLost),
        Event::Key(key) => translate_key(key).map(Input::Key),
        Event::Mouse(mouse) => translate_mouse(mouse),
        Event::Paste(text) => Some(Input::Paste(text)),
        Event::Resize(width, height) => Some(Input::Resized(Size::new(width, height))),
    }
}

/// The key a crossterm key press is; `None` for a release or repeat, or a
/// key tuirs has no code for.
fn translate_key(key: KeyEvent) -> Option<Key> {
    if key.kind != KeyEventKind::Press {
        return None;
    }
    let mut mods = translate_mods(key.modifiers);
    let code = match key.code {
        CtKeyCode::BackTab => {
            mods |= Mods::SHIFT;
            KeyCode::Tab
        }
        CtKeyCode::Backspace => KeyCode::Backspace,
        CtKeyCode::Char(c) => KeyCode::Char(c),
        CtKeyCode::Delete => KeyCode::Delete,
        CtKeyCode::Down => KeyCode::Down,
        CtKeyCode::End => KeyCode::End,
        CtKeyCode::Enter => KeyCode::Enter,
        CtKeyCode::Esc => KeyCode::Escape,
        CtKeyCode::F(n) => KeyCode::F(n),
        CtKeyCode::Home => KeyCode::Home,
        CtKeyCode::Insert => KeyCode::Insert,
        CtKeyCode::Left => KeyCode::Left,
        CtKeyCode::PageDown => KeyCode::PageDown,
        CtKeyCode::PageUp => KeyCode::PageUp,
        CtKeyCode::Right => KeyCode::Right,
        CtKeyCode::Tab => KeyCode::Tab,
        CtKeyCode::Up => KeyCode::Up,
        CtKeyCode::CapsLock
        | CtKeyCode::KeypadBegin
        | CtKeyCode::Media(_)
        | CtKeyCode::Menu
        | CtKeyCode::Modifier(_)
        | CtKeyCode::Null
        | CtKeyCode::NumLock
        | CtKeyCode::Pause
        | CtKeyCode::PrintScreen
        | CtKeyCode::ScrollLock => return None,
    };
    Some(Key::new(code, mods))
}

/// The tuirs input a crossterm mouse event is; `None` for the horizontal
/// wheel.
fn translate_mouse(mouse: MouseEvent) -> Option<Input> {
    let mods = translate_mods(mouse.modifiers);
    let position = Point::new(mouse.column, mouse.row);
    let button_input = |button: MouseButton, pressed: bool| {
        Input::PointerButton(ButtonInput {
            button: translate_button(button),
            mods,
            position,
            pressed,
        })
    };
    let moved = |button: Option<PointerButton>| {
        Input::PointerMoved(PointerMove {
            button,
            mods,
            position,
        })
    };
    let wheel = |rows: i16| {
        Input::Wheel(WheelInput {
            mods,
            position,
            rows,
        })
    };
    match mouse.kind {
        MouseEventKind::Down(button) => Some(button_input(button, true)),
        MouseEventKind::Drag(button) => Some(moved(Some(translate_button(button)))),
        MouseEventKind::Moved => Some(moved(None)),
        MouseEventKind::ScrollDown => Some(wheel(1)),
        MouseEventKind::ScrollLeft | MouseEventKind::ScrollRight => None,
        MouseEventKind::ScrollUp => Some(wheel(-1)),
        MouseEventKind::Up(button) => Some(button_input(button, false)),
    }
}

/// The tuirs button a crossterm button is.
fn translate_button(button: MouseButton) -> PointerButton {
    match button {
        MouseButton::Left => PointerButton::Left,
        MouseButton::Middle => PointerButton::Middle,
        MouseButton::Right => PointerButton::Right,
    }
}

/// The tuirs modifiers crossterm's are.
fn translate_mods(modifiers: KeyModifiers) -> Mods {
    MOD_MAP
        .iter()
        .filter(|(crossterm_mod, _)| modifiers.contains(*crossterm_mod))
        .fold(Mods::NONE, |mods, (_, tuirs_mod)| mods | *tuirs_mod)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crossterm::event::KeyEventState;

    use super::*;

    fn key_event(code: CtKeyCode, modifiers: KeyModifiers, kind: KeyEventKind) -> Event {
        Event::Key(KeyEvent {
            code,
            kind,
            modifiers,
            state: KeyEventState::NONE,
        })
    }

    fn mouse_event(kind: MouseEventKind, modifiers: KeyModifiers) -> Event {
        Event::Mouse(MouseEvent {
            column: 4,
            kind,
            modifiers,
            row: 7,
        })
    }

    #[test]
    fn test_key_release_and_repeat_kinds_are_not_reported_as_presses() {
        let press = key_event(
            CtKeyCode::Char('a'),
            KeyModifiers::NONE,
            KeyEventKind::Press,
        );
        assert_eq!(translate(press), Some(Input::Key(Key::char('a'))));
        for kind in [KeyEventKind::Release, KeyEventKind::Repeat] {
            let event = key_event(CtKeyCode::Char('a'), KeyModifiers::NONE, kind);
            assert_eq!(translate(event), None, "{kind:?}");
        }
    }

    #[test]
    fn test_keys_are_normalized_and_backtab_is_shift_tab() {
        let shifted = key_event(
            CtKeyCode::Char('F'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
            KeyEventKind::Press,
        );
        assert_eq!(
            translate(shifted),
            Some(Input::Key("C-S-f".parse().unwrap()))
        );
        let backtab = key_event(CtKeyCode::BackTab, KeyModifiers::SHIFT, KeyEventKind::Press);
        assert_eq!(
            translate(backtab),
            Some(Input::Key("S-<tab>".parse().unwrap()))
        );
    }

    #[test]
    fn test_sgr_mouse_drag_maps_to_pointer_moved_with_the_button_held() {
        let drag = mouse_event(MouseEventKind::Drag(MouseButton::Left), KeyModifiers::ALT);
        let expected = PointerMove {
            button: Some(PointerButton::Left),
            mods: Mods::ALT,
            position: Point::new(4, 7),
        };
        assert_eq!(translate(drag), Some(Input::PointerMoved(expected)));
        let hover = mouse_event(MouseEventKind::Moved, KeyModifiers::NONE);
        assert!(matches!(
            translate(hover),
            Some(Input::PointerMoved(PointerMove { button: None, .. }))
        ));
    }

    #[test]
    fn test_wheel_up_scrolls_back_and_horizontal_wheel_is_dropped() {
        let up = mouse_event(MouseEventKind::ScrollUp, KeyModifiers::NONE);
        assert!(matches!(
            translate(up),
            Some(Input::Wheel(WheelInput { rows: -1, .. }))
        ));
        let left = mouse_event(MouseEventKind::ScrollLeft, KeyModifiers::NONE);
        assert_eq!(translate(left), None);
    }

    #[test]
    fn test_bracketed_paste_arrives_as_one_paste_input() {
        let text = "line one\nline two\twith tab";
        assert_eq!(
            translate(Event::Paste(text.into())),
            Some(Input::Paste(text.into()))
        );
    }
}
