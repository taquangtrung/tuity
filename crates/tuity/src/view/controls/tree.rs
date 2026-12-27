//! [`tree`]: a [`Tree`] lent the app's items for each call.

use crate::geometry::Rect;
use crate::input::Input;
use crate::style::Theme;
use crate::ui::{EventCx, Frame, Widget, WidgetId};
use crate::view::{Callback, Calls, Control, Element};
use crate::widgets::{Tree, TreeResponse, TreeSource};

// ========================================================================
// Data Structures
// ========================================================================

/// A tree element over the app's items.
#[derive(Debug)]
pub struct TreeControl<'a, A, S> {
    /// What activating an item runs, with its number.
    on_activate: Option<Callback<A, usize>>,
    /// What moving the cursor runs, with the item it is on.
    on_move: Option<Callback<A, usize>>,
    /// The app's items.
    source: &'a S,
}

// ========================================================================
// TreeControl Implementations
// ========================================================================

impl<A, S> TreeControl<'_, A, S> {
    /// Runs `apply` on the app with the item, holding no others, that Enter
    /// or a double click activated.
    #[must_use]
    pub fn on_activate(mut self, apply: impl Fn(&mut A, usize) + 'static) -> Self {
        self.on_activate = Some(Callback::new(apply));
        self
    }

    /// Runs `apply` on the app with the item the cursor is on after it moves
    /// or the tree scrolls.
    #[must_use]
    pub fn on_move(mut self, apply: impl Fn(&mut A, usize) + 'static) -> Self {
        self.on_move = Some(Callback::new(apply));
        self
    }
}

impl<A: 'static, S: TreeSource> Control<A> for TreeControl<'_, A, S> {
    type Widget = Tree;

    fn create(&self, id: WidgetId) -> Tree {
        Tree::new(id)
    }

    fn handle(
        &self,
        widget: &mut Tree,
        input: &Input,
        cx: &mut EventCx<'_>,
        calls: &mut Calls<A>,
    ) -> bool {
        let response = widget.lend(self.source).handle(input, cx);
        match response {
            TreeResponse::Activated(node) => calls.report(self.on_activate.as_ref(), node),
            TreeResponse::Moved => {
                if let Some(node) = widget.cursor() {
                    calls.report(self.on_move.as_ref(), node);
                }
            }
            _ => {}
        }
        response != TreeResponse::Ignored
    }

    fn draw(&self, widget: &mut Tree, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        widget.lend(self.source).draw(frame, area, theme);
    }

    fn measure(&self, widget: &Tree, _width: u16, _theme: &Theme) -> usize {
        widget.row_count(self.source)
    }

    fn set_focused(&self, widget: &mut Tree, focused: bool) {
        widget.lend(self.source).set_focused(focused);
    }
}

impl<'a, A: 'static, S: TreeSource> From<TreeControl<'a, A, S>> for Element<'a, A> {
    fn from(control: TreeControl<'a, A, S>) -> Self {
        Element::control(control)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// A tree over `source`, every item closed at first; a
/// [`FileTree`](crate::widgets::FileTree) makes it a file browser.
pub fn tree<A, S: TreeSource>(source: &S) -> TreeControl<'_, A, S> {
    TreeControl {
        on_activate: None,
        on_move: None,
        source,
    }
}
