//! [`Transcript`]: a virtualized list of text blocks, the widget a chat or
//! log is built on. Its cost per frame follows the visible rows and the
//! blocks that changed, not the transcript's length:
//!
//! - each block's wrapped layout is cached by id, version, and width, so an
//!   idle frame builds nothing and a streaming block rebuilds only itself;
//!   a new theme drops the whole cache, since blocks are built with it;
//! - only blocks in the viewport are built; the rest keep an estimated
//!   height until they scroll into view and are corrected then;
//! - heights live in a Fenwick tree, so finding the block at a row is
//!   O(log n);
//! - one layout serves drawing, hit-testing, and selection.
//!
//! A click on a linked span is reported as any click is; the app asks
//! [`Transcript::link_at`] for its URL and opens it if it wants to.

mod blocks;
mod drag;
mod draw;
mod folds;
mod input;
mod layout;
#[cfg(feature = "markdown")]
mod markdown_log;
mod rows;
mod search;
mod selection;
mod source;

use std::sync::Arc;
use std::time::Instant;

use crate::geometry::{Point, Rect, Size};
use crate::key::{Key, KeyCode, Keymap, Mods};
use crate::model::ScrollState;
use crate::style::Theme;
use crate::text::{BlockId, LineOffset};

use self::blocks::KnownBlocks;
use self::drag::DragSelection;
pub use self::folds::FoldState;
#[cfg(feature = "markdown")]
pub use self::markdown_log::MarkdownLog;
use self::search::{Misses, Query, SearchDirection};
pub use self::selection::{Granularity, Selection, TextPosition};
pub use self::source::TranscriptSource;
use super::actions::ScrollAction;
use super::bindings::Bindings;
use crate::input::Input;
use crate::ui::{EventCx, Frame, Lent, Response, Widget, WidgetId};

// ========================================================================
// Data Structures
// ========================================================================

/// A virtualized list of blocks from a [`TranscriptSource`].
#[derive(Debug)]
pub struct Transcript {
    /// Where it was last drawn.
    area: Rect,
    /// The blocks as last seen, built, and measured.
    blocks: KnownBlocks,
    /// The leading blocks committed to scrollback, no longer shown.
    committed: usize,
    /// The rows at the bottom of the view the app draws over.
    covered: u16,
    /// Whether it has the keyboard.
    focused: bool,
    /// Whether the button held was pressed on a fold line.
    fold_pressed: bool,
    /// The block the view tier last asked for.
    followed: Option<BlockId>,
    /// Where the match the search is at starts.
    found: Option<TextPosition>,
    /// Its widget id.
    id: WidgetId,
    /// The blocks the last input folded or unfolded.
    folds_toggled: Vec<BlockFold>,
    /// The app's keymap, or [`Transcript::default_keymap`], and the
    /// sequence begun on it.
    keys: Bindings<ScrollAction>,
    /// The blocks known to have no match of the query.
    misses: Misses,
    /// What is searched for.
    query: Option<Query>,
    /// The scroll position.
    scroll: ScrollState,
    /// The selection and the drag making it.
    selection: DragSelection,
    /// What the next draw scrolls to.
    target: Option<Target>,
    /// The rows drawn last frame, top first.
    visible: Vec<VisibleRow>,
}

/// Where a cell of the transcript falls in its text.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub struct BlockHit {
    /// The block's id.
    pub block: BlockId,
    /// The block's index.
    pub index: usize,
    /// The line and byte offset within the block.
    pub offset: LineOffset,
    /// Whether the point is on that text, not on a prefix, a gap, or past
    /// the text's end.
    pub on_text: bool,
}

/// A block folded or unfolded by the user.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub struct BlockFold {
    /// The block's id.
    pub block: BlockId,
    /// Whether it now shows whole.
    pub unfolded: bool,
}

/// What a draw scrolls to, once it knows the rows around it.
#[derive(Clone, Copy, Debug)]
enum Target {
    /// A block, its first row at the top of the view.
    Block(BlockId),
    /// A match, scrolled to the middle unless it is in view already.
    Match(BlockHit),
    /// A block, brought into view by as few rows as that takes.
    Reveal(BlockId),
}

/// One drawn row.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct VisibleRow {
    /// The block's index.
    index: usize,
    /// The block's visual row, or `None` for a gap row after it.
    row: Option<usize>,
}

/// What a transcript did with an input.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum TranscriptResponse {
    /// A single click on a block; [`Transcript::link_at`] gives the URL
    /// when it landed on a link.
    Clicked(BlockHit),
    /// The selection was copied to the clipboard.
    Copied,
    /// A click or a key folded or unfolded blocks:
    /// [`Transcript::folds_toggled`].
    FoldToggled,
    /// The input was not for it.
    Ignored,
    /// It scrolled, or took an input that shows nothing yet: the start of a
    /// key sequence, or the release after a click on a fold line.
    Scrolled,
    /// The selection changed.
    SelectionChanged,
}

// ========================================================================
// Lent Implementations
// ========================================================================

impl<S: TranscriptSource> Widget for Lent<'_, Transcript, &S> {
    type Output = ();
    type Response = TranscriptResponse;

    fn id(&self) -> WidgetId {
        self.widget.id
    }

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) -> TranscriptResponse {
        let tail = self.widget.tail(self.model);
        let response = self.widget.handle_input(&tail, input, cx);
        if !response.is_ignored() {
            cx.request_redraw();
        }
        response
    }

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        self.widget.draw_source(self.model, frame, area, theme);
    }

    fn measure(&self, _width: u16, _theme: &Theme) -> usize {
        self.widget.content_rows()
    }

    fn set_focused(&mut self, focused: bool) {
        self.widget.focused = focused;
        self.widget.keys.set_focused(focused);
    }

    fn is_focused(&self) -> bool {
        self.widget.focused
    }

    /// Goes on scrolling while a drag is held past the top or bottom, so
    /// an app that wants that forwards this call.
    fn about_to_wait(&mut self, cx: &mut EventCx<'_>) -> Option<Instant> {
        let tail = self.widget.tail(self.model);
        self.widget.continue_autoscroll(&tail, cx)
    }
}

// ========================================================================
// Transcript Implementations
// ========================================================================

impl Transcript {
    // --------------------------------------------------------------------
    // Public
    // --------------------------------------------------------------------

    /// An empty transcript, stuck to the bottom.
    pub fn new(id: WidgetId) -> Self {
        Self {
            area: Rect::default(),
            blocks: KnownBlocks::new(),
            committed: 0,
            covered: 0,
            focused: false,
            fold_pressed: false,
            followed: None,
            found: None,
            folds_toggled: Vec::new(),
            id,
            keys: Bindings::new(),
            misses: Misses::default(),
            query: None,
            scroll: ScrollState::new(),
            selection: DragSelection::default(),
            target: None,
            visible: Vec::new(),
        }
    }

    /// The keys a focused transcript binds unless given a keymap: Up,
    /// Down, PageUp, PageDown, Home, End, Escape to drop the selection, and
    /// Enter to unfold or fold the blocks in view.
    /// A copy, for the app to change and hand to [`Transcript::keymap`].
    pub fn default_keymap() -> Keymap<ScrollAction> {
        let plain = |code| Key::new(code, Mods::NONE);
        Keymap::from_iter([
            (plain(KeyCode::Up), ScrollAction::LineUp),
            (plain(KeyCode::Down), ScrollAction::LineDown),
            (plain(KeyCode::PageUp), ScrollAction::PageUp),
            (plain(KeyCode::PageDown), ScrollAction::PageDown),
            (plain(KeyCode::Home), ScrollAction::Top),
            (plain(KeyCode::End), ScrollAction::Bottom),
            (plain(KeyCode::Escape), ScrollAction::ClearSelection),
            (plain(KeyCode::Enter), ScrollAction::ToggleFolds),
        ])
    }

    /// This transcript running the actions `keymap` binds instead of those
    /// of [`Transcript::default_keymap`].
    #[must_use]
    pub fn keymap(mut self, keymap: Arc<Keymap<ScrollAction>>) -> Self {
        self.set_keymap(Some(keymap));
        self
    }

    /// Runs the actions `keymap` binds from now on, or those of
    /// [`Transcript::default_keymap`] when `None`. A keymap other than the
    /// one the transcript runs forgets any sequence begun on it.
    pub fn set_keymap(&mut self, keymap: Option<Arc<Keymap<ScrollAction>>>) {
        self.keys.set(keymap);
    }

    /// The transcript lent `source`, for one call.
    pub fn lend<'a, S: TranscriptSource>(&'a mut self, source: &'a S) -> Lent<'a, Self, &'a S> {
        Lent::new(self, source)
    }

    /// The scroll position.
    pub fn scroll(&mut self) -> &mut ScrollState {
        &mut self.scroll
    }

    /// Shows block `id` with its first row at the top, or as near the top
    /// as the end allows. The next draw does it, exactly, however far the
    /// block is; ask for a frame. An id the source lacks then is ignored.
    pub fn scroll_to_block(&mut self, id: BlockId) {
        self.target = Some(Target::Block(id));
    }

    /// Brings block `id` into view, scrolling as little as that takes: not
    /// at all when it shows whole. A block taller than the view shows from
    /// its first row. The next draw does it, as for
    /// [`Transcript::scroll_to_block`].
    pub fn reveal_block(&mut self, id: BlockId) {
        self.target = Some(Target::Reveal(id));
    }

    /// Shows block `id` whole, or folds it again to the lines
    /// [`TranscriptSource::fold_lines`] says; ask for a frame. Any selection
    /// goes. It does nothing to a block the source never folds.
    pub fn set_unfolded(&mut self, id: BlockId, unfolded: bool) {
        if self.blocks.set_unfolded(id, unfolded) {
            self.selection.clear();
        }
    }

    /// Whether block `id` was unfolded, by a click, a search, or the app.
    pub fn is_unfolded(&self, id: BlockId) -> bool {
        self.blocks.is_unfolded(id)
    }

    /// The blocks the last input folded or unfolded, top first, for an app
    /// that keeps track of them; a search unfolding a block is not one.
    pub fn folds_toggled(&self) -> &[BlockFold] {
        &self.folds_toggled
    }

    /// Counts the last `rows` rows of the view as covered from now on, as
    /// by a line the app draws over them: [`Transcript::reveal_block`] and
    /// a search bring what they show clear of them, where the end allows.
    pub fn set_covered_rows(&mut self, rows: u16) {
        self.covered = rows;
    }

    /// Scrolls to block `id` when it is not the one last asked for here.
    pub(crate) fn follow_block(&mut self, id: Option<BlockId>) {
        if self.followed == id {
            return;
        }
        self.followed = id;
        if let Some(id) = id {
            self.scroll_to_block(id);
        }
    }

    /// Searches for `text` from now on, marking each match in view; an
    /// empty text ends the search. A text without capitals ignores case,
    /// and a match lies within one line. Returns whether the text is new.
    pub fn set_query(&mut self, text: &str) -> bool {
        if self.query() == text {
            return false;
        }
        let query = Query::new(text);
        let narrows = query
            .as_ref()
            .zip(self.query.as_ref())
            .is_some_and(|(new, old)| new.narrows(old));
        if !narrows {
            self.misses.clear();
        }
        self.query = query;
        self.found = None;
        true
    }

    /// The text searched for, empty when none is.
    pub fn query(&self) -> &str {
        self.query.as_ref().map_or("", Query::text)
    }

    /// Goes to the next match, from the match the search is at or else from
    /// the top of the view, starting over past the end. The next draw
    /// scrolls to it; ask for a frame. Reads blocks only as far as the
    /// match, so it is slow only when none is near, and passes over those it
    /// found nothing in before, also once more is typed at the query's end.
    /// `None` without a match, without a query, and before the first draw.
    pub fn find_next(&mut self, source: &impl TranscriptSource) -> Option<BlockHit> {
        self.find(&self.tail(source), SearchDirection::Forward)
    }

    /// Goes to the match before, as [`Transcript::find_next`] does to the
    /// next, from the bottom of the view when the search is at no match.
    pub fn find_previous(&mut self, source: &impl TranscriptSource) -> Option<BlockHit> {
        self.find(&self.tail(source), SearchDirection::Backward)
    }

    /// The rows of the blocks it shows, gaps included, as of the last
    /// draw: on a screen with scrollback, exactly the rows still live.
    pub fn content_rows(&self) -> usize {
        self.blocks.rows().total()
    }

    /// The block and text position drawn at `point` last frame.
    pub fn hit_test(&self, point: Point) -> Option<BlockHit> {
        let position = self.position_at(point)?;
        Some(BlockHit {
            block: self.blocks.id(position.index)?,
            index: self.committed + position.index,
            offset: position.offset,
            on_text: self.is_text_at(point),
        })
    }

    /// Whether text of a line is drawn at `point`, not a prefix or nothing.
    fn is_text_at(&self, point: Point) -> bool {
        let row = self
            .visible
            .get(usize::from(point.y.saturating_sub(self.area.y)))
            .and_then(|visible| {
                let block = self.blocks.built_at(visible.index)?;
                block.layout.rows().get(visible.row?)
            });
        row.is_some_and(|row| {
            let col = point.x.saturating_sub(self.area.x);
            (row.prefix..row.prefix.saturating_add(row.width)).contains(&col)
        })
    }

    /// The URL of the linked span at `hit`, as a click reports it
    /// ([`TranscriptResponse::Clicked`]), or `None` where the text is not
    /// a link. The transcript never opens it.
    pub fn link_at(&self, hit: BlockHit) -> Option<Arc<str>> {
        if !hit.on_text {
            return None;
        }
        let block = self.blocks.built(hit.block)?;
        let line = block.text.lines.get(hit.offset.line)?;
        let mut end = 0;
        for span in &line.spans {
            end += span.content.len();
            if hit.offset.offset < end {
                return span.link.clone();
            }
        }
        None
    }

    /// The selection.
    pub fn selection(&self) -> Option<&Selection> {
        self.selection.selection()
    }

    /// The selected text, with rows that only wrapping split joined back
    /// and blocks separated by a newline. Prefixes and decoration are left
    /// out; `None` when nothing else is selected.
    pub fn selected_text<S: TranscriptSource>(&self, source: &S) -> Option<String> {
        self.selected_text_in(&self.tail(source))
    }

    /// The selected text of `source`, already cut to the uncommitted tail.
    fn selected_text_in(&self, source: &impl TranscriptSource) -> Option<String> {
        let selection = self.selection()?;
        let (start, end) = selection.ordered();
        let mut pieces = Vec::new();
        for index in start.index..=end.index.min(source.len().saturating_sub(1)) {
            let text = self.blocks.current_text(source, index);
            let lines = text.lines.iter().enumerate();
            for (line_index, line) in lines.filter(|(_, line)| !line.is_decoration) {
                let plain = line.plain();
                if let Some(range) = selection.covered(index, line_index, &plain) {
                    pieces.push(plain[range].to_owned());
                } else if is_between(start, end, index, line_index) {
                    pieces.push(String::new());
                }
            }
        }
        (!pieces.is_empty()).then(|| pieces.join("\n"))
    }

    /// Drops the selection.
    pub fn clear_selection(&mut self) {
        self.selection.clear();
    }

    /// Scrolls to exactly `rows` rows above the bottom of a `viewport`,
    /// building the blocks those rows and the viewport cover so no estimate
    /// skews the distance.
    pub fn scroll_from_bottom(
        &mut self,
        source: &impl TranscriptSource,
        rows: usize,
        viewport: Size,
        theme: &Theme,
    ) {
        self.blocks.set_theme(theme);
        let source = &self.tail(source);
        self.fit(source, viewport);
        let wanted = rows.saturating_add(usize::from(viewport.height));
        let mut filled = 0;
        let mut index = source.len();
        while index > 0 && filled < wanted {
            index -= 1;
            filled += self.measure_block(source, index);
        }
        self.scroll
            .set_extent(self.blocks.rows().total(), viewport.height);
        self.scroll.to_bottom();
        self.scroll
            .scroll_by(-isize::try_from(rows).unwrap_or(isize::MAX));
    }
}

// ========================================================================
// TranscriptResponse Implementations
// ========================================================================

impl Response for TranscriptResponse {
    fn is_ignored(&self) -> bool {
        *self == Self::Ignored
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Whether line `line` of block `index` lies strictly inside `start..end`.
fn is_between(start: TextPosition, end: TextPosition, index: usize, line: usize) -> bool {
    let here = (index, line);
    (start.index, start.offset.line) < here && here < (end.index, end.offset.line)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::time::{Duration, Instant};

    use crate::cell::CellBuffer;
    use crate::style::{Color, Role, Style};
    use crate::text::{Line, Prefix, Span, Text, Version};

    use super::blocks::SWEEP_BLOCKS;
    use super::drag::AUTOSCROLL_INTERVAL;
    use super::*;
    use crate::input::{ButtonInput, PointerButton, PointerMove, WheelInput};
    use crate::ui::{Effect, EventState, FocusTree, Overlay};

    /// Blocks of text, counting the builds; the first `finals` are final,
    /// each has `gap` blank rows after it, and each ends in a span linking to
    /// `link` when it is set.
    struct Blocks {
        builds: Cell<usize>,
        finals: usize,
        gap: u16,
        gutter: Option<&'static str>,
        fold: Option<usize>,
        items: Vec<(u64, u64, String)>,
        link: Option<&'static str>,
    }

    impl Blocks {
        fn new(count: usize) -> Self {
            let items = (0..count as u64)
                .map(|n| (n, 0, format!("block {n} says hello")))
                .collect();
            Self {
                builds: Cell::new(0),
                finals: 0,
                gap: 0,
                gutter: None,
                fold: None,
                items,
                link: None,
            }
        }
    }

    impl TranscriptSource for Blocks {
        fn len(&self) -> usize {
            self.items.len()
        }

        fn id(&self, index: usize) -> BlockId {
            BlockId(self.items[index].0)
        }

        fn version(&self, index: usize) -> Version {
            Version(self.items[index].1)
        }

        fn gap(&self, _index: usize) -> u16 {
            self.gap
        }

        fn build(&self, index: usize, _width: u16, theme: &Theme) -> Text {
            self.builds.set(self.builds.get() + 1);
            let content = self.items[index].2.clone();
            let text = Span::styled(content, theme.style(Role::Text));
            let link = self.link.map(|url| Span::link(" here", url));
            Text::from_spans([text].into_iter().chain(link))
        }

        fn is_final(&self, index: usize) -> bool {
            index < self.finals
        }

        fn fold_lines(&self, _index: usize) -> Option<usize> {
            self.fold
        }

        fn fold_line(&self, _index: usize, fold: FoldState, theme: &Theme) -> Line {
            match (fold, self.gutter) {
                (FoldState::Folded { hidden }, Some(gutter)) => {
                    Line::raw(format!("{gutter}{hidden} hidden"))
                }
                _ => fold.line(theme),
            }
        }
    }

    struct Harness {
        buffer: CellBuffer,
        focus: FocusTree,
        overlay: Overlay,
        transcript: Transcript,
    }

    impl Harness {
        fn new(size: Size) -> Self {
            Self {
                buffer: CellBuffer::new(size),
                focus: FocusTree::new(),
                overlay: Overlay::new(),
                transcript: Transcript::new(WidgetId::new("transcript")),
            }
        }

        fn draw(&mut self, source: &impl TranscriptSource) -> Vec<String> {
            self.draw_themed(source, &Theme::dark())
        }

        fn draw_themed(&mut self, source: &impl TranscriptSource, theme: &Theme) -> Vec<String> {
            self.buffer.clear();
            let mut frame = Frame::new(
                &mut self.buffer,
                &mut self.overlay,
                &mut self.focus,
                Instant::now(),
            );
            let area = frame.area();
            self.transcript.lend(source).draw(&mut frame, area, theme);
            frame.finish();
            (0..self.buffer.size().height)
                .map(|y| self.buffer.row_text(y).trim_end().to_owned())
                .collect()
        }

        /// Draws on a screen with scrollback; returns the live rows and
        /// the first row of each committed buffer.
        fn draw_inline(&mut self, source: &Blocks) -> (Vec<String>, Vec<String>) {
            self.buffer.clear();
            let mut scrollback = Vec::new();
            let mut frame = Frame::new(
                &mut self.buffer,
                &mut self.overlay,
                &mut self.focus,
                Instant::now(),
            )
            .with_scrollback(Some(&mut scrollback));
            let area = frame.area();
            self.transcript
                .lend(source)
                .draw(&mut frame, area, &Theme::dark());
            frame.finish();
            let live = (0..self.buffer.size().height)
                .map(|y| self.buffer.row_text(y).trim_end().to_owned())
                .collect();
            let committed = scrollback
                .iter()
                .map(|rows| rows.row_text(0).trim_end().to_owned())
                .collect();
            (live, committed)
        }

        fn resize(&mut self, size: Size) {
            self.buffer.resize(size);
        }

        fn input(
            &mut self,
            source: &impl TranscriptSource,
            input: Input,
            clicks: u8,
        ) -> TranscriptResponse {
            let mut state = EventState::new(Instant::now(), self.buffer.size());
            state.click_count = clicks;
            let mut cx = EventCx::new(&mut state, &mut self.focus);
            self.transcript.lend(source).handle(&input, &mut cx)
        }
    }

    fn button(x: u16, y: u16, pressed: bool) -> Input {
        Input::PointerButton(ButtonInput {
            button: PointerButton::Left,
            mods: Mods::NONE,
            position: Point::new(x, y),
            pressed,
        })
    }

    fn drag(x: u16, y: u16) -> Input {
        Input::PointerMoved(PointerMove {
            button: Some(PointerButton::Left),
            mods: Mods::NONE,
            position: Point::new(x, y),
        })
    }

    /// One block of the lines `l0` to `l5`, folded to two.
    fn folded() -> Blocks {
        let mut source = Blocks::new(1);
        source.items[0].2 = (0..6)
            .map(|n| format!("l{n}"))
            .collect::<Vec<_>>()
            .join("\n");
        source.fold = Some(2);
        source
    }

    #[test]
    fn test_a_click_on_the_fold_line_shows_the_block_whole_and_another_folds_it() {
        let source = folded();
        let mut harness = Harness::new(Size::new(20, 8));
        assert_eq!(
            harness.draw(&source)[..4],
            ["l0", "l1", "▸ 4 more lines", ""]
        );
        let toggled = TranscriptResponse::FoldToggled;
        assert_eq!(harness.input(&source, button(3, 2, true), 1), toggled);
        let release = harness.input(&source, button(3, 2, false), 1);
        assert!(!release.is_ignored(), "the app would take it for a click");
        let another = harness.input(&source, button(3, 2, false), 1);
        assert!(another.is_ignored(), "only the one that follows");
        assert_eq!(harness.draw(&source)[5..], ["l5", "▾ fewer lines", ""]);
        assert_eq!(harness.input(&source, button(3, 6, true), 1), toggled);
        assert_eq!(harness.draw(&source)[2], "▸ 4 more lines");
    }

    #[test]
    fn test_a_fold_line_of_the_sources_own_is_clicked_as_the_usual_one() {
        let mut source = folded();
        source.gutter = Some("│ ");
        let mut harness = Harness::new(Size::new(20, 8));
        assert_eq!(harness.draw(&source)[2], "│ 4 hidden");
        harness.input(&source, button(3, 2, true), 1);
        assert_eq!(harness.draw(&source)[6], "▾ fewer lines");
    }

    #[test]
    fn test_enter_unfolds_every_folded_block_in_view_then_folds_them() {
        let mut source = folded();
        let (_, _, text) = source.items[0].clone();
        source.items = (0..3).map(|id| (id, 0, text.clone())).collect();
        source.items[1].2 = String::from("short");
        let mut harness = Harness::new(Size::new(20, 20));
        harness.draw(&source);
        harness.transcript.lend(&source).set_focused(true);
        let enter = Input::Key(Key::new(KeyCode::Enter, Mods::NONE));
        // One is open already: the key opens the rest, not both ways.
        harness.transcript.set_unfolded(BlockId(0), true);
        harness.draw(&source);
        let answer = harness.input(&source, enter.clone(), 1);
        assert_eq!(answer, TranscriptResponse::FoldToggled);
        let fold = |block, unfolded| BlockFold {
            block: BlockId(block),
            unfolded,
        };
        assert_eq!(harness.transcript.folds_toggled(), [fold(2, true)]);
        harness.draw(&source);
        harness.input(&source, enter.clone(), 1);
        let both = [fold(0, false), fold(2, false)];
        assert_eq!(harness.transcript.folds_toggled(), both);
        source.fold = None;
        source.items.truncate(2);
        source.items[0].1 += 1;
        harness.draw(&source);
        let unused = harness.input(&source, enter, 1);
        assert_eq!(unused, TranscriptResponse::Ignored, "nothing folds");
        assert!(harness.transcript.folds_toggled().is_empty());
    }

    #[test]
    fn test_unfolding_a_block_taller_than_the_view_keeps_its_first_line_in_view() {
        let mut source = folded();
        source.items.insert(0, (9, 0, String::from("before")));
        let mut harness = Harness::new(Size::new(20, 4));
        assert_eq!(harness.draw(&source)[3], "▸ 4 more lines");
        harness.input(&source, button(0, 3, true), 1);
        assert_eq!(harness.draw(&source)[0], "l0");
    }

    #[test]
    fn test_a_fold_hiding_a_single_line_shows_it_instead() {
        let mut source = folded();
        source.fold = Some(5);
        let mut harness = Harness::new(Size::new(20, 7));
        assert_eq!(harness.draw(&source)[5..], ["l5", ""]);
    }

    #[test]
    fn test_a_search_finds_a_folded_line_and_unfolds_its_block() {
        let source = folded();
        let mut harness = Harness::new(Size::new(20, 8));
        harness.draw(&source);
        harness.transcript.set_query("more");
        let found = harness.transcript.find_next(&source);
        assert_eq!(found, None, "the fold line is not the app's text");
        harness.transcript.set_query("l1");
        assert!(harness.transcript.find_next(&source).is_some());
        assert!(
            !harness.transcript.is_unfolded(BlockId(0)),
            "in view already"
        );
        harness.transcript.set_query("l4");
        let hit = harness.transcript.find_next(&source).expect("a match");
        assert_eq!(hit.offset.line, 4);
        assert_eq!(harness.draw(&source)[4], "l4");
    }

    #[test]
    fn test_a_copy_of_a_folded_block_leaves_the_fold_line_out() {
        let source = folded();
        let mut harness = Harness::new(Size::new(20, 8));
        harness.draw(&source);
        harness.input(&source, button(0, 0, true), 1);
        harness.input(&source, drag(10, 2), 1);
        let copied = harness.transcript.selected_text(&source);
        assert_eq!(copied.as_deref(), Some("l0\nl1"));
    }

    #[test]
    fn test_click_on_a_linked_span_reports_its_url() {
        let url = "https://a.example";
        let source = Blocks {
            link: Some(url),
            ..Blocks::new(1)
        };
        let mut harness = Harness::new(Size::new(30, 2));
        assert_eq!(harness.draw(&source)[0], "block 0 says hello here");
        let TranscriptResponse::Clicked(hit) = harness.input(&source, button(20, 0, true), 1)
        else {
            panic!("a click on the link is a click");
        };
        assert_eq!(harness.transcript.link_at(hit).as_deref(), Some(url));
        let TranscriptResponse::Clicked(hit) = harness.input(&source, button(2, 0, true), 1) else {
            panic!("a click on the text is a click");
        };
        assert_eq!(harness.transcript.link_at(hit), None);
    }

    #[test]
    fn test_idle_frame_builds_no_block() {
        let source = Blocks::new(50);
        let mut harness = Harness::new(Size::new(30, 6));
        let first = harness.draw(&source);
        let built = source.builds.get();
        let second = harness.draw(&source);
        assert_eq!(source.builds.get(), built);
        assert_eq!(first, second);
        assert_eq!(first[5], "block 49 says hello");
    }

    #[test]
    fn test_bumping_one_version_rebuilds_only_that_block() {
        let mut source = Blocks::new(50);
        let mut harness = Harness::new(Size::new(30, 6));
        harness.draw(&source);
        let built = source.builds.get();
        source.items[48].1 = 1;
        source.items[48].2 = "block 48 changed".into();
        let rows = harness.draw(&source);
        assert_eq!(source.builds.get(), built + 1);
        assert!(rows.contains(&"block 48 changed".to_owned()));
    }

    #[test]
    fn test_only_blocks_in_or_near_the_viewport_are_built_on_first_draw_at_the_tail() {
        let source = Blocks::new(10_000);
        let mut harness = Harness::new(Size::new(30, 6));
        harness.draw(&source);
        assert!(source.builds.get() <= 8, "built {}", source.builds.get());
    }

    #[test]
    fn test_hit_test_returns_the_block_and_byte_offset_under_a_cell() {
        let source = Blocks::new(3);
        let mut harness = Harness::new(Size::new(9, 9));
        let rows = harness.draw(&source);
        assert_eq!(rows[0..3], ["block 0", "says", "hello"]);
        let hit = harness.transcript.hit_test(Point::new(2, 1)).unwrap();
        assert_eq!(hit.index, 0);
        assert_eq!(hit.block, BlockId(0));
        assert_eq!(
            hit.offset,
            LineOffset {
                line: 0,
                offset: 10
            },
            "the 'y' of says"
        );
    }

    #[test]
    fn test_selection_across_blocks_copies_text_with_wrapped_rows_rejoined() {
        let source = Blocks::new(3);
        let mut harness = Harness::new(Size::new(9, 9));
        harness.draw(&source);
        harness.input(&source, button(0, 1, true), 1);
        harness.input(&source, drag(4, 3), 1);
        harness.input(&source, button(4, 3, false), 1);
        let text = harness.transcript.selected_text(&source).unwrap();
        assert_eq!(text, "says hello\nbloc");
        let rows = harness.draw(&source);
        let selected = Theme::dark().style(Role::Selection);
        assert_eq!(
            harness.buffer.get(Point::new(0, 1)).map(|cell| cell.style),
            Some(selected)
        );
        assert_eq!(rows.len(), 9);
    }

    #[test]
    fn test_selection_follows_its_blocks_when_one_is_inserted_before_the_tail() {
        let mut source = Blocks::new(3);
        let mut harness = Harness::new(Size::new(30, 6));
        harness.draw(&source);
        harness.input(&source, button(0, 1, true), 2);
        assert_eq!(harness.transcript.selected_text(&source).unwrap(), "block");
        source
            .items
            .insert(2, (99, 0, String::from("tool started")));
        harness.draw(&source);
        assert_eq!(harness.transcript.selected_text(&source).unwrap(), "block");
        harness.input(&source, drag(2, 2), 1);
        let text = harness.transcript.selected_text(&source).unwrap();
        assert_eq!(
            text, "block 1 says hello\ntool",
            "the press anchor moved too"
        );
    }

    #[test]
    fn test_selection_goes_when_a_selected_block_goes() {
        let mut source = Blocks::new(3);
        let mut harness = Harness::new(Size::new(30, 6));
        harness.draw(&source);
        harness.input(&source, button(0, 1, true), 2);
        source.items.remove(1);
        harness.draw(&source);
        assert_eq!(harness.transcript.selected_text(&source), None);
    }

    #[test]
    fn test_selection_past_a_shrunk_block_is_clamped_to_its_text() {
        let mut source = Blocks::new(2);
        let mut harness = Harness::new(Size::new(30, 4));
        harness.draw(&source);
        harness.input(&source, button(15, 1, true), 2);
        assert_eq!(harness.transcript.selected_text(&source).unwrap(), "hello");
        source.items[1].1 = 1;
        source.items[1].2 = "ééééééé".into();
        harness.draw(&source);
        assert_eq!(
            harness.transcript.selected_text(&source).unwrap(),
            "é",
            "the start floors to a char boundary and the end to the text"
        );
        source.items[1].1 = 2;
        source.items[1].2 = "hi".into();
        harness.draw(&source);
        assert_eq!(harness.transcript.selected_text(&source), None);
    }

    #[test]
    fn test_double_click_selects_a_word() {
        let source = Blocks::new(2);
        let mut harness = Harness::new(Size::new(30, 4));
        harness.draw(&source);
        harness.input(&source, button(10, 0, true), 2);
        assert_eq!(harness.transcript.selected_text(&source).unwrap(), "says");
    }

    #[test]
    fn test_width_change_keeps_the_top_visible_block_in_view() {
        let source = Blocks::new(200);
        let mut harness = Harness::new(Size::new(30, 5));
        harness.draw(&source);
        harness.transcript.scroll().scroll_by(-60);
        let rows = harness.draw(&source);
        let top = rows[0].clone();
        harness.resize(Size::new(9, 5));
        let narrow = harness.draw(&source);
        let number = top.split_whitespace().nth(1).unwrap();
        assert!(
            narrow.iter().any(|row| row.ends_with(number)),
            "{top:?} gone from {narrow:?}"
        );
    }

    #[test]
    fn test_removed_block_is_dropped_from_the_cache() {
        let mut source = Blocks::new(5);
        let mut harness = Harness::new(Size::new(30, 10));
        harness.draw(&source);
        assert!(harness.transcript.blocks.built(BlockId(2)).is_some());
        source.items.remove(2);
        let rows = harness.draw(&source);
        assert!(harness.transcript.blocks.built(BlockId(2)).is_none());
        assert!(!rows.iter().any(|row| row.contains("block 2")));
    }

    #[test]
    fn test_block_replaced_off_screen_drops_its_cache_within_a_sweep() {
        let mut source = Blocks::new(40);
        let mut harness = Harness::new(Size::new(30, 6));
        harness.draw(&source);
        harness.transcript.scroll().scroll_to(0);
        harness.draw(&source);
        assert!(harness.transcript.blocks.built(BlockId(2)).is_some());
        harness.transcript.scroll().scroll_to(30);
        harness.draw(&source);
        source.items[2] = (99, 0, String::from("tool finished"));
        for _ in 0..source.len().div_ceil(SWEEP_BLOCKS) {
            harness.draw(&source);
        }
        assert!(harness.transcript.blocks.built(BlockId(2)).is_none());
        assert!(
            harness.transcript.blocks.built(BlockId(99)).is_none(),
            "not built"
        );
    }

    #[test]
    fn test_block_replaced_mid_list_is_hit_and_selected_as_the_new_block() {
        let mut source = Blocks::new(3);
        let mut harness = Harness::new(Size::new(30, 6));
        harness.draw(&source);
        source.items[1] = (99, 0, String::from("tool finished"));
        let rows = harness.draw(&source);
        assert_eq!(rows[1], "tool finished");
        let hit = harness.transcript.hit_test(Point::new(0, 1)).unwrap();
        assert_eq!(hit.block, BlockId(99));
        assert!(harness.transcript.blocks.built(BlockId(1)).is_none());
        harness.input(&source, button(0, 1, true), 2);
        assert_eq!(harness.transcript.selected_text(&source).unwrap(), "tool");
    }

    #[test]
    fn test_block_replaced_off_screen_is_copied_as_the_new_block() {
        let mut source = Blocks::new(40);
        let mut harness = Harness::new(Size::new(30, 6));
        harness.draw(&source);
        harness.transcript.scroll().scroll_to(0);
        harness.draw(&source);
        harness.input(&source, button(0, 0, true), 1);
        harness.input(&source, drag(0, 5), 1);
        harness.input(&source, button(0, 5, false), 1);
        source.items[2] = (99, 0, String::from("tool finished"));
        harness.transcript.scroll().scroll_to(30);
        harness.draw(&source);
        let text = harness.transcript.selected_text(&source).unwrap();
        assert!(text.contains("tool finished"), "{text:?}");
        assert!(!text.contains("block 2"), "{text:?}");
    }

    #[test]
    fn test_selected_block_changed_off_screen_is_copied_as_it_is_now() {
        let mut source = Blocks::new(40);
        let mut harness = Harness::new(Size::new(30, 6));
        harness.draw(&source);
        harness.transcript.scroll().scroll_to(0);
        harness.draw(&source);
        harness.input(&source, button(0, 1, true), 1);
        harness.input(&source, drag(5, 4), 1);
        harness.input(&source, button(5, 4, false), 1);
        harness.transcript.scroll().scroll_to(30);
        harness.draw(&source);
        source.items[2].1 += 1;
        source.items[2].2 = "streamed on".into();
        harness.draw(&source);
        let text = harness.transcript.selected_text(&source).unwrap();
        assert!(text.contains("\nstreamed on\n"), "{text:?}");
    }

    #[test]
    fn test_theme_change_rebuilds_blocks_in_the_new_colours() {
        let source = Blocks::new(3);
        let mut harness = Harness::new(Size::new(30, 6));
        harness.draw(&source);
        let red = Style::new().fg(Color::Indexed(1));
        let themed = Theme::dark().with_style(Role::Text, red);
        harness.draw_themed(&source, &themed);
        assert_eq!(
            harness.buffer.get(Point::new(0, 0)).map(|cell| cell.style),
            Some(red)
        );
        let built = source.builds.get();
        harness.draw_themed(&source, &themed);
        assert_eq!(source.builds.get(), built, "the same theme builds nothing");
    }

    #[test]
    fn test_scrolled_back_view_stays_put_while_the_tail_streams() {
        let mut source = Blocks::new(100);
        let mut harness = Harness::new(Size::new(30, 5));
        harness.draw(&source);
        harness.transcript.scroll().scroll_by(-20);
        let before = harness.draw(&source);
        source.items[99].1 += 1;
        source.items[99]
            .2
            .push_str(" and more and more and more words");
        assert_eq!(harness.draw(&source), before);
    }

    #[test]
    fn test_horizontal_wheel_is_left_to_others_and_does_not_scroll() {
        let source = Blocks::new(100);
        let mut harness = Harness::new(Size::new(30, 5));
        let before = harness.draw(&source);
        let wheel = |cols: i16, rows: i16| {
            Input::Wheel(WheelInput {
                cols,
                mods: Mods::NONE,
                position: Point::new(1, 1),
                rows,
            })
        };
        let response = harness.input(&source, wheel(-1, 0), 0);
        assert_eq!(response, TranscriptResponse::Ignored);
        assert_eq!(harness.draw(&source), before);
        let response = harness.input(&source, wheel(0, -1), 0);
        assert_eq!(response, TranscriptResponse::Scrolled);
        assert_ne!(harness.draw(&source), before);
    }

    #[test]
    fn test_streaming_at_the_bottom_shows_the_newest_text() {
        let mut source = Blocks::new(100);
        let mut harness = Harness::new(Size::new(20, 4));
        harness.draw(&source);
        source.items[99].1 += 1;
        source.items[99].2.push_str(" tail");
        let rows = harness.draw(&source);
        assert_eq!(rows[2..], ["block 99 says hello", "tail"]);
    }

    #[test]
    fn test_block_marked_final_is_committed_once_and_leaves_the_live_region() {
        let mut harness = Harness::new(Size::new(30, 4));
        let mut source = Blocks::new(3);
        source.finals = 1;
        let (live, committed) = harness.draw_inline(&source);
        assert_eq!(committed, ["block 0 says hello"]);
        assert_eq!(live[..2], ["block 1 says hello", "block 2 says hello"]);
        let (live, committed) = harness.draw_inline(&source);
        assert!(committed.is_empty(), "committed once");
        assert!(!live.iter().any(|row| row.contains("block 0")), "{live:?}");
        assert_eq!(
            harness.transcript.lend(&source).measure(30, &Theme::dark()),
            2
        );
        let hit = harness.transcript.hit_test(Point::new(0, 0)).unwrap();
        assert_eq!(hit.index, 1, "indices stay the source's");
    }

    #[test]
    fn test_streaming_block_stays_live_until_marked_final() {
        let mut harness = Harness::new(Size::new(30, 4));
        let mut source = Blocks::new(2);
        source.finals = 1;
        harness.draw_inline(&source);
        source.items[1].1 += 1;
        source.items[1].2.push_str(" and more");
        let (live, committed) = harness.draw_inline(&source);
        assert!(committed.is_empty(), "still streaming");
        assert_eq!(live[0], "block 1 says hello and more");
        source.finals = 2;
        let (live, committed) = harness.draw_inline(&source);
        assert_eq!(committed, ["block 1 says hello and more"]);
        assert!(live.iter().all(String::is_empty), "{live:?}");
    }

    #[test]
    fn test_fullscreen_frame_never_commits_final_blocks() {
        let mut harness = Harness::new(Size::new(30, 4));
        let mut source = Blocks::new(2);
        source.finals = 2;
        let rows = harness.draw(&source);
        assert_eq!(rows[..2], ["block 0 says hello", "block 1 says hello"]);
    }

    #[test]
    fn test_a_bound_copy_key_copies_and_an_unbound_escape_keeps_the_selection() {
        let source = Blocks::new(3);
        let mut keymap = Transcript::default_keymap();
        keymap.bind_notation("y", ScrollAction::Copy).unwrap();
        keymap.unbind_notation("<esc>").unwrap();
        let mut harness = Harness::new(Size::new(30, 6));
        harness.transcript = Transcript::new(WidgetId::new("transcript")).keymap(Arc::new(keymap));
        harness.transcript.focused = true;
        harness.draw(&source);
        let escape = Input::Key(Key::new(KeyCode::Escape, Mods::NONE));
        assert_eq!(
            harness.input(&source, escape.clone(), 1),
            TranscriptResponse::Ignored
        );
        let copy = Input::Key(Key::char('y'));
        assert_eq!(
            harness.input(&source, copy.clone(), 1),
            TranscriptResponse::Ignored
        );
        harness.input(&source, button(0, 0, true), 2);
        harness.input(&source, button(0, 0, false), 2);
        assert_eq!(
            harness.input(&source, escape, 1),
            TranscriptResponse::Ignored
        );
        assert!(harness.transcript.selection().is_some());
        let mut state = EventState::new(Instant::now(), harness.buffer.size());
        let mut cx = EventCx::new(&mut state, &mut harness.focus);
        let response = harness.transcript.lend(&source).handle(&copy, &mut cx);
        assert_eq!(response, TranscriptResponse::Copied);
        assert_eq!(state.effects, [Effect::Copy("block".into())]);
    }

    #[test]
    fn test_copy_key_after_a_commit_copies_the_selected_live_block() {
        let mut source = Blocks::new(3);
        source.finals = 1;
        let mut keymap = Transcript::default_keymap();
        keymap.bind_notation("y", ScrollAction::Copy).unwrap();
        let mut harness = Harness::new(Size::new(30, 4));
        harness.transcript = Transcript::new(WidgetId::new("transcript")).keymap(Arc::new(keymap));
        harness.transcript.focused = true;
        harness.draw_inline(&source);
        harness.draw_inline(&source);
        harness.input(&source, button(6, 0, true), 2);
        harness.input(&source, button(6, 0, false), 2);
        let mut state = EventState::new(Instant::now(), harness.buffer.size());
        let mut cx = EventCx::new(&mut state, &mut harness.focus);
        let copy = Input::Key(Key::char('y'));
        let response = harness.transcript.lend(&source).handle(&copy, &mut cx);
        assert_eq!(response, TranscriptResponse::Copied);
        assert_eq!(state.effects, [Effect::Copy("1".into())]);
    }

    /// Blocks whose heights differ, so an estimate is wrong for most.
    fn uneven(count: usize) -> Blocks {
        let mut source = Blocks::new(count);
        for (index, item) in source.items.iter_mut().enumerate() {
            item.2.push_str(&" padding".repeat(index % 7 * 4));
        }
        source
    }

    #[test]
    fn test_scroll_to_a_block_never_built_puts_its_first_row_on_top() {
        let source = uneven(500);
        let mut harness = Harness::new(Size::new(20, 6));
        harness.draw(&source);
        for index in [250, 3, 480, 0] {
            harness.transcript.scroll_to_block(BlockId(index));
            let built = source.builds.get();
            let rows = harness.draw(&source);
            assert!(rows[0].starts_with(&format!("block {index} ")), "{rows:?}");
            assert!(source.builds.get() - built <= 20, "builds only around it");
            assert_eq!(harness.draw(&source), rows, "and stays there");
        }
    }

    #[test]
    fn test_scroll_to_the_last_block_fills_the_view_and_an_unknown_one_stays_put() {
        let source = uneven(50);
        let mut harness = Harness::new(Size::new(20, 6));
        let bottom = harness.draw(&source);
        harness.transcript.scroll().scroll_by(-30);
        let before = harness.draw(&source);
        harness.transcript.scroll_to_block(BlockId(999));
        assert_eq!(harness.draw(&source), before);
        harness.transcript.scroll_to_block(BlockId(49));
        assert_eq!(harness.draw(&source), bottom);
    }

    #[test]
    fn test_find_steps_through_matches_both_ways_and_wraps() {
        let mut source = uneven(300);
        source.items[40].2 = "a Needle and a needle".into();
        source.items[200].2 = "needle".into();
        let mut harness = Harness::new(Size::new(20, 6));
        harness.draw(&source);
        assert!(harness.transcript.set_query("needle"));
        let step = |harness: &mut Harness, forward: bool| {
            let hit = match forward {
                true => harness.transcript.find_next(&source),
                false => harness.transcript.find_previous(&source),
            };
            let hit = hit.expect("a match");
            let rows = harness.draw(&source);
            assert!(
                rows.iter().any(|row| row.to_lowercase().contains("needle")),
                "{rows:?}"
            );
            (hit.index, hit.offset.offset)
        };
        assert_eq!(step(&mut harness, false), (200, 0), "back from the bottom");
        assert_eq!(step(&mut harness, false), (40, 15));
        assert_eq!(step(&mut harness, false), (40, 2));
        assert_eq!(step(&mut harness, false), (200, 0), "around the start");
        assert_eq!(step(&mut harness, true), (40, 2), "around the end");
        assert_eq!(step(&mut harness, true), (40, 15));
        harness.transcript.set_query("nowhere");
        assert_eq!(harness.transcript.find_next(&source), None);
    }

    #[test]
    fn test_match_in_view_is_marked_without_scrolling() {
        let source = Blocks::new(50);
        let mut harness = Harness::new(Size::new(30, 6));
        let before = harness.draw(&source);
        harness.transcript.set_query("says");
        let hit = harness.transcript.find_previous(&source).expect("a match");
        assert_eq!(hit.index, 49);
        assert_eq!(harness.draw(&source), before);
        let style = |x, y| harness.buffer.get(Point::new(x, y)).map(|cell| cell.style);
        let theme = Theme::dark();
        let mark = theme.style(Role::Accent);
        assert_eq!(style(9, 4), Some(mark), "a match");
        assert_eq!(
            style(9, 5),
            Some(mark.patch(theme.style(Role::Selection))),
            "the match the search is at"
        );
        assert_eq!(style(8, 5), Some(Style::new()), "the text before it");
    }

    #[test]
    fn test_find_reads_a_block_again_once_it_or_the_query_changed() {
        let mut source = Blocks::new(20);
        source.items[3].2 = "no match in prose".into();
        let mut harness = Harness::new(Size::new(30, 6));
        harness.draw(&source);
        let mut find = |source: &Blocks, query: &str| {
            harness.transcript.set_query(query);
            harness.transcript.find_next(source).map(|hit| hit.index)
        };
        assert_eq!(find(&source, "prosecco"), None);
        assert_eq!(find(&source, "prose"), Some(3), "a shorter query");
        assert_eq!(find(&source, "prosecco"), None);
        source.items[7].1 += 1;
        source.items[7].2 = "a glass of prosecco".into();
        assert_eq!(find(&source, "prosecco "), None);
        assert_eq!(find(&source, "prosecco"), Some(7), "a new version");
    }

    #[test]
    fn test_find_reads_a_block_changed_off_screen_since_it_was_built() {
        let mut source = Blocks::new(100);
        let mut harness = Harness::new(Size::new(30, 6));
        harness.draw(&source);
        harness.transcript.scroll().scroll_to(0);
        harness.draw(&source);
        source.items[98].1 += 1;
        source.items[98].2 = "fresh".into();
        harness.transcript.set_query("fresh");
        let hit = harness.transcript.find_next(&source);
        assert_eq!(hit.map(|hit| hit.index), Some(98));
    }

    #[test]
    fn test_new_blocks_are_estimated_by_heights_at_the_current_width() {
        let mut source = Blocks::new(50);
        let mut harness = Harness::new(Size::new(8, 12));
        harness.draw(&source);
        harness.resize(Size::new(30, 2));
        harness.draw(&source);
        let before = harness.transcript.content_rows();
        source.items.extend(Blocks::new(150).items.split_off(50));
        harness.draw(&source);
        assert_eq!(harness.transcript.content_rows() - before, 100);
    }

    #[test]
    fn test_estimates_count_a_gap_once() {
        let mut source = Blocks {
            gap: 1,
            ..Blocks::new(50)
        };
        let mut harness = Harness::new(Size::new(30, 6));
        harness.draw(&source);
        source.items.extend(Blocks::new(150).items.split_off(50));
        harness.draw(&source);
        assert_eq!(harness.transcript.content_rows(), 300);
    }

    #[test]
    fn test_reveal_scrolls_only_as_far_as_the_block_needs() {
        let source = Blocks::new(50);
        let mut harness = Harness::new(Size::new(30, 6));
        harness.draw(&source);
        harness.transcript.scroll_to_block(BlockId(10));
        harness.draw(&source);
        let mut reveal = |index| {
            harness.transcript.reveal_block(BlockId(index));
            harness.draw(&source)[0].clone()
        };
        assert_eq!(reveal(15), "block 10 says hello", "in view already");
        assert_eq!(reveal(16), "block 11 says hello", "one row down");
        assert_eq!(reveal(40), "block 35 says hello", "far down, at the bottom");
        assert_eq!(reveal(3), "block 3 says hello", "far up, at the top");
    }

    #[test]
    fn test_reveal_and_search_stay_clear_of_covered_rows() {
        let source = Blocks::new(50);
        let mut harness = Harness::new(Size::new(30, 6));
        harness.transcript.set_covered_rows(1);
        harness.draw(&source);
        harness.transcript.scroll_to_block(BlockId(10));
        harness.draw(&source);
        harness.transcript.reveal_block(BlockId(14));
        assert_eq!(harness.draw(&source)[0], "block 10 says hello");
        harness.transcript.reveal_block(BlockId(15));
        assert_eq!(harness.draw(&source)[0], "block 11 says hello");
        harness.transcript.set_query("block 16");
        harness.transcript.find_next(&source);
        let rows = harness.draw(&source);
        let row = rows.iter().position(|row| row.starts_with("block 16"));
        assert!(row.is_some_and(|row| row < 5), "{rows:?}");
    }

    #[test]
    fn test_reveal_shows_a_block_taller_than_the_view_from_its_start_either_way() {
        let source = uneven(50);
        let mut harness = Harness::new(Size::new(20, 6));
        harness.draw(&source);
        harness.transcript.scroll_to_block(BlockId(0));
        harness.draw(&source);
        harness.transcript.reveal_block(BlockId(20));
        let rows = harness.draw(&source);
        assert!(rows[0].starts_with("block 20 "), "{rows:?}");
        harness.transcript.scroll_to_block(BlockId(40));
        harness.draw(&source);
        harness.transcript.reveal_block(BlockId(20));
        assert_eq!(harness.draw(&source), rows, "from below too");
    }

    /// One block of code in a frame, and a link behind a bar.
    struct Framed;

    impl TranscriptSource for Framed {
        fn len(&self) -> usize {
            1
        }

        fn id(&self, _index: usize) -> BlockId {
            BlockId(1)
        }

        fn version(&self, _index: usize) -> Version {
            Version(1)
        }

        fn build(&self, _index: usize, _width: u16, _theme: &Theme) -> Text {
            let bar = || Prefix::repeated(vec![Span::raw("| ")]);
            Text::new(vec![
                Line::decoration(vec![Span::raw("+-- sh")]),
                Line::raw("let answer = 42;").with_prefix(bar()),
                Line::default().with_prefix(bar()),
                Line::decoration(vec![Span::raw("+--")]),
                Line::new(vec![Span::link("docs", "https://a.example")]).with_prefix(bar()),
            ])
        }
    }

    #[test]
    fn test_copy_leaves_out_prefixes_and_decoration_and_joins_wrapped_rows() {
        let mut harness = Harness::new(Size::new(12, 7));
        let rows = harness.draw(&Framed);
        assert_eq!(
            rows[..6],
            ["+-- sh", "| let answer", "| = 42;", "|", "+--", "| docs"]
        );
        let mut select = |from: (u16, u16), to: (u16, u16)| {
            harness.input(&Framed, button(from.0, from.1, true), 1);
            harness.input(&Framed, drag(to.0, to.1), 1);
            harness.input(&Framed, button(to.0, to.1, false), 1);
            harness.draw(&Framed);
            harness.transcript.selected_text(&Framed)
        };
        let all = select((0, 0), (6, 5));
        assert_eq!(all.as_deref(), Some("let answer = 42;\n\ndocs"));
        let from_the_bar = select((0, 2), (3, 2));
        assert_eq!(from_the_bar.as_deref(), Some("="));
        assert_eq!(select((0, 4), (1, 5)), None, "only decoration");
        select((2, 1), (4, 2));
        let selection = Theme::dark().style(Role::Selection).bg;
        let marked = |x| harness.buffer.get(Point::new(x, 2)).unwrap().style.bg == selection;
        assert!(!marked(1) && marked(2) && marked(3) && !marked(4));
    }

    #[test]
    fn test_click_on_a_prefix_or_past_the_text_opens_no_link() {
        let mut harness = Harness::new(Size::new(12, 7));
        harness.draw(&Framed);
        let mut link_at = |x| {
            let hit = harness.transcript.hit_test(Point::new(x, 5)).unwrap();
            harness.transcript.link_at(hit).is_some()
        };
        assert_eq!(
            [0, 1, 2, 5, 6].map(&mut link_at),
            [false, false, true, true, false]
        );
    }

    /// Runs the transcript's wake-up `after` a time from `start`.
    fn wake(
        harness: &mut Harness,
        source: &Blocks,
        start: Instant,
        after: Duration,
    ) -> Option<Duration> {
        let mut state = EventState::new(start + after, harness.buffer.size());
        let mut cx = EventCx::new(&mut state, &mut harness.focus);
        let next = harness.transcript.lend(source).about_to_wait(&mut cx);
        next.map(|at| at - start)
    }

    #[test]
    fn test_drag_held_at_the_screens_edge_scrolls_until_the_top_then_rests() {
        let source = Blocks::new(20);
        let mut harness = Harness::new(Size::new(30, 6));
        harness.draw(&source);
        harness.input(&source, button(3, 5, true), 1);
        harness.input(&source, drag(0, 0), 1);
        let start = harness
            .transcript
            .selection
            .autoscroll()
            .expect("scrolling")
            .at;
        let mut now = Duration::ZERO;
        let mut ticks = 0;
        harness.draw(&source);
        while let Some(next) = wake(&mut harness, &source, start, now) {
            assert_eq!(next, now + AUTOSCROLL_INTERVAL);
            harness.draw(&source);
            now = next;
            ticks += 1;
            assert!(ticks < 20, "never rests");
        }
        assert_eq!(ticks, 13, "one row each, after the one the drag scrolled");
        let text = harness.transcript.selected_text(&source).unwrap();
        assert!(text.starts_with("block 0 says"), "{text:?}");
        assert!(text.ends_with("\nblo"), "{text:?}");
    }

    #[test]
    fn test_drag_back_inside_a_release_and_a_drag_along_the_edge_row_do_not_scroll() {
        let source = Blocks::new(20);
        let mut harness = Harness::new(Size::new(30, 6));
        harness.draw(&source);
        harness.input(&source, button(3, 3, true), 1);
        harness.input(&source, drag(0, 0), 1);
        assert!(harness.transcript.selection.autoscroll().is_some());
        harness.input(&source, drag(0, 2), 1);
        assert!(
            harness.transcript.selection.autoscroll().is_none(),
            "back inside"
        );
        harness.input(&source, drag(0, 0), 1);
        harness.input(&source, button(0, 0, false), 1);
        assert!(
            harness.transcript.selection.autoscroll().is_none(),
            "released"
        );
        harness.input(&source, button(3, 0, true), 1);
        harness.input(&source, drag(9, 0), 1);
        assert!(
            harness.transcript.selection.autoscroll().is_none(),
            "along the row"
        );
    }
}
