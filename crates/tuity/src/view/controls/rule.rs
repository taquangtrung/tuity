//! [`rule`]: a [`Rule`] across its row, with an optional title.

use std::marker::PhantomData;

use crate::text::Line;

use super::forward_to_widget;
use crate::backend::Input;
use crate::ui::{EventCx, Widget, WidgetId};
use crate::view::{Calls, Control, Element};
use crate::widgets::Rule;

// ========================================================================
// Data Structures
// ========================================================================

/// A horizontal rule element.
#[derive(Debug)]
pub struct RuleControl<'a, A> {
    /// The app it is drawn for.
    app: PhantomData<fn(&mut A)>,
    /// The title drawn into the line.
    title: Option<&'a str>,
}

// ========================================================================
// RuleControl Implementations
// ========================================================================

impl<A: 'static> Control<A> for RuleControl<'_, A> {
    type Widget = Rule;

    fn create(&self, id: WidgetId) -> Rule {
        let rule = Rule::new(id);
        match self.title {
            Some(title) => rule.title(Line::raw(title.to_owned())),
            None => rule,
        }
    }

    fn sync(&self, widget: &mut Rule) {
        *widget = self.create(widget.id());
    }

    fn handle(
        &self,
        _widget: &mut Rule,
        _input: &Input,
        _cx: &mut EventCx<'_>,
        _calls: &mut Calls<A>,
    ) -> bool {
        false
    }

    forward_to_widget!();
}

impl<'a, A: 'static> From<RuleControl<'a, A>> for Element<'a, A> {
    fn from(control: RuleControl<'a, A>) -> Self {
        Element::control(control)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// A rule, with `title` drawn into it when given.
pub fn rule<A>(title: Option<&str>) -> RuleControl<'_, A> {
    RuleControl {
        app: PhantomData,
        title,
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

    struct Titled(&'static str);

    impl App for Titled {
        fn view(&self) -> Element<'_, Self> {
            rule(Some(self.0)).into()
        }
    }

    #[test]
    fn test_title_follows_the_apps_state() {
        let mut window = TreeWindow::new(Titled("One"), Size::new(12, 1));
        assert!(window.rows()[0].contains("One"), "{:?}", window.rows());
        window.deliver(|app| app.0 = "Two");
        assert!(window.rows()[0].contains("Two"), "{:?}", window.rows());
    }
}
