//! [`splitter`]: a [`Splitter`] between two elements of a row or column.

use super::forward_to_widget;
use crate::input::Input;
use crate::style::Theme;
use crate::ui::{EventCx, Widget, WidgetId};
use crate::view::{Callback, Calls, Control, Element};
use crate::widgets::{Panes, Splitter, SplitterResponse};

// ========================================================================
// Data Structures
// ========================================================================

/// An element that is dragged to size the ones beside it.
#[derive(Debug)]
pub struct SplitterControl<A> {
    /// Which panes it is between.
    between: Panes,
    /// What moving it runs, with the cells it moved.
    on_move: Option<Callback<A, i16>>,
}

// ========================================================================
// SplitterControl Implementations
// ========================================================================

impl<A> SplitterControl<A> {
    /// Runs `apply` on the app with the cells it was moved, right or down,
    /// or left or up when negative.
    #[must_use]
    pub fn on_move(mut self, apply: impl Fn(&mut A, i16) + 'static) -> Self {
        self.on_move = Some(Callback::new(apply));
        self
    }
}

impl<A: 'static> Control<A> for SplitterControl<A> {
    type Widget = Splitter;

    fn create(&self, id: WidgetId) -> Splitter {
        Splitter::new(id, self.between)
    }

    fn sync(&self, widget: &mut Splitter) {
        widget.set_between(self.between);
    }

    fn handle(
        &self,
        widget: &mut Splitter,
        input: &Input,
        cx: &mut EventCx<'_>,
        calls: &mut Calls<A>,
    ) -> bool {
        let response = widget.handle(input, cx);
        if let SplitterResponse::Moved(cells) = response {
            calls.report(self.on_move.as_ref(), cells);
        }
        response != SplitterResponse::Ignored
    }

    fn natural_width(&self, _widget: &Splitter, _theme: &Theme) -> Option<u16> {
        match self.between {
            Panes::SideBySide => Some(1),
            Panes::Stacked => None,
        }
    }

    forward_to_widget!();
}

impl<A: 'static> From<SplitterControl<A>> for Element<'_, A> {
    fn from(control: SplitterControl<A>) -> Self {
        Element::control(control)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The line between two panes lying as `between` says. Put it between them
/// in the row or column, give the first the size the app keeps, and change
/// that by what [`SplitterControl::on_move`] reports.
pub fn splitter<A>(between: Panes) -> SplitterControl<A> {
    SplitterControl {
        between,
        on_move: None,
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use crate::geometry::{Point, Size};
    use crate::input::{Input, PointerButton, PointerMove};
    use crate::key::Mods;
    use crate::testing::TreeWindow;
    use crate::text::Line;
    use crate::view::layout::Extent;
    use crate::view::{App, column, row, text};

    use super::*;

    /// Two panes, the first `size` cells, kept between 2 and 10.
    struct Split {
        between: Panes,
        size: u16,
    }

    impl App for Split {
        fn view(&self) -> Element<'_, Self> {
            let line = splitter(self.between)
                .on_move(|app: &mut Self, by| {
                    app.size = app.size.saturating_add_signed(by).clamp(2, 10);
                })
                .into();
            let (first, second) = (text(Line::raw("a")), text(Line::raw("b")));
            let size = Extent::Cells(self.size);
            match self.between {
                Panes::SideBySide => row([first.width(size), line, second.width(Extent::Flex(1))]),
                Panes::Stacked => column([first.height(size), line, second]),
            }
        }
    }

    fn window(between: Panes) -> TreeWindow<Split> {
        TreeWindow::new(Split { between, size: 4 }, Size::new(16, 16))
    }

    #[test]
    fn test_a_drag_and_the_arrows_size_the_pane_before_the_line() {
        let mut across = window(Panes::SideBySide);
        assert_eq!(
            across.rows()[15].trim_end(),
            "    │",
            "it runs all the way down"
        );
        across.window().drag(Point::new(4, 3), Point::new(7, 9));
        assert_eq!((across.app().size, across.find("b").unwrap().x), (7, 8));
        across.key("<left>");
        assert_eq!(across.app().size, 6);
        let mut down = window(Panes::Stacked);
        down.window().drag(Point::new(9, 4), Point::new(2, 6));
        assert_eq!((down.app().size, down.find("b").unwrap().y), (6, 7));
    }

    #[test]
    fn test_moves_handled_before_a_frame_are_not_counted_twice() {
        let mut window = window(Panes::SideBySide);
        let press = |x, pressed| {
            Input::PointerButton(crate::input::ButtonInput {
                button: PointerButton::Left,
                mods: Mods::NONE,
                position: Point::new(x, 0),
                pressed,
            })
        };
        let to = |x| {
            Input::PointerMoved(PointerMove {
                button: Some(PointerButton::Left),
                mods: Mods::NONE,
                position: Point::new(x, 0),
            })
        };
        window
            .window()
            .send_batch([press(4, true), to(5), to(6), to(7), press(7, false), to(9)]);
        assert_eq!(window.app().size, 7);
    }

    #[test]
    fn test_a_drag_past_the_limit_picks_up_again_at_the_line() {
        let mut window = window(Panes::SideBySide);
        window.window().drag(Point::new(4, 0), Point::new(15, 0));
        assert_eq!(window.app().size, 10);
        window.window().drag(Point::new(10, 0), Point::new(9, 0));
        assert_eq!(window.app().size, 9);
    }
}
