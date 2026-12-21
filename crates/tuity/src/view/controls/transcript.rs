//! [`transcript`]: a [`Transcript`] lent the app's blocks for each call.

use std::sync::Arc;

use crate::geometry::Rect;
use crate::key::Keymap;
use crate::style::Theme;

use crate::backend::Input;
use crate::ui::{Effect, EventCx, Frame, Widget, WidgetId};
use crate::view::{Callback, Calls, Control, Element};
use crate::widgets::{BlockHit, ScrollAction, Transcript, TranscriptResponse, TranscriptSource};

// ========================================================================
// Data Structures
// ========================================================================

/// A transcript element over the app's blocks.
#[derive(Debug)]
pub struct TranscriptControl<'a, A, S> {
    /// Whether finishing a selection copies it.
    copy_on_select: bool,
    /// The app's keymap, or `None` for the transcript's own.
    keymap: Option<Arc<Keymap<ScrollAction>>>,
    /// What a single click on a block runs.
    on_click: Option<Callback<A, BlockHit>>,
    /// The app's blocks.
    source: &'a S,
}

// ========================================================================
// TranscriptControl Implementations
// ========================================================================

impl<A, S> TranscriptControl<'_, A, S> {
    /// Runs `apply` on the app with the block and place a single click hit.
    #[must_use]
    pub fn on_click(mut self, apply: impl Fn(&mut A, BlockHit) + 'static) -> Self {
        self.on_click = Some(Callback::new(apply));
        self
    }

    /// Runs the actions `keymap` binds in place of
    /// [`Transcript::default_keymap`].
    #[must_use]
    pub fn keymap(mut self, keymap: Arc<Keymap<ScrollAction>>) -> Self {
        self.keymap = Some(keymap);
        self
    }

    /// Copies the selection to the clipboard when a drag ends.
    #[must_use]
    pub fn copy_on_select(mut self) -> Self {
        self.copy_on_select = true;
        self
    }
}

impl<A: 'static, S: TranscriptSource> Control<A> for TranscriptControl<'_, A, S> {
    type Widget = Transcript;

    fn create(&self, id: WidgetId) -> Transcript {
        Transcript::new(id)
    }

    fn sync(&self, widget: &mut Transcript) {
        widget.set_keymap(self.keymap.clone());
    }

    fn handle(
        &self,
        widget: &mut Transcript,
        input: &Input,
        cx: &mut EventCx<'_>,
        calls: &mut Calls<A>,
    ) -> bool {
        let response = widget.lend(self.source).handle(input, cx);
        let released = matches!(input, Input::PointerButton(button) if !button.pressed);
        match response {
            TranscriptResponse::Clicked(hit) => calls.report(self.on_click.as_ref(), hit),
            TranscriptResponse::SelectionChanged if released && self.copy_on_select => {
                if let Some(text) = widget.selected_text(self.source) {
                    cx.push(Effect::Copy(text));
                }
            }
            _ => {}
        }
        response != TranscriptResponse::Ignored
    }

    fn draw(&self, widget: &mut Transcript, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        widget.lend(self.source).draw(frame, area, theme);
    }

    /// The rows of its blocks as of the last draw; give it a height (or
    /// `Flex`) to show a long transcript in a window.
    fn measure(&self, widget: &Transcript, _width: u16, _theme: &Theme) -> usize {
        widget.content_rows()
    }

    fn set_focused(&self, widget: &mut Transcript, focused: bool) {
        widget.lend(self.source).set_focused(focused);
    }
}

impl<'a, A: 'static, S: TranscriptSource> From<TranscriptControl<'a, A, S>> for Element<'a, A> {
    fn from(control: TranscriptControl<'a, A, S>) -> Self {
        Element::control(control)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// A transcript over `source`.
pub fn transcript<A, S: TranscriptSource>(source: &S) -> TranscriptControl<'_, A, S> {
    TranscriptControl {
        copy_on_select: false,
        keymap: None,
        on_click: None,
        source,
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use crate::geometry::{Point, Size};
    use crate::text::{BlockId, Line, Text, Version};

    use super::*;
    use crate::testing::TreeWindow;
    use crate::view::App;

    struct Log(Vec<&'static str>);

    impl TranscriptSource for Log {
        fn len(&self) -> usize {
            self.0.len()
        }

        fn id(&self, index: usize) -> BlockId {
            BlockId(index as u64)
        }

        fn version(&self, _index: usize) -> Version {
            Version(0)
        }

        fn build(&self, index: usize, _width: u16, _theme: &Theme) -> Text {
            Text::from(Line::raw(self.0[index]))
        }
    }

    struct Chat {
        clicked: Option<usize>,
        log: Log,
    }

    impl App for Chat {
        fn view(&self) -> Element<'_, Self> {
            transcript(&self.log)
                .copy_on_select()
                .on_click(|app: &mut Self, hit| app.clicked = Some(hit.index))
                .into()
        }
    }

    #[test]
    fn test_click_reports_the_block_and_a_drag_copies_the_selection() {
        let chat = Chat {
            clicked: None,
            log: Log(vec!["hello there", "second"]),
        };
        let mut window = TreeWindow::new(chat, Size::new(20, 4));
        window.click_on("second");
        assert_eq!(window.app().clicked, Some(1));
        let start = window.locate("hello");
        window
            .window()
            .drag(start, Point::new(start.x + 5, start.y));
        assert_eq!(window.effects(), [Effect::Copy("hello".into())]);
    }
}
