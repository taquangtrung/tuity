//! [`status_line`]: a [`StatusLine`] of segments that drops the lowest
//! priority ones first when the row is narrow.

use std::marker::PhantomData;

use super::forward_to_widget;
use crate::backend::Input;
use crate::ui::{EventCx, Widget, WidgetId};
use crate::view::{Calls, Control, Element};
use crate::widgets::{Segment, StatusLine};

// ========================================================================
// Data Structures
// ========================================================================

/// A status line element, built segment by segment with
/// [`StatusLineControl::left`] and [`StatusLineControl::right`].
#[derive(Debug)]
pub struct StatusLineControl<'a, A> {
    /// The app it is drawn for, borrowed for `'a` as every control is.
    app: PhantomData<&'a fn(&mut A)>,
    /// The segments on the left, left to right.
    left: Vec<Segment>,
    /// The segments on the right, left to right.
    right: Vec<Segment>,
}

// ========================================================================
// StatusLineControl Implementations
// ========================================================================

impl<A> StatusLineControl<'_, A> {
    /// Adds `segment` after the left segments so far.
    #[must_use]
    pub fn left(mut self, segment: Segment) -> Self {
        self.left.push(segment);
        self
    }

    /// Adds `segment` after the right segments so far.
    #[must_use]
    pub fn right(mut self, segment: Segment) -> Self {
        self.right.push(segment);
        self
    }
}

impl<A: 'static> Control<A> for StatusLineControl<'_, A> {
    type Widget = StatusLine;

    fn create(&self, id: WidgetId) -> StatusLine {
        let line = self
            .left
            .iter()
            .cloned()
            .fold(StatusLine::new(id), StatusLine::left);
        self.right.iter().cloned().fold(line, StatusLine::right)
    }

    fn sync(&self, widget: &mut StatusLine) {
        *widget = self.create(widget.id());
    }

    fn handle(
        &self,
        _widget: &mut StatusLine,
        _input: &Input,
        _cx: &mut EventCx<'_>,
        _calls: &mut Calls<A>,
    ) -> bool {
        false
    }

    forward_to_widget!();
}

impl<'a, A: 'static> From<StatusLineControl<'a, A>> for Element<'a, A> {
    fn from(control: StatusLineControl<'a, A>) -> Self {
        Element::control(control)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// An empty status line; add segments with [`StatusLineControl::left`]
/// and [`StatusLineControl::right`].
pub fn status_line<'a, A>() -> StatusLineControl<'a, A> {
    StatusLineControl {
        app: PhantomData,
        left: Vec::new(),
        right: Vec::new(),
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use crate::geometry::Size;
    use crate::text::Line;

    use super::*;
    use crate::testing::TreeWindow;
    use crate::view::App;

    struct Status;

    impl App for Status {
        fn view(&self) -> Element<'_, Self> {
            status_line()
                .left(Segment::new(Line::raw("NORMAL"), 2))
                .right(Segment::new(Line::raw("main.rs"), 1))
                .into()
        }
    }

    #[test]
    fn test_segments_are_drawn_at_each_end() {
        let window = TreeWindow::new(Status, Size::new(20, 1));
        assert!(
            window.rows()[0].starts_with("NORMAL"),
            "{:?}",
            window.rows()
        );
        assert!(window.rows()[0].ends_with("main.rs"), "{:?}", window.rows());
    }
}
