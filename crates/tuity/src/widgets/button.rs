//! [`Button`]: a label in brackets that a click, or Enter or Space while it
//! has the keyboard, presses.

use std::sync::{Arc, LazyLock};

use crate::geometry::Rect;
use crate::key::{Key, KeyCode, Keymap, Mods, Resolution};
use crate::style::{Role, Theme};
use crate::text::Line;

use super::actions::ActivateAction;
use super::bindings::Bindings;
use super::text_field::{left_press, saturate};
use crate::input::Input;
use crate::ui::{EventCx, Frame, Response, Widget, WidgetId};

// ========================================================================
// Constants
// ========================================================================

/// Drawn before the label.
const OPEN: &str = "[ ";

/// Drawn after the label.
const CLOSE: &str = " ]";

/// The rows a button takes.
const BUTTON_ROWS: usize = 1;

/// The keymap a button, checkbox, or closed select without one of its own
/// uses.
static DEFAULT_KEYMAP: LazyLock<Keymap<ActivateAction>> = LazyLock::new(activate_bindings);

// ========================================================================
// Data Structures
// ========================================================================

/// A button.
#[derive(Clone, Debug)]
pub struct Button {
    /// Where it was last drawn.
    area: Rect,
    /// Whether it can be pressed.
    enabled: bool,
    /// Whether it has the keyboard.
    focused: bool,
    /// Its id.
    id: WidgetId,
    /// The app's keymap, or [`Button::default_keymap`], and the sequence
    /// begun on it.
    keys: Bindings<ActivateAction>,
    /// What it says.
    label: Line,
}

/// What a button did with an input.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum ButtonResponse {
    /// The input was not for it.
    Ignored,
    /// It was pressed.
    Pressed,
    /// A key began a bound sequence and waits for the next, or gave one
    /// up.
    Used,
}

// ========================================================================
// Button Implementations
// ========================================================================

impl Button {
    /// An enabled button saying `label`.
    pub fn new(id: WidgetId, label: Line) -> Self {
        Self {
            area: Rect::default(),
            enabled: true,
            focused: false,
            id,
            keys: Bindings::new(),
            label,
        }
    }

    /// The keys a button binds unless given a keymap: Enter and Space to
    /// press. A copy, for the app to change and hand to [`Button::keymap`].
    pub fn default_keymap() -> Keymap<ActivateAction> {
        activate_bindings()
    }

    /// This button running the actions `keymap` binds instead of those of
    /// [`Button::default_keymap`].
    #[must_use]
    pub fn keymap(mut self, keymap: Arc<Keymap<ActivateAction>>) -> Self {
        self.set_keymap(Some(keymap));
        self
    }

    /// Runs the actions `keymap` binds from now on, or those of
    /// [`Button::default_keymap`] when `None`. A keymap other than the one
    /// the button runs forgets any sequence begun on it.
    pub fn set_keymap(&mut self, keymap: Option<Arc<Keymap<ActivateAction>>>) {
        self.keys.set(keymap);
    }

    /// Changes what it says.
    pub fn set_label(&mut self, label: Line) {
        self.label = label;
    }

    /// Lets it be pressed, or not.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// The columns it takes on one row.
    pub fn width(&self) -> u16 {
        saturate(OPEN.len() + self.label.width() + CLOSE.len())
    }
}

impl Widget for Button {
    type Response = ButtonResponse;
    type Output = ();

    fn id(&self) -> WidgetId {
        self.id
    }

    fn handle(&mut self, input: &Input, _cx: &mut EventCx<'_>) -> ButtonResponse {
        match self.enabled {
            true => activation(input, self.area, self.focused, &mut self.keys),
            false => ButtonResponse::Ignored,
        }
    }

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        self.area = area;
        if self.enabled {
            frame.focus().register(self.id, area);
        }
        let role = match (self.enabled, self.focused) {
            (false, _) => Role::Disabled,
            (true, true) => Role::Selection,
            (true, false) => Role::Accent,
        };
        let style = theme.style(role);
        let mut label = self.label.clone();
        label.style = style.patch(label.style);
        let mut x = area.x;
        x += frame.draw_str(area, OPEN, style);
        x += frame.draw_line(rest_of(area, x), &label);
        frame.draw_str(rest_of(area, x), CLOSE, style);
    }

    fn measure(&self, _width: u16, _theme: &Theme) -> usize {
        BUTTON_ROWS
    }

    fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
        self.keys.set_focused(focused);
    }

    fn is_focused(&self) -> bool {
        self.focused
    }
}

// ========================================================================
// ButtonResponse Implementations
// ========================================================================

impl Response for ButtonResponse {
    fn is_ignored(&self) -> bool {
        *self == Self::Ignored
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The part of `area`'s top row from column `x` on.
pub(super) fn rest_of(area: Rect, x: u16) -> Rect {
    Rect::new(
        x,
        area.y,
        area.right().saturating_sub(x),
        area.height.min(1),
    )
}

/// The keys that press a button, checkbox, or closed select unless it is
/// given a keymap: Enter and Space.
pub(super) fn activate_bindings() -> Keymap<ActivateAction> {
    Keymap::from_iter([
        (
            Key::new(KeyCode::Enter, Mods::NONE),
            ActivateAction::Activate,
        ),
        (Key::char(' '), ActivateAction::Activate),
    ])
}

/// What `input` does to a button, checkbox, or closed select drawn at
/// `area`: a left press inside it presses it, and so, while it is
/// `focused`, does a key or sequence `keys` binds to
/// [`ActivateAction::Activate`]; a key beginning or giving up a sequence is
/// used.
pub(super) fn activation(
    input: &Input,
    area: Rect,
    focused: bool,
    keys: &mut Bindings<ActivateAction>,
) -> ButtonResponse {
    match input {
        Input::Key(key) if focused => match keys.press(&DEFAULT_KEYMAP, *key).resolution {
            Resolution::Matched(ActivateAction::Activate) => ButtonResponse::Pressed,
            Resolution::Cancelled | Resolution::Pending => ButtonResponse::Used,
            Resolution::NoMatch => ButtonResponse::Ignored,
        },
        Input::PointerButton(button) if left_press(button, area).is_some() => {
            ButtonResponse::Pressed
        }
        _ => ButtonResponse::Ignored,
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use std::time::Instant;

    use crate::cell::CellBuffer;
    use crate::geometry::{Point, Size};
    use crate::style::{Color, Style};

    use super::*;
    use crate::testing::draw_widget;
    use crate::ui::{EventState, FocusTree, Overlay};

    #[test]
    fn test_a_button_with_no_rows_draws_nothing() {
        let mut button = Button::new(WidgetId::new("go"), Line::raw("Go"));
        let mut buffer = CellBuffer::new(Size::new(8, 2));
        let (mut overlay, mut focus) = (Overlay::new(), FocusTree::new());
        let mut frame = Frame::new(&mut buffer, &mut overlay, &mut focus, Instant::now());
        button.draw(&mut frame, Rect::new(0, 1, 8, 0), &Theme::default());
        frame.finish();
        assert_eq!(buffer.row_text(1).trim(), "");
    }

    #[test]
    fn test_label_is_drawn_in_brackets_and_its_width_counts_them() {
        let mut button = Button::new(WidgetId::new("ok"), Line::raw("OK"));
        assert_eq!(button.width(), 6);
        let buffer = draw_widget(&mut button, Size::new(10, 1), &Theme::dark());
        assert_eq!(buffer.row_text(0).trim_end(), "[ OK ]");
    }

    #[test]
    fn test_disabled_button_is_drawn_in_the_disabled_style() {
        let mut button = Button::new(WidgetId::new("ok"), Line::raw("OK"));
        button.set_enabled(false);
        let theme = Theme::dark().with_style(Role::Disabled, Style::new().fg(Color::Indexed(9)));
        let buffer = draw_widget(&mut button, Size::new(10, 1), &theme);
        let cell = buffer.get(Point::new(2, 0)).expect("in the buffer");
        assert_eq!(cell.style, theme.style(Role::Disabled));
    }

    fn press(button: &mut Button, notation: &str) -> ButtonResponse {
        let mut state = EventState::new(Instant::now(), Size::new(10, 1));
        let mut focus = FocusTree::new();
        let mut cx = EventCx::new(&mut state, &mut focus);
        button.handle(&Input::Key(notation.parse().unwrap()), &mut cx)
    }

    #[test]
    fn test_a_rebound_activation_key_presses_and_frees_the_old_keys() {
        let mut keymap = Button::default_keymap();
        keymap
            .rebind_notation("C-x", ActivateAction::Activate)
            .unwrap();
        let mut button = Button::new(WidgetId::new("ok"), Line::raw("OK")).keymap(Arc::new(keymap));
        button.set_focused(true);
        assert_eq!(press(&mut button, "<cr>"), ButtonResponse::Ignored);
        assert_eq!(press(&mut button, "<space>"), ButtonResponse::Ignored);
        assert_eq!(press(&mut button, "C-x"), ButtonResponse::Pressed);
    }

    #[test]
    fn test_an_unbound_space_is_left_unused_and_enter_still_presses() {
        let mut keymap = Button::default_keymap();
        keymap.unbind_notation("<space>").unwrap();
        let mut button = Button::new(WidgetId::new("ok"), Line::raw("OK")).keymap(Arc::new(keymap));
        button.set_focused(true);
        assert_eq!(press(&mut button, "<space>"), ButtonResponse::Ignored);
        assert_eq!(press(&mut button, "<cr>"), ButtonResponse::Pressed);
    }

    #[test]
    fn test_a_bound_sequence_presses_and_losing_focus_forgets_its_start() {
        let mut keymap = Button::default_keymap();
        keymap
            .bind_notation("g g", ActivateAction::Activate)
            .unwrap();
        let mut button = Button::new(WidgetId::new("ok"), Line::raw("OK")).keymap(Arc::new(keymap));
        button.set_focused(true);
        assert_eq!(press(&mut button, "g"), ButtonResponse::Used);
        assert_eq!(press(&mut button, "g"), ButtonResponse::Pressed);
        press(&mut button, "g");
        button.set_focused(false);
        button.set_focused(true);
        assert_eq!(press(&mut button, "g"), ButtonResponse::Used);
    }
}
