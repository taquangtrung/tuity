//! [`App`]: an app described by a view. [`run_app`] runs one: on each
//! input it rebuilds the tree from the app's state, routes the input to
//! the widget it reaches, drops the tree, runs the callbacks the input
//! queued on the app, and hands a key nobody took to [`App::key`] and a
//! button to [`App::button`]; on each frame it rebuilds the tree and draws
//! it.
//!
//! [`ViewApp`] is that loop as an [`Application`], so a test, an async
//! app's own `Driver`, or an inline viewport drives a view app exactly as
//! it drives any other.

use std::fmt;
use std::time::Instant;

use crate::key::Key;
use crate::style::Theme;

use super::element::Element;
use super::inspector::Inspector;
use super::store::Store;
use crate::backend::TerminalError;
use crate::input::{ButtonInput, Input};
use crate::runtime::{RunOptions, Waker, run};
use crate::ui::{Application, Effect, EventCx, Frame, Response, Widget, WidgetId};
use crate::widgets::{ScreenSelection, ScreenSelectionResponse, WordRule};

// ========================================================================
// Constants
// ========================================================================

/// The id of a view app's selection of screen text.
const SCREEN_SELECTION: WidgetId = WidgetId::new("tuity.screen-selection");

// ========================================================================
// Data Structures
// ========================================================================

/// Work another thread hands the app: a closure run on its state, after
/// which the screen is drawn again.
pub type Update<A> = Box<dyn FnOnce(&mut A) + Send>;

/// An [`App`] and the store of its widgets, as an [`Application`].
pub struct ViewApp<A> {
    /// The app.
    app: A,
    /// What the inspector remembers.
    inspector: Inspector,
    /// The text selected off the screen, for an app that wants it.
    selection: ScreenSelection,
    /// Its widgets, by id.
    store: Store,
}

// ========================================================================
// Traits
// ========================================================================

/// An app described by a view of its state.
pub trait App: Sized + 'static {
    /// The screen, built from the app's state.
    fn view(&self) -> Element<'_, Self>;

    /// A key no element took: the app's keymap. Returns whether it used it.
    fn key(&mut self, _key: Key, _cx: &mut EventCx<'_>) -> bool {
        false
    }

    /// A press or release of a mouse button no element took, such as a right
    /// click to open a menu at. Returns whether it used it.
    fn button(&mut self, _button: &ButtonInput, _cx: &mut EventCx<'_>) -> bool {
        false
    }

    /// Whether a drag, a double click, or a triple click where no control
    /// uses it selects text off the screen and copies it, and what a double
    /// click takes for a word; `None` leaves such input alone.
    fn screen_selection(&self) -> Option<WordRule> {
        None
    }

    /// Whether to show, over the app, what its elements turned into: the one
    /// under the pointer and those around it with their sizes, what has the
    /// keyboard, and how long frames take. Turn it on by a key of your own
    /// while building an app; with
    /// [`MouseMode::AllMotion`](crate::backend::MouseMode::AllMotion) it
    /// follows the pointer, else its last press or drag.
    fn is_inspecting(&self) -> bool {
        false
    }

    /// Whether the app is done; asked after every input and update, since
    /// callbacks reach only the app's state.
    fn should_quit(&self) -> bool {
        false
    }

    /// The theme the app is drawn in.
    fn theme(&self) -> Theme {
        Theme::dark()
    }
}

// ========================================================================
// ViewApp Implementations
// ========================================================================

impl<A: App> ViewApp<A> {
    /// `app`, with no widgets yet.
    pub fn new(app: A) -> Self {
        Self {
            app,
            inspector: Inspector::default(),
            selection: ScreenSelection::new(SCREEN_SELECTION),
            store: Store::new(),
        }
    }

    /// The app.
    pub fn app(&self) -> &A {
        &self.app
    }

    /// The app, to change; draw again afterwards.
    pub fn app_mut(&mut self) -> &mut A {
        &mut self.app
    }

    /// The app, giving up its widgets.
    pub fn into_app(self) -> A {
        self.app
    }

    /// The store of its widgets.
    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Offers `input` to the selection of screen text when the app wants
    /// one, copying what a release selects. Returns whether it was used.
    fn select(&mut self, input: &Input, cx: &mut EventCx<'_>) -> bool {
        let Some(words) = self.app.screen_selection() else {
            return false;
        };
        self.selection.set_words(words);
        let response = self.selection.handle(input, cx);
        let used = !response.is_ignored();
        if let ScreenSelectionResponse::Selected(text) = response {
            cx.push(Effect::Copy(text));
        }
        used
    }
}

impl<A: App + Default> Default for ViewApp<A> {
    fn default() -> Self {
        Self::new(A::default())
    }
}

impl<A> fmt::Debug for ViewApp<A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ViewApp")
            .field("store", &self.store)
            .finish_non_exhaustive()
    }
}

impl<A: App> Application for ViewApp<A> {
    type Message = Update<A>;

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
        // A drag selecting text keeps the pointer until its release.
        if self.selection.is_selecting() && self.select(input, cx) {
            return;
        }
        let handled = {
            let root = self.app.view();
            self.store.sync(&root);
            self.store.handle(&root, input, cx)
        };
        if !handled.used {
            self.select(input, cx);
        } else if matches!(input, Input::PointerButton(_) | Input::Wheel(_)) {
            self.selection.clear();
        }
        let ran = !handled.calls.is_empty();
        handled.calls.run(&mut self.app);
        let app_used = match (handled.used, input) {
            (false, Input::Key(key)) => self.app.key(*key, cx),
            (false, Input::PointerButton(button)) => self.app.button(button, cx),
            _ => false,
        };
        let resized = matches!(input, Input::Resized(_));
        let inspected = matches!(input, Input::PointerButton(_) | Input::PointerMoved(_))
            && self.app.is_inspecting();
        if handled.used || ran || app_used || resized || inspected {
            cx.request_redraw();
        }
        if self.app.should_quit() {
            cx.quit();
        }
    }

    fn update(&mut self, update: Update<A>, cx: &mut EventCx<'_>) {
        update(&mut self.app);
        cx.request_redraw();
        if self.app.should_quit() {
            cx.quit();
        }
    }

    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        let started = Instant::now();
        if self.app.is_inspecting() {
            self.store.inspect();
        }
        let root = self.app.view();
        self.store.sync(&root);
        let area = frame.area();
        self.store.draw(&root, frame, area, theme);
        if self.app.screen_selection().is_some() {
            self.selection.draw(frame, area, theme);
        }
        if let Some((drawn, pointer)) = self.store.take_inspected() {
            self.inspector.draw(&drawn, pointer, frame, theme);
            self.inspector.time(started.elapsed());
        }
    }

    fn about_to_wait(&mut self, cx: &mut EventCx<'_>) -> Option<Instant> {
        let root = self.app.view();
        self.store.about_to_wait(&root, cx)
    }

    /// The rows the tree needs, for an inline viewport.
    fn measure(&self, width: u16) -> usize {
        let root = self.app.view();
        self.store.rows(&root, width, &self.app.theme())
    }

    fn theme(&self) -> Theme {
        self.app.theme()
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Runs the app `build` makes until it quits, and returns it. `build` is
/// given the [`Waker`] other threads hand [`Update`]s through.
pub fn run_app<A: App>(
    options: RunOptions,
    build: impl FnOnce(Waker<Update<A>>) -> A,
) -> Result<A, TerminalError> {
    run(options, |waker| ViewApp::new(build(waker))).map(ViewApp::into_app)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use crate::geometry::{Point, Size};
    use crate::key::KeyCode;
    use crate::text::Line;

    use super::*;
    use crate::testing::TreeWindow;
    use crate::view::controls::{button, checkbox, text_field};
    use crate::view::{column, layer, row, text};

    /// A field, a confirm dialog shown from the app's state, and a keymap.
    #[derive(Default)]
    struct Editor {
        confirming: bool,
        keys: Vec<char>,
        name: String,
        quit: bool,
        saved: bool,
    }

    impl App for Editor {
        fn view(&self) -> Element<'_, Self> {
            let dialog = row([
                button("Save")
                    .on_press(|app: &mut Self| {
                        app.saved = true;
                        app.confirming = false;
                    })
                    .into(),
                button("Cancel")
                    .on_press(|app: &mut Self| app.confirming = false)
                    .into(),
            ])
            .gap(1);
            column([
                text_field(&self.name)
                    .on_change(|app: &mut Self, name| app.name = name)
                    .into(),
                checkbox("Backup", false).into(),
            ])
            .overlay_if(
                self.confirming,
                layer(dialog.bordered("Save?"), Size::new(22, 3)).modal(),
            )
        }

        fn key(&mut self, key: Key, _cx: &mut EventCx<'_>) -> bool {
            match key.code {
                KeyCode::Char('q') => self.quit = true,
                KeyCode::Char(c) => self.keys.push(c),
                _ => return false,
            }
            true
        }

        fn should_quit(&self) -> bool {
            self.quit
        }
    }

    #[test]
    fn test_key_nobody_took_reaches_the_apps_key_handler() {
        let mut window = TreeWindow::new(Editor::default(), Size::new(30, 8));
        window.type_text("ab");
        assert_eq!(window.app().keys, ['a', 'b'], "nothing had the keyboard");
        window.key("<tab>").type_text("cd");
        assert_eq!(window.app().name, "cd");
        assert_eq!(window.app().keys, ['a', 'b'], "the field took them");
    }

    #[test]
    fn test_modal_layer_keeps_tab_inside_and_gives_the_focus_back_when_it_goes() {
        let mut window = TreeWindow::new(Editor::default(), Size::new(30, 8));
        window.key("<tab>").type_text("x");
        window.deliver(|app| app.confirming = true);
        assert!(window.find("Save?").is_some(), "{:?}", window.rows());
        window.key("<tab>").key("<tab>").key("<tab>");
        window.type_text("y");
        assert_eq!(window.app().name, "x", "Tab never left the dialog");
        window.click_on("Save");
        assert!(window.app().saved && !window.app().confirming);
        assert_eq!(window.find("Save?"), None);
        window.type_text("z");
        assert_eq!(window.app().name, "xz", "the field has the keyboard again");
    }

    #[test]
    fn test_measure_counts_controls_no_sync_has_made_yet() {
        let app = ViewApp::new(Editor::default());
        assert_eq!(app.measure(30), 2, "the field and the checkbox");
    }

    #[test]
    fn test_app_quits_once_a_key_or_callback_says_so() {
        let mut window = TreeWindow::new(Editor::default(), Size::new(30, 8));
        assert!(!window.should_quit());
        window.type_text("q");
        assert!(window.should_quit());
    }

    #[test]
    fn test_buttons_in_a_row_take_their_own_width_and_a_border_wraps_its_content() {
        let mut window = TreeWindow::new(Editor::default(), Size::new(30, 8));
        window.deliver(|app| app.confirming = true);
        let top = window.locate("Save?");
        let rows = window.rows();
        let inside = &rows[usize::from(top.y) + 1];
        assert!(inside.contains("│[ Save ] [ Cancel ]"), "{inside:?}");
    }

    /// A bordered button beside text in a row, its text selectable.
    struct Toolbar;

    impl App for Toolbar {
        fn view(&self) -> Element<'_, Self> {
            row([
                Element::from(button("Save").on_press(|_: &mut Self| {})).bordered(""),
                text(Line::raw("rest")),
            ])
        }

        fn screen_selection(&self) -> Option<WordRule> {
            Some(WordRule::Identifier)
        }
    }

    #[test]
    fn test_bordered_button_in_a_row_shows_its_whole_label() {
        let window = TreeWindow::new(Toolbar, Size::new(20, 3));
        assert!(
            window.rows()[1].starts_with("│[ Save ]│"),
            "{:?}",
            window.rows()
        );
    }

    #[test]
    fn test_drag_over_plain_text_copies_it_and_one_from_a_button_does_not() {
        let mut window = TreeWindow::new(Toolbar, Size::new(20, 3));
        let text = window.locate("rest");
        window.window().drag(text, Point::new(text.x + 3, text.y));
        assert_eq!(window.effects(), [Effect::Copy("rest".into())]);
        window.window().drag(text, Point::new(0, text.y));
        assert_eq!(window.effects().len(), 1, "the button takes no part of it");
        let save = window.locate("Save");
        window.window().drag(save, text);
        assert_eq!(window.effects(), []);
    }
}
