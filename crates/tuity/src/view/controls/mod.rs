//! The controls: one builder per widget, each a thin [`Control`] that
//! copies the app's props into the stored widget and turns its responses
//! into the app's callbacks.
//!
//! A builder returns the control so its callbacks chain
//! (`checkbox("Wrap", app.wrap).on_change(..)`); `.into()` makes it an
//! [`Element`](super::Element) where an array mixes it with others. A
//! control with no callback for a change is read-only: it keeps showing
//! the app's value.
//!
//! [`Control`]: super::Control

mod button;
mod charts;
mod checkbox;
mod context_menu;
mod file_picker;
mod list;
mod picker;
mod picture;
mod progress;
mod rule;
mod select;
mod spinner;
mod splitter;
mod status_line;
mod table;
mod tabs;
mod text_area;
mod text_field;
mod toasts;
mod transcript;
mod tree;

pub use button::{ButtonControl, button};
pub use charts::{BarChartControl, SparklineControl, bar_chart, sparkline};
pub use checkbox::{CheckboxControl, checkbox};
pub use context_menu::{ContextMenuControl, context_menu};
pub use file_picker::{FilePickerControl, file_picker};
pub use list::{ListControl, list};
pub use picker::{PickerControl, picker};
pub use picture::{PictureControl, picture};
pub use progress::{ProgressControl, progress};
pub use rule::{RuleControl, rule};
pub use select::{SelectControl, select};
pub use spinner::{SpinnerControl, spinner};
pub use splitter::{SplitterControl, splitter};
pub use status_line::{StatusLineControl, status_line};
pub use table::{TableControl, table};
pub use tabs::{TabsControl, tabs};
pub use text_area::{TextAreaControl, TextAreaState, text_area};
pub use text_field::{TextFieldControl, text_field};
pub use toasts::{ToastsControl, toasts};
pub use transcript::{TranscriptControl, transcript};
pub use tree::{TreeControl, tree};

/// Implements [`Control::draw`](super::Control::draw), `measure`,
/// `set_focused`, and `about_to_wait` by handing them to the stored
/// widget's own [`Widget`](crate::ui::Widget) methods.
macro_rules! forward_to_widget {
    () => {
        fn draw(
            &self,
            widget: &mut Self::Widget,
            frame: &mut crate::ui::Frame<'_>,
            area: crate::geometry::Rect,
            theme: &crate::style::Theme,
        ) {
            crate::ui::Widget::draw(widget, frame, area, theme);
        }

        fn measure(&self, widget: &Self::Widget, width: u16, theme: &crate::style::Theme) -> usize {
            crate::ui::Widget::measure(widget, width, theme)
        }

        fn set_focused(&self, widget: &mut Self::Widget, focused: bool) {
            crate::ui::Widget::set_focused(widget, focused);
        }

        fn about_to_wait(
            &self,
            widget: &mut Self::Widget,
            cx: &mut crate::ui::EventCx<'_>,
        ) -> Option<std::time::Instant> {
            crate::ui::Widget::about_to_wait(widget, cx)
        }
    };
}

use forward_to_widget;
