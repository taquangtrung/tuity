//! [`Checkbox`]: a box and a label that a click, or Enter or Space while it
//! has the keyboard, ticks or clears. It is controlled: it reports the
//! value a press asks for, and shows the value it is given.

use std::sync::Arc;

use crate::geometry::Rect;
use crate::key::Keymap;
use crate::style::{Role, Theme};
use crate::text::Line;

use super::actions::ActivateAction;
use super::bindings::Bindings;
use super::button::{ButtonResponse, activate_bindings, activation, rest_of};
use crate::backend::Input;
use crate::ui::{EventCx, Frame, Response, Widget, WidgetId};

// ========================================================================
// Constants
// ========================================================================

/// The box of a ticked checkbox.
const TICKED: &str = "[x] ";

/// The box of a clear checkbox.
const CLEAR: &str = "[ ] ";

/// The rows a checkbox takes.
const CHECKBOX_ROWS: usize = 1;

// ========================================================================
// Data Structures
// ========================================================================

/// A checkbox.
#[derive(Clone, Debug)]
pub struct Checkbox {
    /// Where it was last drawn.
    area: Rect,
    /// Whether it is ticked.
    checked: bool,
    /// Whether it has the keyboard.
    focused: bool,
    /// Its id.
    id: WidgetId,
    /// The app's keymap, or [`Checkbox::default_keymap`], and the
    /// sequence begun on it.
    keys: Bindings<ActivateAction>,
    /// What it says.
    label: Line,
}

/// What a checkbox did with an input.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum CheckboxResponse {
    /// The input was not for it.
    Ignored,
    /// It was pressed, asking to become this value.
    Toggled(bool),
    /// A key began a bound sequence and waits for the next, or gave one
    /// up.
    Used,
}

// ========================================================================
// Checkbox Implementations
// ========================================================================

impl Checkbox {
    /// A clear checkbox saying `label`.
    pub fn new(id: WidgetId, label: Line) -> Self {
        Self {
            area: Rect::default(),
            checked: false,
            focused: false,
            id,
            keys: Bindings::new(),
            label,
        }
    }

    /// The keys a checkbox binds unless given a keymap: Enter and Space to
    /// toggle. A copy, for the app to change and hand to
    /// [`Checkbox::keymap`].
    pub fn default_keymap() -> Keymap<ActivateAction> {
        activate_bindings()
    }

    /// This checkbox running the actions `keymap` binds instead of those of
    /// [`Checkbox::default_keymap`].
    #[must_use]
    pub fn keymap(mut self, keymap: Arc<Keymap<ActivateAction>>) -> Self {
        self.set_keymap(Some(keymap));
        self
    }

    /// Runs the actions `keymap` binds from now on, or those of
    /// [`Checkbox::default_keymap`] when `None`. A keymap other than the
    /// one the checkbox runs forgets any sequence begun on it.
    pub fn set_keymap(&mut self, keymap: Option<Arc<Keymap<ActivateAction>>>) {
        self.keys.set(keymap);
    }

    /// Whether it is ticked.
    pub fn checked(&self) -> bool {
        self.checked
    }

    /// Ticks or clears it.
    pub fn set_checked(&mut self, checked: bool) {
        self.checked = checked;
    }

    /// Changes what it says.
    pub fn set_label(&mut self, label: Line) {
        self.label = label;
    }
}

impl Widget for Checkbox {
    type Response = CheckboxResponse;
    type Output = ();

    fn id(&self) -> WidgetId {
        self.id
    }

    fn handle(&mut self, input: &Input, _cx: &mut EventCx<'_>) -> CheckboxResponse {
        match activation(input, self.area, self.focused, &mut self.keys) {
            ButtonResponse::Pressed => CheckboxResponse::Toggled(!self.checked),
            ButtonResponse::Used => CheckboxResponse::Used,
            ButtonResponse::Ignored => CheckboxResponse::Ignored,
        }
    }

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        self.area = area;
        frame.focus().register(self.id, area);
        let mark = match self.checked {
            true => TICKED,
            false => CLEAR,
        };
        let role = match self.focused {
            true => Role::Selection,
            false => Role::Accent,
        };
        let x = area.x + frame.draw_str(area, mark, theme.style(role));
        let mut label = self.label.clone();
        label.style = theme.style(Role::Text).patch(label.style);
        frame.draw_line(rest_of(area, x), &label);
    }

    fn measure(&self, _width: u16, _theme: &Theme) -> usize {
        CHECKBOX_ROWS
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
// CheckboxResponse Implementations
// ========================================================================

impl Response for CheckboxResponse {
    fn is_ignored(&self) -> bool {
        *self == Self::Ignored
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use crate::geometry::Size;

    use super::*;
    use crate::ui::{EventState, FocusTree};

    fn press(checkbox: &mut Checkbox, notation: &str) -> CheckboxResponse {
        let mut state = EventState::new(Instant::now(), Size::new(10, 1));
        let mut focus = FocusTree::new();
        let mut cx = EventCx::new(&mut state, &mut focus);
        checkbox.handle(&Input::Key(notation.parse().unwrap()), &mut cx)
    }

    #[test]
    fn test_a_rebound_toggle_key_toggles_and_an_unbound_space_is_left_unused() {
        let mut keymap = Checkbox::default_keymap();
        keymap.unbind_notation("<space>").unwrap();
        keymap.bind_notation("x", ActivateAction::Activate).unwrap();
        let label = Line::raw("Wrap");
        let mut checkbox = Checkbox::new(WidgetId::new("wrap"), label).keymap(Arc::new(keymap));
        checkbox.set_focused(true);
        assert_eq!(press(&mut checkbox, "<space>"), CheckboxResponse::Ignored);
        assert_eq!(press(&mut checkbox, "x"), CheckboxResponse::Toggled(true));
    }

    #[test]
    fn test_a_bound_sequence_toggles_and_losing_focus_forgets_its_start() {
        let mut keymap = Checkbox::default_keymap();
        keymap
            .bind_notation("g g", ActivateAction::Activate)
            .unwrap();
        let label = Line::raw("Wrap");
        let mut checkbox = Checkbox::new(WidgetId::new("wrap"), label).keymap(Arc::new(keymap));
        checkbox.set_focused(true);
        assert_eq!(press(&mut checkbox, "g"), CheckboxResponse::Used);
        assert_eq!(press(&mut checkbox, "g"), CheckboxResponse::Toggled(true));
        press(&mut checkbox, "g");
        checkbox.set_focused(false);
        checkbox.set_focused(true);
        assert_eq!(press(&mut checkbox, "g"), CheckboxResponse::Used);
    }
}
