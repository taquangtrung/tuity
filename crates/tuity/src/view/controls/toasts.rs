//! [`toasts`]: the app's [`Toasts`], shown in the corner of the screen.

use std::marker::PhantomData;
use std::time::Instant;

use crate::geometry::Rect;
use crate::input::Input;
use crate::style::Theme;
use crate::ui::{EventCx, Frame, Widget, WidgetId};
use crate::view::{Calls, Control, Element};
use crate::widgets::{ToastStack, Toasts};

// ========================================================================
// Data Structures
// ========================================================================

/// An element showing notices above everything; it takes no room itself.
#[derive(Debug)]
pub struct ToastsControl<'a, A> {
    /// The app it is drawn for.
    app: PhantomData<fn(&mut A)>,
    /// The app's notices.
    toasts: &'a Toasts,
}

// ========================================================================
// ToastsControl Implementations
// ========================================================================

impl<A: 'static> Control<A> for ToastsControl<'_, A> {
    type Widget = ToastStack;

    fn create(&self, id: WidgetId) -> ToastStack {
        ToastStack::new(id)
    }

    fn handle(
        &self,
        _widget: &mut ToastStack,
        _input: &Input,
        _cx: &mut EventCx<'_>,
        _calls: &mut Calls<A>,
    ) -> bool {
        false
    }

    fn draw(&self, widget: &mut ToastStack, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        widget.lend(self.toasts).draw(frame, area, theme);
    }

    fn measure(&self, _widget: &ToastStack, _width: u16, _theme: &Theme) -> usize {
        0
    }

    fn natural_width(&self, _widget: &ToastStack, _theme: &Theme) -> Option<u16> {
        Some(0)
    }

    fn about_to_wait(&self, widget: &mut ToastStack, cx: &mut EventCx<'_>) -> Option<Instant> {
        widget.lend(self.toasts).about_to_wait(cx)
    }
}

impl<'a, A: 'static> From<ToastsControl<'a, A>> for Element<'a, A> {
    fn from(control: ToastsControl<'a, A>) -> Self {
        Element::control(control)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Shows `toasts` in the bottom right corner of the screen, wherever in the
/// tree it is put.
pub fn toasts<A>(toasts: &Toasts) -> ToastsControl<'_, A> {
    ToastsControl {
        app: PhantomData,
        toasts,
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use std::time::Duration;

    use crate::geometry::Size;
    use crate::testing::TreeWindow;
    use crate::text::Line;
    use crate::view::{App, column, text};
    use crate::widgets::Toast;

    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    #[derive(Default)]
    struct Notes(Toasts);

    impl App for Notes {
        fn view(&self) -> Element<'_, Self> {
            column([toasts(&self.0).into(), text(Line::raw("the page"))])
        }
    }

    #[test]
    fn test_a_toast_shows_in_the_corner_and_leaves_by_itself() {
        let mut window = TreeWindow::new(Notes::default(), Size::new(20, 6));
        window.deliver(|app| app.0.push(Toast::success("Copied").lasting(SECOND)));
        assert_eq!(window.rows()[0].trim_end(), "the page", "it takes no room");
        assert_eq!(window.rows()[4], "          ▌ Copied");
        window.advance(SECOND / 2);
        assert!(window.find("Copied").is_some());
        window.advance(SECOND / 2);
        assert_eq!(window.find("Copied"), None);
    }

    #[test]
    fn test_toasts_stack_newest_lowest_and_wait_for_room() {
        let mut window = TreeWindow::new(Notes::default(), Size::new(20, 4));
        window.deliver(|app| {
            for text in ["first", "second", "third"] {
                app.0.push(Toast::info(text).lasting(SECOND));
            }
        });
        let row = |window: &TreeWindow<Notes>, text| window.find(text).map(|at| at.y);
        assert_eq!(row(&window, "third"), Some(2));
        assert_eq!(row(&window, "second"), Some(0));
        assert_eq!(row(&window, "first"), None);
        window.advance(SECOND);
        assert_eq!(row(&window, "first"), Some(2), "its time starts when seen");
    }

    #[test]
    fn test_a_long_toast_wraps_on_a_narrow_screen() {
        let mut window = TreeWindow::new(Notes::default(), Size::new(14, 6));
        window.deliver(|app| app.0.push(Toast::error("could not save")));
        assert_eq!(window.rows()[3].trim(), "▌ could not");
        assert_eq!(window.rows()[4].trim(), "▌ save");
    }
}
