//! [`text_area`]: a [`TextArea`] editing one of the app's texts.

use std::sync::Arc;
use std::time::Instant;

use crate::geometry::Rect;
use crate::key::{KeyCode, Keymap};
use crate::style::Theme;
#[cfg(feature = "syntax-core")]
use crate::text::SyntaxHighlighter;

use super::forward_to_widget;
use crate::input::Input;
use crate::ui::{EventCx, Frame, Widget, WidgetId};
use crate::view::{Callback, Calls, Control, Element};
use crate::widgets::{EditAction, Suggest, SuggestResponse, TextArea, TextResponse, Trigger};

// ========================================================================
// Constants
// ========================================================================

/// The child index of the suggestions' id under the text area's.
const SUGGEST_CHILD: usize = 0;

/// The rows a text area grows to unless told otherwise.
const DEFAULT_MAX_ROWS: u16 = 5;

// ========================================================================
// Data Structures
// ========================================================================

/// A multi-line text area element.
#[derive(Debug)]
pub struct TextAreaControl<'a, A> {
    /// What highlights the text, and the language it is in, if set.
    #[cfg(feature = "syntax-core")]
    highlighting: Option<(Arc<SyntaxHighlighter>, &'a str)>,
    /// The app's keymap, or `None` for the text area's own.
    keymap: Option<Arc<Keymap<EditAction>>>,
    /// The rows it grows to before it scrolls.
    max_rows: u16,
    /// What an edit runs, with the new text.
    on_change: Option<Callback<A, String>>,
    /// What a plain Enter runs, in place of a newline.
    on_submit: Option<Callback<A, ()>>,
    /// The hint shown while the text is empty.
    placeholder: &'a str,
    /// What is suggested while a word is typed.
    triggers: &'a [Trigger<'a>],
    /// The app's text.
    value: &'a str,
    /// The app's count of changes to the text.
    version: u64,
}

/// The widget a [`text_area`] keeps: the text area and the version of
/// the app's text it last took.
#[derive(Debug)]
pub struct TextAreaState {
    /// The widget.
    area: TextArea,
    /// The suggestions at its caret.
    suggest: Suggest,
    /// The version it last took.
    version: Option<u64>,
}

// ========================================================================
// TextAreaControl Implementations
// ========================================================================

impl<'a, A> TextAreaControl<'a, A> {
    /// Runs `apply` on the app with the text after each edit.
    #[must_use]
    pub fn on_change(mut self, apply: impl Fn(&mut A, String) + 'static) -> Self {
        self.on_change = Some(Callback::new(apply));
        self
    }

    /// Runs `apply` on the app on a plain Enter, which then inserts no
    /// newline; a pasted text still brings its own.
    #[must_use]
    pub fn on_submit(mut self, apply: impl Fn(&mut A) + 'static) -> Self {
        self.on_submit = Some(Callback::new(move |app: &mut A, ()| apply(app)));
        self
    }

    /// Highlights the text as `language` with `highlighter`, as
    /// [`TextArea::highlight`] does.
    #[cfg(feature = "syntax-core")]
    #[must_use]
    pub fn highlight(mut self, highlighter: Arc<SyntaxHighlighter>, language: &'a str) -> Self {
        self.highlighting = Some((highlighter, language));
        self
    }

    /// Runs the actions `keymap` binds in place of
    /// [`TextArea::default_keymap`]; a key bound to
    /// [`EditAction::Submit`] runs [`on_submit`](Self::on_submit).
    #[must_use]
    pub fn keymap(mut self, keymap: Arc<Keymap<EditAction>>) -> Self {
        self.keymap = Some(keymap);
        self
    }

    /// Grows to `rows` rows before scrolling.
    #[must_use]
    pub fn max_rows(mut self, rows: u16) -> Self {
        self.max_rows = rows;
        self
    }

    /// Shows `hint` in [`Role::Placeholder`](crate::style::Role::Placeholder)
    /// while the text is empty.
    #[must_use]
    pub fn placeholder(mut self, hint: &'a str) -> Self {
        self.placeholder = hint;
        self
    }

    /// Offers what `triggers` hold at the caret while a word starting with
    /// one's mark is typed; while they show, Up and Down move among them,
    /// Tab and Enter take one, and Escape closes them.
    #[must_use]
    pub fn suggest(mut self, triggers: &'a [Trigger<'a>]) -> Self {
        self.triggers = triggers;
        self
    }
}

impl<A: 'static> Control<A> for TextAreaControl<'_, A> {
    type Widget = TextAreaState;

    fn create(&self, id: WidgetId) -> TextAreaState {
        TextAreaState {
            area: TextArea::new(id)
                .max_rows(self.max_rows)
                .placeholder(self.placeholder),
            suggest: Suggest::new(id.child(SUGGEST_CHILD)),
            version: None,
        }
    }

    /// Takes the rows it grows to, the placeholder, the keymap, and the
    /// highlighting, and compares the text only when the app's version moved.
    fn sync(&self, widget: &mut TextAreaState) {
        widget.area.set_max_rows(self.max_rows);
        widget.area.set_placeholder(self.placeholder);
        widget.area.set_keymap(self.keymap.clone());
        #[cfg(feature = "syntax-core")]
        widget.area.set_highlighting(self.highlighting.clone());
        if widget.version != Some(self.version) {
            widget.version = Some(self.version);
            if widget.area.value() != self.value {
                widget.area.set_value(self.value);
                widget.suggest.close();
            }
        }
    }

    fn handle(
        &self,
        widget: &mut TextAreaState,
        input: &Input,
        cx: &mut EventCx<'_>,
        calls: &mut Calls<A>,
    ) -> bool {
        match widget.suggest.handle(input) {
            SuggestResponse::Accepted(taken) => {
                widget.area.replace(taken.range, &taken.text);
                calls.report(self.on_change.as_ref(), widget.area.value().to_owned());
                return true;
            }
            SuggestResponse::Used => return true,
            SuggestResponse::Ignored => {}
        }
        let submits =
            matches!(input, Input::Key(key) if key.code == KeyCode::Enter && key.mods.is_empty());
        // A submit can type the keys of a sequence it broke off; the app
        // hears of the new text before the submit, or a later sync would
        // undo it.
        if submits && widget.area.is_focused() && self.on_submit.is_some() {
            if widget.area.type_pending() {
                calls.report(self.on_change.as_ref(), widget.area.value().to_owned());
            }
            calls.report(self.on_submit.as_ref(), ());
            return true;
        }
        let response = widget.area.handle(input, cx);
        if response != TextResponse::Ignored {
            let (text, caret) = (widget.area.value(), widget.area.caret());
            widget.suggest.update(text, caret, self.triggers);
        }
        let typed = response == TextResponse::Submitted && widget.area.value() != self.value;
        if response == TextResponse::Changed || typed {
            calls.report(self.on_change.as_ref(), widget.area.value().to_owned());
        }
        if response == TextResponse::Submitted {
            calls.report(self.on_submit.as_ref(), ());
        }
        response != TextResponse::Ignored
    }

    forward_to_widget!();
}

impl<'a, A: 'static> From<TextAreaControl<'a, A>> for Element<'a, A> {
    fn from(control: TextAreaControl<'a, A>) -> Self {
        Element::control(control)
    }
}

// ========================================================================
// TextAreaState Implementations
// ========================================================================

impl Widget for TextAreaState {
    type Response = TextResponse;
    type Output = ();

    fn id(&self) -> WidgetId {
        self.area.id()
    }

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) -> TextResponse {
        self.area.handle(input, cx)
    }

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        self.area.draw(frame, area, theme);
        if let Some(caret) = self.area.caret_cell() {
            self.suggest.draw(frame, caret, self.area.id(), theme);
        }
    }

    fn measure(&self, width: u16, theme: &Theme) -> usize {
        self.area.measure(width, theme)
    }

    fn set_focused(&mut self, focused: bool) {
        self.area.set_focused(focused);
        if !focused {
            self.suggest.close();
        }
    }

    fn is_focused(&self) -> bool {
        self.area.is_focused()
    }

    fn about_to_wait(&mut self, cx: &mut EventCx<'_>) -> Option<Instant> {
        self.area.about_to_wait(cx)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// A text area showing `value`, whose `version` the app changes whenever
/// it changes the text, so a rebuild compares a number, not the text.
pub fn text_area<A>(value: &str, version: u64) -> TextAreaControl<'_, A> {
    TextAreaControl {
        #[cfg(feature = "syntax-core")]
        highlighting: None,
        keymap: None,
        max_rows: DEFAULT_MAX_ROWS,
        on_change: None,
        on_submit: None,
        placeholder: "",
        triggers: &[],
        value,
        version,
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use std::sync::LazyLock;

    use crate::geometry::Size;
    use crate::text::Line;

    use super::*;
    use crate::testing::TreeWindow;
    use crate::view::controls::button;
    use crate::view::{App, column, text};
    use crate::widgets::Suggestion;

    /// Four lines in an area of the app's height, and a line below it.
    struct Growing {
        max_rows: u16,
    }

    impl App for Growing {
        fn view(&self) -> Element<'_, Self> {
            column([
                text_area("1\n2\n3\n4", 0).max_rows(self.max_rows).into(),
                text(Line::raw("end")),
            ])
        }
    }

    #[derive(Default)]
    struct Notes {
        hint: &'static str,
        text: String,
        version: u64,
    }

    impl App for Notes {
        fn view(&self) -> Element<'_, Self> {
            text_area(&self.text, self.version)
                .placeholder(self.hint)
                .on_change(|app: &mut Self, text| {
                    app.text = text;
                    app.version += 1;
                })
                .into()
        }
    }

    /// A chat box offering commands, recording each text sent.
    struct Chat {
        sent: Vec<String>,
        text: String,
        triggers: Vec<Trigger<'static>>,
        version: u64,
    }

    impl Chat {
        fn new() -> Self {
            static COMMANDS: LazyLock<Vec<Suggestion>> = LazyLock::new(|| {
                vec![
                    Suggestion::new("/clear").detail("forget the talk"),
                    Suggestion::new("/help").detail("say what there is"),
                ]
            });
            Self {
                sent: Vec::new(),
                text: String::new(),
                triggers: vec![Trigger::new('/', &COMMANDS).at_start()],
                version: 0,
            }
        }
    }

    impl App for Chat {
        fn view(&self) -> Element<'_, Self> {
            text_area(&self.text, self.version)
                .suggest(&self.triggers)
                .on_change(|app: &mut Self, text| {
                    app.text = text;
                    app.version += 1;
                })
                .on_submit(|app: &mut Self| {
                    app.sent.push(std::mem::take(&mut app.text));
                    app.version += 1;
                })
                .into()
        }
    }

    /// An area binding `j k` and Control-s to submit, recording each text
    /// submitted.
    struct Composer {
        keymap: Arc<Keymap<EditAction>>,
        sent: Vec<String>,
        text: String,
        version: u64,
    }

    impl Composer {
        fn new() -> Self {
            let mut keymap = TextArea::default_keymap();
            keymap.bind_notation("j k", EditAction::SelectAll).unwrap();
            keymap.bind_notation("C-s", EditAction::Submit).unwrap();
            Self {
                keymap: Arc::new(keymap),
                sent: Vec::new(),
                text: String::new(),
                version: 0,
            }
        }
    }

    impl App for Composer {
        fn view(&self) -> Element<'_, Self> {
            text_area(&self.text, self.version)
                .keymap(Arc::clone(&self.keymap))
                .on_change(|app: &mut Self, text| {
                    app.text = text;
                    app.version += 1;
                })
                .on_submit(|app: &mut Self| app.sent.push(app.text.clone()))
                .into()
        }
    }

    #[test]
    fn test_a_failed_sequence_reaches_the_app_before_a_bound_submit() {
        let mut window = TreeWindow::new(Composer::new(), Size::new(20, 3));
        window.key("<tab>").type_text("a").key("j").key("C-s");
        assert_eq!(window.app().sent, ["aj"]);
        assert_eq!(window.rows()[0], "aj", "the next sync keeps the j");
    }

    #[test]
    fn test_a_failed_sequence_reaches_the_app_before_a_plain_enter_submit() {
        let mut window = TreeWindow::new(Composer::new(), Size::new(20, 3));
        window.key("<tab>").type_text("a").key("j").key("RET");
        assert_eq!(window.app().sent, ["aj"]);
        window.type_text("b");
        assert_eq!(window.app().text, "ajb", "no j is left waiting");
    }

    #[test]
    fn test_typing_mid_text_keeps_the_caret_and_a_new_version_replaces_the_text() {
        let mut window = TreeWindow::new(Notes::default(), Size::new(20, 3));
        window
            .key("<tab>")
            .type_text("ac")
            .key("<left>")
            .type_text("b");
        assert_eq!(window.app().text, "abc", "the caret stayed between edits");
        window.deliver(|app| {
            app.text = String::from("reset");
            app.version += 1;
        });
        assert_eq!(window.rows()[0], "reset");
    }

    #[test]
    fn test_changing_max_rows_resizes_the_area() {
        let mut window = TreeWindow::new(Growing { max_rows: 2 }, Size::new(10, 6));
        assert_eq!(window.locate("end").y, 2);
        window.deliver(|app| app.max_rows = 4);
        assert_eq!(window.locate("end").y, 4);
    }

    #[test]
    fn test_a_changed_placeholder_is_shown_on_the_next_rebuild() {
        let notes = Notes {
            hint: "Write",
            ..Notes::default()
        };
        let mut window = TreeWindow::new(notes, Size::new(10, 2));
        assert_eq!(window.rows()[0], "Write");
        window.deliver(|app| app.hint = "Reply");
        assert_eq!(window.rows()[0], "Reply");
    }

    #[test]
    fn test_enter_takes_a_suggestion_first_and_then_submits() {
        let mut window = TreeWindow::new(Chat::new(), Size::new(40, 6));
        window.key("<tab>").type_text("/h");
        assert!(window.find("say what there is").is_some());
        assert_eq!(window.find("/clear"), None);
        window.key("RET");
        assert_eq!(window.app().text, "/help ");
        assert!(window.app().sent.is_empty());
        window.key("RET");
        assert_eq!(window.app().sent, ["/help "]);
    }

    #[test]
    fn test_a_click_takes_the_suggestion_under_it() {
        let mut window = TreeWindow::new(Chat::new(), Size::new(40, 6));
        window.key("<tab>").type_text("/").click_on("/help");
        assert_eq!(window.app().text, "/help ");
        assert_eq!(window.find("/clear"), None, "they closed");
    }

    /// A chat box above a button its suggestions cover.
    struct Covering(Chat);

    impl App for Covering {
        fn view(&self) -> Element<'_, Self> {
            column([
                text_area(&self.0.text, self.0.version)
                    .suggest(&self.0.triggers)
                    .on_change(|app: &mut Self, text| {
                        app.0.text = text;
                        app.0.version += 1;
                    })
                    .into(),
                button("a wide button").into(),
            ])
        }
    }

    #[test]
    fn test_a_click_on_a_suggestion_leaves_the_keyboard_with_the_editor() {
        let mut window = TreeWindow::new(Covering(Chat::new()), Size::new(40, 6));
        window.key("<tab>").type_text("/").click_on("/clear");
        window.type_text("now");
        assert_eq!(window.app().0.text, "/clear now");
    }

    #[test]
    fn test_text_the_app_replaces_closes_the_suggestions() {
        let mut window = TreeWindow::new(Chat::new(), Size::new(40, 6));
        window.key("<tab>").type_text("/cl");
        window.deliver(|app| {
            app.text.clear();
            app.version += 1;
        });
        assert_eq!(window.find("/clear"), None);
        window.key("RET");
        assert_eq!(window.app().sent, [""], "nothing left to take");
    }
}
