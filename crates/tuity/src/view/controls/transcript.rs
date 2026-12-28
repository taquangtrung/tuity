//! [`transcript`]: a [`Transcript`] lent the app's blocks for each call.

use std::sync::Arc;
use std::time::Instant;

use crate::geometry::Rect;
use crate::key::Keymap;
use crate::style::Theme;
use crate::text::BlockId;

use crate::input::Input;
use crate::ui::{Effect, EventCx, Frame, Widget, WidgetId};
use crate::view::{Callback, Calls, Control, Element};
use crate::widgets::{
    BlockFold, BlockHit, ScrollAction, Transcript, TranscriptResponse, TranscriptSource,
};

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
    /// What folding or unfolding a block runs.
    on_fold: Option<Callback<A, BlockFold>>,
    /// The text searched for, empty for none.
    query: &'a str,
    /// The block to scroll to when it changes.
    scroll_to: Option<BlockId>,
    /// The app's blocks.
    source: &'a S,
}

// ========================================================================
// TranscriptControl Implementations
// ========================================================================

impl<'a, A, S> TranscriptControl<'a, A, S> {
    /// Runs `apply` on the app with the block and place a single click hit.
    #[must_use]
    pub fn on_click(mut self, apply: impl Fn(&mut A, BlockHit) + 'static) -> Self {
        self.on_click = Some(Callback::new(apply));
        self
    }

    /// Runs `apply` on the app for each block a click or a key folded or
    /// unfolded.
    #[must_use]
    pub fn on_fold(mut self, apply: impl Fn(&mut A, BlockFold) + 'static) -> Self {
        self.on_fold = Some(Callback::new(apply));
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

    /// Scrolls block `id` to the top when it is not the id of the rebuild
    /// before; the user scrolls freely afterwards. To go to the same block
    /// again, pass `None` in between.
    #[must_use]
    pub fn scroll_to(mut self, id: Option<BlockId>) -> Self {
        self.scroll_to = id;
        self
    }

    /// Searches for `query`, marking its matches and, when it changes,
    /// going to the nearest one up from the bottom of the view. Bind
    /// [`ScrollAction::FindNext`] and [`ScrollAction::FindPrevious`] to
    /// step through them. An empty query ends the search.
    #[must_use]
    pub fn search(mut self, query: &'a str) -> Self {
        self.query = query;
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
        widget.follow_block(self.scroll_to);
        if widget.set_query(self.query) {
            widget.find_previous(self.source);
        }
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
            TranscriptResponse::FoldToggled => {
                for fold in widget.folds_toggled() {
                    calls.report(self.on_fold.as_ref(), *fold);
                }
            }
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

    fn about_to_wait(&self, widget: &mut Transcript, cx: &mut EventCx<'_>) -> Option<Instant> {
        widget.lend(self.source).about_to_wait(cx)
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
        on_fold: None,
        query: "",
        scroll_to: None,
        source,
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use std::time::Duration;

    use crate::geometry::{Point, Size};
    use crate::key::Mods;
    use crate::text::{BlockId, Text, Version};

    use super::*;
    use crate::input::{ButtonInput, PointerButton, PointerMove};
    use crate::testing::TreeWindow;
    use crate::view::App;

    #[derive(Default)]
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
            Text::raw(self.0[index])
        }

        fn fold_lines(&self, _index: usize) -> Option<usize> {
            Some(1)
        }
    }

    #[derive(Default)]
    struct Chat {
        clicked: Option<usize>,
        folds: Vec<BlockFold>,
        log: Log,
        query: &'static str,
        target: Option<BlockId>,
    }

    impl App for Chat {
        fn view(&self) -> Element<'_, Self> {
            transcript(&self.log)
                .copy_on_select()
                .scroll_to(self.target)
                .search(self.query)
                .on_click(|app: &mut Self, hit| app.clicked = Some(hit.index))
                .on_fold(|app: &mut Self, fold| app.folds.push(fold))
                .into()
        }
    }

    #[test]
    fn test_click_reports_the_block_and_a_drag_copies_the_selection() {
        let chat = Chat {
            log: Log(vec!["hello there", "second"]),
            ..Chat::default()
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

    #[test]
    fn test_enter_unfolds_the_blocks_in_view_and_reports_each() {
        let chat = Chat {
            log: Log(vec!["a\nb\nc", "plain", "x\ny\nz"]),
            ..Chat::default()
        };
        let mut window = TreeWindow::new(chat, Size::new(20, 12));
        window.key("<tab> RET");
        let blocks: Vec<_> = window.app().folds.iter().map(|fold| fold.block).collect();
        assert_eq!(blocks, [BlockId(0), BlockId(2)]);
        assert!(window.find("z").is_some(), "{:?}", window.rows());
    }

    /// A chat of 30 rows, the third saying "needle", in a window of 4.
    fn long_chat() -> TreeWindow<Chat> {
        let mut rows = vec!["row"; 30];
        rows[2] = "needle";
        rows[20] = "twentieth";
        let chat = Chat {
            log: Log(rows),
            ..Chat::default()
        };
        TreeWindow::new(chat, Size::new(20, 4))
    }

    #[test]
    fn test_new_scroll_target_is_gone_to_once_and_leaves_the_user_free_to_scroll() {
        let mut window = long_chat();
        window.deliver(|app| app.target = Some(BlockId(20)));
        assert_eq!(window.rows()[0], "twentieth");
        window.window().wheel(Point::new(1, 1), -1);
        assert_eq!(window.rows()[3], "twentieth", "not pulled back");
    }

    #[test]
    fn test_new_query_goes_to_its_match() {
        let mut window = long_chat();
        window.deliver(|app| app.query = "needle");
        assert_eq!(window.rows()[2], "needle");
    }

    #[test]
    fn test_drag_held_at_the_edge_goes_on_scrolling_as_time_passes() {
        let mut window = long_chat();
        let input = |x, y, moved: bool| match moved {
            true => Input::PointerMoved(PointerMove {
                button: Some(PointerButton::Left),
                mods: Mods::NONE,
                position: Point::new(x, y),
            }),
            false => Input::PointerButton(ButtonInput {
                button: PointerButton::Left,
                mods: Mods::NONE,
                position: Point::new(x, y),
                pressed: true,
            }),
        };
        window.window().send_input(input(1, 3, false));
        window.window().send_input(input(1, 0, true));
        for _ in 0..40 {
            window.window().advance(Duration::from_millis(50));
        }
        assert_eq!(window.rows()[2], "needle", "scrolled to the top");
    }
}
