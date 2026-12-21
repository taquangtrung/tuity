//! [`text_field`]: a [`TextField`] editing one of the app's strings.

use std::sync::Arc;

use crate::key::Keymap;

use super::forward_to_widget;
use crate::backend::Input;
use crate::ui::{EventCx, Widget, WidgetId};
use crate::view::{Callback, Calls, Control, Element};
use crate::widgets::{EditAction, TextField, TextResponse};

// ========================================================================
// Data Structures
// ========================================================================

/// A one-line text field element.
#[derive(Debug)]
pub struct TextFieldControl<'a, A> {
    /// The app's keymap, or `None` for the field's own.
    keymap: Option<Arc<Keymap<EditAction>>>,
    /// Whether it shows a dot per character.
    masked: bool,
    /// What an edit runs, with the new text.
    on_change: Option<Callback<A, String>>,
    /// What Enter runs.
    on_submit: Option<Callback<A, ()>>,
    /// The hint shown while the text is empty.
    placeholder: &'a str,
    /// The app's text.
    value: &'a str,
}

// ========================================================================
// TextFieldControl Implementations
// ========================================================================

impl<'a, A> TextFieldControl<'a, A> {
    /// Runs `apply` on the app with the text after each edit.
    #[must_use]
    pub fn on_change(mut self, apply: impl Fn(&mut A, String) + 'static) -> Self {
        self.on_change = Some(Callback::new(apply));
        self
    }

    /// Runs `apply` on the app when Enter is pressed in the field.
    #[must_use]
    pub fn on_submit(mut self, apply: impl Fn(&mut A) + 'static) -> Self {
        self.on_submit = Some(Callback::new(move |app: &mut A, ()| apply(app)));
        self
    }

    /// Shows `hint` in [`Role::Placeholder`](crate::style::Role::Placeholder) while
    /// the text is empty.
    #[must_use]
    pub fn placeholder(mut self, hint: &'a str) -> Self {
        self.placeholder = hint;
        self
    }

    /// Runs the actions `keymap` binds in place of
    /// [`TextField::default_keymap`].
    #[must_use]
    pub fn keymap(mut self, keymap: Arc<Keymap<EditAction>>) -> Self {
        self.keymap = Some(keymap);
        self
    }

    /// Shows a dot per character, for a password.
    #[must_use]
    pub fn masked(mut self) -> Self {
        self.masked = true;
        self
    }
}

impl<A: 'static> Control<A> for TextFieldControl<'_, A> {
    type Widget = TextField;

    fn create(&self, id: WidgetId) -> TextField {
        TextField::new(id)
            .masked(self.masked)
            .placeholder(self.placeholder)
    }

    /// Takes the app's text only when it differs, so the caret stays put
    /// while the app follows the edits, whether it is masked, its
    /// placeholder, and the keymap.
    fn sync(&self, widget: &mut TextField) {
        widget.set_masked(self.masked);
        widget.set_placeholder(self.placeholder);
        widget.set_keymap(self.keymap.clone());
        if widget.value() != self.value {
            widget.set_value(self.value);
        }
    }

    fn handle(
        &self,
        widget: &mut TextField,
        input: &Input,
        cx: &mut EventCx<'_>,
        calls: &mut Calls<A>,
    ) -> bool {
        let response = widget.handle(input, cx);
        // A submit can type the keys of a sequence it broke off; the app
        // hears of the new text before the submit, or the next sync would
        // undo it.
        if response == TextResponse::Changed || widget.value() != self.value {
            calls.report(self.on_change.as_ref(), widget.value().to_owned());
        }
        if response == TextResponse::Submitted {
            calls.report(self.on_submit.as_ref(), ());
        }
        response != TextResponse::Ignored
    }

    forward_to_widget!();
}

impl<'a, A: 'static> From<TextFieldControl<'a, A>> for Element<'a, A> {
    fn from(control: TextFieldControl<'a, A>) -> Self {
        Element::control(control)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// A text field showing `value`.
pub fn text_field<A>(value: &str) -> TextFieldControl<'_, A> {
    TextFieldControl {
        keymap: None,
        masked: false,
        on_change: None,
        on_submit: None,
        placeholder: "",
        value,
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use crate::geometry::Size;

    use super::*;
    use crate::testing::TreeWindow;
    use crate::view::App;

    /// A password field with a toggle to show it.
    #[derive(Default)]
    struct Login {
        password: String,
        shown: bool,
    }

    impl App for Login {
        fn view(&self) -> Element<'_, Self> {
            let field =
                text_field(&self.password).on_change(|app: &mut Self, value| app.password = value);
            match self.shown {
                true => field.into(),
                false => field.masked().into(),
            }
        }
    }

    #[derive(Default)]
    struct Search {
        query: String,
        searches: Vec<String>,
    }

    impl App for Search {
        fn view(&self) -> Element<'_, Self> {
            text_field(&self.query)
                .placeholder("Find")
                .on_change(|app: &mut Self, query| app.query = query)
                .on_submit(|app: &mut Self| {
                    let query = std::mem::take(&mut app.query);
                    app.searches.push(query);
                })
                .into()
        }
    }

    /// A field binding `j k`, recording each value submitted.
    struct Prompt {
        keymap: Arc<Keymap<EditAction>>,
        sent: Vec<String>,
        value: String,
    }

    impl Prompt {
        fn new() -> Self {
            let mut keymap = TextField::default_keymap();
            keymap.bind_notation("j k", EditAction::SelectAll).unwrap();
            Self {
                keymap: Arc::new(keymap),
                sent: Vec::new(),
                value: String::new(),
            }
        }
    }

    impl App for Prompt {
        fn view(&self) -> Element<'_, Self> {
            text_field(&self.value)
                .keymap(Arc::clone(&self.keymap))
                .on_change(|app: &mut Self, value| app.value = value)
                .on_submit(|app: &mut Self| app.sent.push(app.value.clone()))
                .into()
        }
    }

    #[test]
    fn test_a_failed_sequence_reaches_the_app_before_the_submit() {
        let mut window = TreeWindow::new(Prompt::new(), Size::new(20, 1));
        window.key("<tab>").type_text("a").key("j").key("RET");
        assert_eq!(window.app().sent, ["aj"]);
        assert_eq!(window.app().value, "aj");
        assert_eq!(window.rows()[0], "aj", "the next sync keeps the j");
    }

    #[test]
    fn test_edits_reach_the_app_and_the_apps_change_wins() {
        let mut window = TreeWindow::new(Search::default(), Size::new(20, 1));
        window.key("<tab>").type_text("rust");
        assert_eq!(window.app().query, "rust");
        window.key("RET");
        assert_eq!(window.app().searches, ["rust"]);
        assert_eq!(window.rows()[0], "Find", "the app cleared it");
        window.type_text("x");
        assert_eq!(window.app().query, "x");
    }

    #[test]
    fn test_toggling_masked_shows_and_hides_the_text() {
        let mut window = TreeWindow::new(Login::default(), Size::new(10, 1));
        window.key("<tab>").type_text("pw");
        assert_eq!(window.rows()[0], "\u{2022}\u{2022}");
        window.deliver(|app| app.shown = true);
        assert_eq!(window.rows()[0], "pw");
        window.deliver(|app| app.shown = false);
        assert_eq!(window.rows()[0], "\u{2022}\u{2022}");
    }
}
