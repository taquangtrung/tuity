//! [`TreeWindow`]: a [`TestWindow`] over a view [`App`], which finds
//! controls by the text they show rather than by where they are.

use std::time::Duration;

use crate::cell::Cursor;
use crate::geometry::{Point, Size};

use super::TestWindow;
use crate::ui::Effect;
use crate::view::{App, Update, ViewApp};

// ========================================================================
// Data Structures
// ========================================================================

/// A view app on an in-memory screen, driven by the test.
#[derive(Debug)]
pub struct TreeWindow<A: App> {
    /// The window the view app runs in.
    window: TestWindow<ViewApp<A>>,
}

// ========================================================================
// TreeWindow Implementations
// ========================================================================

impl<A: App> TreeWindow<A> {
    /// `app` on a screen of `size`, its first frame drawn.
    pub fn new(app: A, size: Size) -> Self {
        Self {
            window: TestWindow::new(ViewApp::new(app), size),
        }
    }

    /// The app.
    pub fn app(&self) -> &A {
        self.window.app().app()
    }

    /// Clicks `label` where a control shows it: the first place it appears
    /// over a tab stop, so a heading or a border title saying the same
    /// comes second. Where no control shows it, clicks where it first
    /// appears.
    ///
    /// # Panics
    ///
    /// When `label` is not on the screen; the message lists the rows.
    pub fn click_on(&mut self, label: &str) -> &mut Self {
        let point = self
            .window
            .find_control(label)
            .unwrap_or_else(|| self.missing(label));
        self.window.click(point);
        self
    }

    /// Where `label` first appears.
    ///
    /// # Panics
    ///
    /// When `label` is not on the screen; the message lists the rows.
    pub fn locate(&self, label: &str) -> Point {
        self.window
            .find(label)
            .unwrap_or_else(|| self.missing(label))
    }

    /// Panics, saying `label` is not on the screen and what is.
    fn missing(&self, label: &str) -> ! {
        panic!(
            "tuity: {label:?} is not on the screen, which shows:\n{}",
            self.window.rows().join("\n")
        )
    }

    /// Presses each key of `notation`, as [`TestWindow::key`] does.
    pub fn key(&mut self, notation: &str) -> &mut Self {
        self.window.key(notation);
        self
    }

    /// Types `text`, one key per character.
    pub fn type_text(&mut self, text: &str) -> &mut Self {
        self.window.type_text(text);
        self
    }

    /// Pastes `text`.
    pub fn paste(&mut self, text: &str) -> &mut Self {
        self.window.paste(text);
        self
    }

    /// Clicks the cell at `point`.
    pub fn click(&mut self, point: Point) -> &mut Self {
        self.window.click(point);
        self
    }

    /// Presses and releases the right button at `point`.
    pub fn right_click(&mut self, point: Point) -> &mut Self {
        self.window.right_click(point);
        self
    }

    /// Moves the pointer to `point` with no button held.
    pub fn hover(&mut self, point: Point) -> &mut Self {
        self.window.hover(point);
        self
    }

    /// Hands the app `update`, as another thread would through the waker.
    pub fn deliver(&mut self, update: impl FnOnce(&mut A) + Send + 'static) -> &mut Self {
        let update: Update<A> = Box::new(update);
        self.window.send(update);
        self
    }

    /// Moves the clock on by `by`.
    pub fn advance(&mut self, by: Duration) -> &mut Self {
        self.window.advance(by);
        self
    }

    /// The text of each row, trailing blanks trimmed.
    pub fn rows(&self) -> Vec<String> {
        self.window.rows()
    }

    /// Where `text` first appears, if it does.
    pub fn find(&self, text: &str) -> Option<Point> {
        self.window.find(text)
    }

    /// The cursor of the last frame.
    pub fn cursor(&self) -> Option<Cursor> {
        self.window.cursor()
    }

    /// The effects written since the last call.
    pub fn effects(&mut self) -> Vec<Effect> {
        self.window.effects()
    }

    /// Whether the app asked to quit.
    pub fn should_quit(&self) -> bool {
        self.window.should_quit()
    }

    /// The window underneath, for anything this one does not offer.
    pub fn window(&mut self) -> &mut TestWindow<ViewApp<A>> {
        &mut self.window
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::text::Line;

    use super::*;
    use crate::view::controls::button;
    use crate::view::{Element, column, text};

    #[derive(Default)]
    struct Form {
        saved: bool,
    }

    impl App for Form {
        fn view(&self) -> Element<'_, Self> {
            column([
                text(Line::raw("Save your work")),
                button("Save")
                    .on_press(|app: &mut Self| app.saved = true)
                    .into(),
            ])
        }
    }

    #[test]
    fn test_click_on_prefers_a_control_over_earlier_text_saying_the_same() {
        let mut window = TreeWindow::new(Form::default(), Size::new(20, 2));
        window.click_on("Save");
        assert!(window.app().saved, "{:?}", window.rows());
    }

    #[test]
    fn test_click_on_falls_back_to_plain_text_when_no_control_shows_it() {
        let mut window = TreeWindow::new(Form::default(), Size::new(20, 2));
        window.click_on("your work");
        assert!(!window.app().saved);
    }
}
