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

#[cfg(feature = "markdown")]
mod markdown_log;
mod rows;
mod search;
mod selection;
mod source;

use std::collections::HashMap;
use std::mem;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use crate::geometry::{Point, Rect, Size};
use crate::key::{Key, KeyCode, Keymap, Mods, Resolution};
use crate::model::ScrollState;
use crate::style::{Role, Theme};
use crate::text::width::width;
use crate::text::{BlockId, LayoutCache, LineOffset, RowCol, Text};

#[cfg(feature = "markdown")]
pub use self::markdown_log::MarkdownLog;
use self::rows::RowIndex;
use self::search::{Query, SearchDirection};
pub use self::selection::{Granularity, Selection, TextPosition};
use self::source::Tail;
pub use self::source::TranscriptSource;
use super::actions::ScrollAction;
use super::bindings::Bindings;
use crate::backend::{Input, PointerButton};
use crate::ui::{Effect, EventCx, Frame, Lent, Response, Widget, WidgetId};

// ========================================================================
// Constants
// ========================================================================

/// The time between two rows scrolled while a drag is held past an edge.
const AUTOSCROLL_INTERVAL: Duration = Duration::from_millis(40);

/// The rows a block never built is assumed to take before any block was.
const FIRST_ESTIMATE: usize = 1;

/// The rows one wheel notch scrolls.
const WHEEL_ROWS: isize = 3;

/// The passes the layout makes at most to settle corrected heights.
const MAX_LAYOUT_PASSES: usize = 3;

/// The known blocks each sync checks for replacement in turn, besides the
/// last and the ends of the selection: a block replaced off screen is found,
/// and its cached layout dropped, within the transcript's length over this
/// many frames, at a constant cost per frame.
const SWEEP_BLOCKS: usize = 8;

/// The keymap a transcript without one of its own uses.
static DEFAULT_KEYMAP: LazyLock<Keymap<ScrollAction>> = LazyLock::new(Transcript::default_keymap);

// ========================================================================
// Data Structures
// ========================================================================

/// A virtualized list of blocks from a [`TranscriptSource`].
#[derive(Debug)]
pub struct Transcript {
    /// Where it was last drawn.
    area: Rect,
    /// The scrolling of a drag held past an edge, while one is.
    autoscroll: Option<Autoscroll>,
    /// The wrapped blocks.
    cache: LayoutCache,
    /// The leading blocks committed to scrollback, no longer shown.
    committed: usize,
    /// The rows at the bottom of the view the app draws over.
    covered: u16,
    /// Whether it has the keyboard.
    focused: bool,
    /// The block the view tier last asked for.
    followed: Option<BlockId>,
    /// Where the match the search is at starts.
    found: Option<TextPosition>,
    /// Its widget id.
    id: WidgetId,
    /// Each block's id as last seen, by index.
    ids: Vec<BlockId>,
    /// The app's keymap, or [`Transcript::default_keymap`], and the
    /// sequence begun on it.
    keys: Bindings<ScrollAction>,
    /// The width each block's height was measured at, by index.
    measured: Vec<Option<u16>>,
    /// The sum and count of heights measured at this width, without their
    /// gaps, for estimates.
    measured_stats: (usize, usize),
    /// The ends of the press a selection started from.
    press: Option<(TextPosition, TextPosition)>,
    /// The screen row of that press.
    press_row: u16,
    /// What is searched for.
    query: Option<Query>,
    /// Each block's rows, gap included.
    rows: RowIndex,
    /// The scroll position.
    scroll: ScrollState,
    /// Whether the left button is held after a press inside it.
    selecting: bool,
    /// The selection.
    selection: Option<Selection>,
    /// The known block the next sync's sweep for replacements starts at.
    sweep: usize,
    /// What the next draw scrolls to.
    target: Option<Target>,
    /// The theme it was last drawn with.
    theme: Theme,
    /// The rows drawn last frame, top first.
    visible: Vec<VisibleRow>,
    /// The width blocks are wrapped to.
    width: u16,
}

/// Where a cell of the transcript falls in its text.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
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

/// The scrolling of a drag held past an edge.
#[derive(Clone, Copy, Debug)]
struct Autoscroll {
    /// When it next scrolls.
    at: Instant,
    /// Where the pointer is held.
    point: Point,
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
    /// The input was not for it.
    Ignored,
    /// It scrolled.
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
            autoscroll: None,
            cache: LayoutCache::new(),
            committed: 0,
            covered: 0,
            focused: false,
            followed: None,
            found: None,
            id,
            ids: Vec::new(),
            keys: Bindings::new(),
            measured: Vec::new(),
            measured_stats: (0, 0),
            press: None,
            press_row: 0,
            query: None,
            rows: RowIndex::default(),
            scroll: ScrollState::new(),
            selecting: false,
            selection: None,
            sweep: 0,
            target: None,
            theme: Theme::dark(),
            visible: Vec::new(),
            width: 0,
        }
    }

    /// The keys a focused transcript binds unless given a keymap: Up,
    /// Down, PageUp, PageDown, Home, End, and Escape to drop the selection.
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
        self.query = Query::new(text);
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
    /// match, so it is slow only when none is near. `None` without a match,
    /// without a query, and before the first draw.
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
        self.rows.total()
    }

    /// The block and text position drawn at `point` last frame.
    pub fn hit_test(&self, point: Point) -> Option<BlockHit> {
        let position = self.position_at(point)?;
        Some(BlockHit {
            block: *self.ids.get(position.index)?,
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
                let block = self.cache.get(*self.ids.get(visible.index)?)?;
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
        let block = self.cache.get(hit.block)?;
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
        self.selection
            .as_ref()
            .filter(|selection| !selection.is_empty())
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
            let text = self.current_text(source, index);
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
        self.autoscroll = None;
        self.selection = None;
        self.press = None;
        self.selecting = false;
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
        self.set_theme(theme);
        let source = &self.tail(source);
        self.fit(source, viewport);
        let wanted = rows.saturating_add(usize::from(viewport.height));
        let mut filled = 0;
        let mut index = source.len();
        while index > 0 && filled < wanted {
            index -= 1;
            filled += self.measure_block(source, index, theme);
        }
        self.scroll.set_extent(self.rows.total(), viewport.height);
        self.scroll.to_bottom();
        self.scroll
            .scroll_by(-isize::try_from(rows).unwrap_or(isize::MAX));
    }

    // --------------------------------------------------------------------
    // Layout
    // --------------------------------------------------------------------

    /// Brings the known blocks in line with `source`: new blocks get an
    /// estimated height, and a removed or replaced block drops its cache.
    /// Only the last known block, the ends of the selection and press, and
    /// [`SWEEP_BLOCKS`] more in turn are checked for replacement here, so an
    /// idle frame stays O(1) in the transcript's length; any other block is
    /// checked when it is built or its turn in the sweep comes.
    fn sync(&mut self, source: &impl TranscriptSource) {
        let len = source.len();
        let known = len.min(self.ids.len());
        let start = self.sweep;
        let swept = (0..SWEEP_BLOCKS.min(known)).map(|step| (start + step) % known);
        self.sweep = (start + SWEEP_BLOCKS).checked_rem(known).unwrap_or(0);
        let selected = self
            .selection
            .iter()
            .flat_map(|selection| [selection.anchor, selection.head]);
        let pressed = self.press.iter().flat_map(|(start, end)| [*start, *end]);
        let replaced = len < self.ids.len()
            || selected
                .chain(pressed)
                .map(|position| position.index)
                .chain(known.checked_sub(1))
                .chain(swept)
                .any(|index| self.is_replaced(source, index));
        if replaced {
            self.resync(source);
            return;
        }
        for index in self.ids.len()..len {
            self.ids.push(source.id(index));
            self.measured.push(None);
            self.rows
                .push(self.estimate() + usize::from(source.gap(index)));
        }
    }

    /// Whether block `index` of `source` is no longer the block known
    /// there; an index past either end is not.
    fn is_replaced(&self, source: &impl TranscriptSource, index: usize) -> bool {
        index < source.len()
            && self
                .ids
                .get(index)
                .is_some_and(|id| *id != source.id(index))
    }

    /// Rebuilds the known blocks from `source`, keeping the heights of
    /// blocks that remain, and drops the cache of blocks that went. The
    /// selection and a press in progress follow their blocks to their new
    /// indices, and go only when a block they hold went.
    fn resync(&mut self, source: &impl TranscriptSource) {
        let known: HashMap<BlockId, (usize, Option<u16>)> = self
            .ids
            .iter()
            .enumerate()
            .map(|(index, id)| (*id, (self.rows.get(index), self.measured[index])))
            .collect();
        let estimate = self.estimate();
        let old_ids = mem::take(&mut self.ids);
        self.ids = (0..source.len()).map(|index| source.id(index)).collect();
        let (heights, measured): (Vec<usize>, Vec<Option<u16>>) = self
            .ids
            .iter()
            .enumerate()
            .map(|(index, id)| {
                known
                    .get(id)
                    .copied()
                    .unwrap_or((estimate + usize::from(source.gap(index)), None))
            })
            .unzip();
        self.rows = RowIndex::from_values(heights);
        self.measured = measured;
        let live: HashMap<BlockId, usize> = self
            .ids
            .iter()
            .enumerate()
            .map(|(index, id)| (*id, index))
            .collect();
        self.cache.retain(|id| live.contains_key(&id));
        let moved = |position: TextPosition| {
            let id = old_ids.get(position.index)?;
            let index = *live.get(id)?;
            Some(TextPosition { index, ..position })
        };
        self.found = self.found.and_then(moved);
        self.selection = self.selection.and_then(|selection| {
            Some(Selection {
                anchor: moved(selection.anchor)?,
                head: moved(selection.head)?,
                ..selection
            })
        });
        self.press = self
            .press
            .and_then(|(start, end)| Some((moved(start)?, moved(end)?)));
    }

    /// Brings the known blocks in line with `source` at `viewport`'s width;
    /// a new width re-estimates every height and keeps the top block in view.
    fn fit(&mut self, source: &impl TranscriptSource, viewport: Size) {
        if viewport.width != self.width {
            let anchor = self.rows.find(self.scroll.offset());
            self.rewidth(viewport.width);
            self.sync(source);
            if let Some((index, _)) = anchor.filter(|_| !self.scroll.is_stuck_to_bottom()) {
                let offset = self.rows.prefix(index);
                self.scroll
                    .relayout(self.rows.total(), viewport.height, |_| offset);
            }
        }
        self.sync(source);
    }

    /// Builds blocks with `theme` from now on; a theme other than the last
    /// one drops every cached block, since each was built with the old one.
    fn set_theme(&mut self, theme: &Theme) {
        if self.theme != *theme {
            self.cache.retain(|_| false);
            self.theme.clone_from(theme);
        }
    }

    /// Re-estimates every height for a new `width`, scaled from the old.
    fn rewidth(&mut self, width: u16) {
        let old = usize::from(self.width.max(1));
        let new = usize::from(width.max(1));
        let scaled = |rows: usize| (rows * old).div_ceil(new).max(1);
        let heights: Vec<usize> = (0..self.rows.len())
            .map(|index| scaled(self.rows.get(index)))
            .collect();
        // The old average stands in as one block's height until enough are
        // measured at the new width.
        if self.measured_stats.1 > 0 {
            self.measured_stats = (scaled(self.estimate()), 1);
        }
        self.rows = RowIndex::from_values(heights);
        self.measured
            .iter_mut()
            .for_each(|measured| *measured = None);
        self.width = width;
    }

    /// The rows a block never built is assumed to take, without its gap.
    fn estimate(&self) -> usize {
        let (sum, count) = self.measured_stats;
        match count {
            0 => FIRST_ESTIMATE,
            count => (sum / count).max(1),
        }
    }

    /// Builds block `index` at the current width if its version or the
    /// width changed, corrects its height, and returns its rows. A block
    /// found replaced in place resyncs the known blocks first, so hit tests
    /// and selections never resolve against the block it replaced.
    fn measure_block(
        &mut self,
        source: &impl TranscriptSource,
        index: usize,
        theme: &Theme,
    ) -> usize {
        if self.is_replaced(source, index) {
            self.resync(source);
        }
        let width = self.width;
        let block =
            self.cache
                .get_or_build(source.id(index), source.version(index), width, |width| {
                    source.build(index, width, theme)
                });
        let content_rows = block.layout.row_count();
        let rows = content_rows + usize::from(source.gap(index));
        if self.measured[index] != Some(width) {
            self.measured[index] = Some(width);
            self.measured_stats.0 += content_rows;
            self.measured_stats.1 += 1;
        }
        self.rows.set(index, rows);
        rows
    }

    /// Lays the viewport out: builds the blocks that will show and sets the
    /// scroll offset, keeping the top block in view when not at the bottom.
    fn layout(&mut self, source: &impl TranscriptSource, viewport: u16, theme: &Theme) {
        let anchor = match self.scroll.is_stuck_to_bottom() {
            true => None,
            false => self.rows.find(self.scroll.offset()),
        };
        let len = source.len();
        for _ in 0..MAX_LAYOUT_PASSES {
            let before = self.rows.total();
            match anchor {
                None => {
                    let mut filled = 0;
                    let mut index = len;
                    while index > 0 && filled < usize::from(viewport) {
                        index -= 1;
                        filled += self.measure_block(source, index, theme);
                    }
                    self.scroll.set_extent(self.rows.total(), viewport);
                }
                Some((index, row)) => {
                    let rows = self.measure_block(source, index, theme);
                    let offset = self.rows.prefix(index) + row.min(rows.saturating_sub(1));
                    self.scroll.set_extent(self.rows.total(), viewport);
                    self.scroll.scroll_to(offset);
                }
            }
            if self.rows.total() == before {
                break;
            }
        }
    }

    /// Scrolls a view of `viewport` rows to `target`, building the blocks
    /// around it so no estimate skews where it lands.
    fn settle(
        &mut self,
        source: &impl TranscriptSource,
        target: Target,
        viewport: u16,
        theme: &Theme,
    ) {
        self.resync(source);
        let (id, offset) = match target {
            Target::Block(id) | Target::Reveal(id) => (id, None),
            Target::Match(hit) => (hit.block, Some(hit.offset)),
        };
        let Some(index) = self.ids.iter().position(|known| *known == id) else {
            return;
        };
        self.layout(source, viewport, theme);
        let top = self.rows.find(self.scroll.offset());
        let height = usize::from(viewport);
        self.measure_block(source, index, theme);
        self.measure_run(source, index + 1..source.len(), height, theme);
        self.measure_run(source, (0..index).rev(), height, theme);
        let row_in_block = offset
            .and_then(|at| {
                let block = self.cache.get(id)?;
                block.layout.position_of(&block.text, at.line, at.offset)
            })
            .map_or(0, |position| position.row);
        let row = self.rows.prefix(index) + row_in_block;
        let shown = top.map_or(0, |(index, row)| self.rows.prefix(index) + row);
        let clear = height.saturating_sub(usize::from(self.covered)).max(1);
        let offset = match target {
            Target::Block(_) => row,
            Target::Match(_) if (shown..shown + clear).contains(&row) => shown,
            Target::Match(_) => row.saturating_sub(clear / 2),
            Target::Reveal(_) => {
                let rows = self
                    .cache
                    .get(id)
                    .map_or(0, |block| block.layout.row_count());
                // The least that shows its end, but never past its start.
                let with_end = (row + rows).saturating_sub(clear).min(row);
                shown.clamp(with_end, row)
            }
        };
        self.scroll.set_extent(self.rows.total(), viewport);
        self.scroll.scroll_to(offset);
    }

    /// Builds the blocks of `indices` in turn until they fill `rows` rows.
    fn measure_run(
        &mut self,
        source: &impl TranscriptSource,
        indices: impl Iterator<Item = usize>,
        rows: usize,
        theme: &Theme,
    ) {
        let mut filled = 0;
        for index in indices {
            if filled >= rows {
                return;
            }
            filled += self.measure_block(source, index, theme);
        }
    }

    // --------------------------------------------------------------------
    // Search
    // --------------------------------------------------------------------

    /// Goes to the nearest match toward `direction`, wrapping around, and
    /// has the next draw show it.
    fn find(
        &mut self,
        source: &impl TranscriptSource,
        direction: SearchDirection,
    ) -> Option<BlockHit> {
        let query = self.query.clone()?;
        if self.width == 0 || source.is_empty() {
            return None;
        }
        self.resync(source);
        let len = source.len();
        let from = self.search_start(direction, len - 1);
        // The first block is searched past `from` only, and once more whole
        // after every other, for the matches on the near side of it.
        let position = (0..=len).find_map(|distance| {
            let index = match direction {
                SearchDirection::Backward => (from.index + len - distance) % len,
                SearchDirection::Forward => (from.index + distance) % len,
            };
            let text = self.current_text(source, index);
            let mut starts = text.lines.iter().enumerate().flat_map(|(line, content)| {
                let matches = query.matches_in(&content.plain());
                matches.into_iter().map(move |range| LineOffset {
                    line,
                    offset: range.start,
                })
            });
            let offset = match direction {
                SearchDirection::Backward => starts
                    .take_while(|start| distance > 0 || *start < from.offset)
                    .last(),
                SearchDirection::Forward => {
                    starts.find(|start| distance > 0 || *start >= from.offset)
                }
            };
            offset.map(|offset| TextPosition { index, offset })
        })?;
        let hit = BlockHit {
            block: self.ids[position.index],
            index: self.committed + position.index,
            offset: position.offset,
            on_text: true,
        };
        self.found = Some(position);
        self.target = Some(Target::Match(hit));
        Some(hit)
    }

    /// Where a search toward `direction` starts: at the match it is at, or
    /// at the far edge of the rows drawn last, held to block `last`. Matches
    /// at or after it are ahead going forward, those before it going back.
    fn search_start(&self, direction: SearchDirection, last: usize) -> TextPosition {
        let end = LineOffset {
            line: usize::MAX,
            offset: usize::MAX,
        };
        if let Some(found) = self.found {
            let offset = match direction {
                SearchDirection::Backward => found.offset,
                SearchDirection::Forward => LineOffset {
                    offset: found.offset.offset + 1,
                    ..found.offset
                },
            };
            return TextPosition { offset, ..found };
        }
        let (edge, fallback) = match direction {
            SearchDirection::Backward => (
                self.visible.last(),
                TextPosition {
                    index: last,
                    offset: end,
                },
            ),
            SearchDirection::Forward => (self.visible.first(), TextPosition::default()),
        };
        let Some(edge) = edge.filter(|edge| edge.index <= last) else {
            return fallback;
        };
        let drawn = edge.row.and_then(|row| {
            let block = self.cache.get(self.ids[edge.index])?;
            block.layout.rows().get(row)
        });
        let offset = drawn.map_or(end, |row| LineOffset {
            line: row.line,
            offset: match direction {
                SearchDirection::Backward => row.range.end,
                SearchDirection::Forward => row.range.start,
            },
        });
        TextPosition {
            index: edge.index,
            offset,
        }
    }

    /// Block `index`'s text as the source has it now, unlike
    /// [`Transcript::block_text`], which may be an older version's.
    fn current_text(&self, source: &impl TranscriptSource, index: usize) -> Text {
        let (id, version) = (source.id(index), source.version(index));
        match self.cache.get_current(id, version, self.width) {
            Some(block) => block.text.clone(),
            None => source.build(index, self.width, &self.theme),
        }
    }

    // --------------------------------------------------------------------
    // Drawing
    // --------------------------------------------------------------------

    /// Draws the visible rows of `source` into `area`. On a screen with
    /// scrollback it first commits the leading final blocks there, then
    /// measures every block still shown, so [`Widget::measure`] is exact.
    fn draw_source(
        &mut self,
        source: &impl TranscriptSource,
        frame: &mut Frame<'_>,
        area: Rect,
        theme: &Theme,
    ) {
        self.set_theme(theme);
        self.area = area;
        frame.focus().register(self.id, area);
        if frame.has_scrollback() {
            self.commit_finished(source, frame, area.width, theme);
        }
        let source = &self.tail(source);
        self.fit(source, area.size());
        if frame.has_scrollback() {
            for index in 0..source.len() {
                self.measure_block(source, index, theme);
            }
        }
        if let Some(target) = self.target.take() {
            self.settle(source, target, area.height, theme);
        }
        self.layout(source, area.height, theme);
        self.visible.clear();
        let Some((mut index, mut row)) = self.rows.find(self.scroll.offset()) else {
            return;
        };
        let mut y = area.y;
        while y < area.bottom() && index < source.len() {
            let rows = self.measure_block(source, index, theme);
            while row < rows && y < area.bottom() {
                self.draw_row(
                    source,
                    frame,
                    Rect::new(area.x, y, area.width, 1),
                    index,
                    row,
                );
                y += 1;
                row += 1;
            }
            index += 1;
            row = 0;
        }
        self.scroll.set_extent(self.rows.total(), area.height);
    }

    /// Commits the leading final blocks of `source` not yet committed to
    /// `frame`'s scrollback, wrapped to `width`.
    fn commit_finished(
        &mut self,
        source: &impl TranscriptSource,
        frame: &mut Frame<'_>,
        width: u16,
        theme: &Theme,
    ) {
        while self.committed < source.len() && source.is_final(self.committed) {
            let index = self.committed;
            let block =
                self.cache
                    .get_or_build(source.id(index), source.version(index), width, |width| {
                        source.build(index, width, theme)
                    });
            frame.commit(block, source.gap(index));
            self.committed += 1;
        }
    }

    /// The blocks of `source` not committed to scrollback.
    fn tail<'a, S: TranscriptSource>(&self, source: &'a S) -> Tail<'a, S> {
        Tail {
            source,
            start: self.committed,
        }
    }

    /// Draws visual row `row` of block `index` into the one-row `area`.
    fn draw_row(
        &mut self,
        source: &impl TranscriptSource,
        frame: &mut Frame<'_>,
        area: Rect,
        index: usize,
        row: usize,
    ) {
        let Some(block) = self.cache.get(source.id(index)) else {
            return;
        };
        let layout_rows = block.layout.row_count();
        let visual = (row < layout_rows).then_some(row);
        self.visible.push(VisibleRow { index, row: visual });
        let Some(row) = visual else {
            return;
        };
        frame.draw_layout_row(area, block, row);
        let selection = self.selection.filter(|selection| !selection.is_empty());
        if selection.is_none() && self.query.is_none() {
            return;
        }
        let layout_row = &block.layout.rows()[row];
        let line = layout_row.line;
        let plain = block.text.lines[line].plain();
        let mut marks = Vec::new();
        for range in self.query.iter().flat_map(|query| query.matches_in(&plain)) {
            let start = LineOffset {
                line,
                offset: range.start,
            };
            let is_current = self.found
                == Some(TextPosition {
                    index,
                    offset: start,
                });
            marks.push((range.clone(), Role::Accent));
            if is_current {
                marks.push((range, Role::Selection));
            }
        }
        let covered = selection.and_then(|selection| selection.covered(index, line, &plain));
        marks.extend(covered.map(|range| (range, Role::Selection)));
        for (range, role) in marks {
            let from = range.start.max(layout_row.range.start);
            let to = range.end.min(layout_row.range.end);
            if from >= to {
                continue;
            }
            let cells = |text: &str| u16::try_from(width(text)).unwrap_or(u16::MAX);
            let start_col = cells(&plain[layout_row.range.start..from]);
            let end_col = cells(&plain[layout_row.range.start..to]);
            let x = area.x.saturating_add(layout_row.prefix + start_col);
            frame.patch_style(
                Rect::new(x, area.y, end_col - start_col, 1),
                self.theme.style(role),
            );
        }
    }

    // --------------------------------------------------------------------
    // Input
    // --------------------------------------------------------------------

    /// Reacts to `input` over `source`.
    fn handle_input(
        &mut self,
        source: &impl TranscriptSource,
        input: &Input,
        cx: &mut EventCx<'_>,
    ) -> TranscriptResponse {
        match input {
            Input::Wheel(wheel) if wheel.rows != 0 && self.area.contains(wheel.position) => {
                self.target = None;
                self.scroll.scroll_by(isize::from(wheel.rows) * WHEEL_ROWS);
                TranscriptResponse::Scrolled
            }
            Input::Key(key) if self.focused => self.press_key(source, *key, cx),
            Input::PointerButton(button) if button.button == PointerButton::Left => {
                match button.pressed {
                    true if self.area.contains(button.position) => {
                        self.press_at(source, button.position, cx.click_count())
                    }
                    true => TranscriptResponse::Ignored,
                    false if self.selecting => {
                        self.selecting = false;
                        self.autoscroll = None;
                        match self.selection().is_some() {
                            true => TranscriptResponse::SelectionChanged,
                            false => TranscriptResponse::Ignored,
                        }
                    }
                    false => TranscriptResponse::Ignored,
                }
            }
            Input::PointerMoved(moved)
                if self.selecting && moved.button == Some(PointerButton::Left) =>
            {
                self.drag_to(source, moved.position, cx)
            }
            Input::FocusGained
            | Input::FocusLost
            | Input::Key(_)
            | Input::Paste(_)
            | Input::PointerButton(_)
            | Input::PointerMoved(_)
            | Input::Resized(_)
            | Input::Wheel(_) => TranscriptResponse::Ignored,
        }
    }

    /// Carries out the action `key` is bound to over `source`; a copy goes
    /// to the clipboard through `cx`. A key beginning a bound sequence
    /// answers [`TranscriptResponse::Scrolled`], so the app leaves it alone,
    /// and waits for the next.
    fn press_key(
        &mut self,
        source: &impl TranscriptSource,
        key: Key,
        cx: &mut EventCx<'_>,
    ) -> TranscriptResponse {
        let action = match self.keys.press(&DEFAULT_KEYMAP, key).resolution {
            Resolution::Matched(action) => action,
            Resolution::Cancelled | Resolution::Pending => return TranscriptResponse::Scrolled,
            Resolution::NoMatch => return TranscriptResponse::Ignored,
        };
        match action {
            ScrollAction::Bottom => self.scroll.to_bottom(),
            ScrollAction::ClearSelection if self.selection().is_some() => {
                self.clear_selection();
                return TranscriptResponse::SelectionChanged;
            }
            ScrollAction::ClearSelection => return TranscriptResponse::Ignored,
            ScrollAction::Copy => {
                return match self.selected_text_in(source) {
                    Some(text) => {
                        cx.push(Effect::Copy(text));
                        TranscriptResponse::Copied
                    }
                    None => TranscriptResponse::Ignored,
                };
            }
            ScrollAction::FindNext | ScrollAction::FindPrevious if self.query.is_none() => {
                return TranscriptResponse::Ignored;
            }
            ScrollAction::FindNext => {
                self.find(source, SearchDirection::Forward);
                return TranscriptResponse::Scrolled;
            }
            ScrollAction::FindPrevious => {
                self.find(source, SearchDirection::Backward);
                return TranscriptResponse::Scrolled;
            }
            ScrollAction::LineDown => self.scroll.scroll_by(1),
            ScrollAction::LineUp => self.scroll.scroll_by(-1),
            ScrollAction::PageDown => self.scroll.page(1),
            ScrollAction::PageUp => self.scroll.page(-1),
            ScrollAction::Top => self.scroll.scroll_to(0),
        }
        self.target = None;
        TranscriptResponse::Scrolled
    }

    /// Starts a selection at `point` by the granularity `click_count` picks.
    fn press_at(
        &mut self,
        source: &impl TranscriptSource,
        point: Point,
        click_count: u8,
    ) -> TranscriptResponse {
        let Some(position) = self.position_at(point) else {
            self.clear_selection();
            return TranscriptResponse::Ignored;
        };
        let granularity = Granularity::from_clicks(click_count);
        let press = self.expand(source, position, granularity);
        self.autoscroll = None;
        self.press = Some(press);
        self.press_row = point.y;
        self.selecting = true;
        self.selection = Some(Selection {
            anchor: press.0,
            granularity,
            head: press.1,
        });
        let hit = self
            .hit_test(point)
            .filter(|_| granularity == Granularity::Cell);
        hit.map_or(
            TranscriptResponse::SelectionChanged,
            TranscriptResponse::Clicked,
        )
    }

    /// Moves the selection's head to `point`. Past the top or bottom it
    /// scrolls a row too, and goes on scrolling while the drag is held.
    fn drag_to(
        &mut self,
        source: &impl TranscriptSource,
        point: Point,
        cx: &EventCx<'_>,
    ) -> TranscriptResponse {
        let rows = self.rows_past_edge(point, cx.size());
        self.autoscroll = match self.autoscroll {
            _ if rows == 0 => None,
            // The next row is on its way: moving must not hurry it.
            Some(held) if held.at > cx.now() => Some(Autoscroll { point, ..held }),
            Some(_) | None => {
                self.scroll.scroll_by(rows);
                Some(Autoscroll {
                    at: cx.now() + AUTOSCROLL_INTERVAL,
                    point,
                })
            }
        };
        self.extend_selection(source, point)
    }

    /// Scrolls a row further when a drag held past an edge is due one, and
    /// says when the next is; `None` once there is nowhere left to scroll.
    fn continue_autoscroll(
        &mut self,
        source: &impl TranscriptSource,
        cx: &mut EventCx<'_>,
    ) -> Option<Instant> {
        let held = self.autoscroll?;
        if held.at > cx.now() {
            return Some(held.at);
        }
        let before = self.scroll.offset();
        self.scroll
            .scroll_by(self.rows_past_edge(held.point, cx.size()));
        let extended = self.extend_selection(source, held.point);
        cx.request_redraw();
        let goes_on = !extended.is_ignored() && self.scroll.offset() != before;
        self.autoscroll = goes_on.then(|| Autoscroll {
            at: cx.now() + AUTOSCROLL_INTERVAL,
            ..held
        });
        self.autoscroll.map(|held| held.at)
    }

    /// The rows a drag at `point` scrolls by: one up above the transcript,
    /// one down below it. A pointer cannot leave a `screen` whose edge the
    /// transcript touches, so there its first or last row counts as past it,
    /// except for a drag along the row it was pressed on.
    fn rows_past_edge(&self, point: Point, screen: Size) -> isize {
        let last = self.area.bottom().saturating_sub(1);
        let left_press_row = point.y != self.press_row;
        let at_top = self.area.y == 0 && point.y == 0 && left_press_row;
        let at_bottom = last + 1 >= screen.height && point.y == last && left_press_row;
        if point.y < self.area.y || at_top {
            -1
        } else if point.y > last || at_bottom {
            1
        } else {
            0
        }
    }

    /// Moves the selection's head to the text drawn nearest `point`.
    fn extend_selection(
        &mut self,
        source: &impl TranscriptSource,
        point: Point,
    ) -> TranscriptResponse {
        let (Some(press), Some(selection)) = (self.press, self.selection) else {
            return TranscriptResponse::Ignored;
        };
        let Some(position) = self.position_at(self.area.nearest(point)) else {
            return TranscriptResponse::Ignored;
        };
        let (start, end) = self.expand(source, position, selection.granularity);
        let (anchor, head) = match position < press.0 {
            true => (press.1, start),
            false => (press.0, end),
        };
        self.selection = Some(Selection {
            anchor,
            granularity: selection.granularity,
            head,
        });
        TranscriptResponse::SelectionChanged
    }

    /// The text position drawn at `point` last frame; a gap row is the end
    /// of its block's last line.
    fn position_at(&self, point: Point) -> Option<TextPosition> {
        if !self.area.contains(point) {
            return None;
        }
        let visible = self.visible.get(usize::from(point.y - self.area.y))?;
        let block = self.cache.get(*self.ids.get(visible.index)?)?;
        let offset = match visible.row {
            Some(row) => block.layout.offset_at(
                &block.text,
                RowCol {
                    col: point.x - self.area.x,
                    row,
                },
            )?,
            None => {
                let line = block.text.lines.len().saturating_sub(1);
                let offset = block
                    .text
                    .lines
                    .get(line)
                    .map_or(0, |last| last.plain().len());
                LineOffset { line, offset }
            }
        };
        Some(TextPosition {
            index: visible.index,
            offset,
        })
    }

    /// The span `granularity` grows `position` to: itself, its word, or
    /// its line.
    fn expand(
        &self,
        source: &impl TranscriptSource,
        position: TextPosition,
        granularity: Granularity,
    ) -> (TextPosition, TextPosition) {
        let at = |offset: usize| TextPosition {
            index: position.index,
            offset: LineOffset {
                line: position.offset.line,
                offset,
            },
        };
        let text = self.block_text(source, position.index);
        let plain = text
            .lines
            .get(position.offset.line)
            .map(|line| line.plain())
            .unwrap_or_default();
        match granularity {
            Granularity::Cell => (position, position),
            Granularity::Line => (at(0), at(plain.len())),
            Granularity::Word => {
                let (start, end) = word_bounds(&plain, position.offset.offset);
                (at(start), at(end))
            }
        }
    }

    /// Block `index`'s text, from the cache or built afresh. The cache is
    /// read by the source's id, so a block replaced off screen since the
    /// last sync is never read as the block it replaced.
    fn block_text(&self, source: &impl TranscriptSource, index: usize) -> Text {
        let cached = (index < source.len())
            .then(|| self.cache.get(source.id(index)))
            .flatten();
        match cached {
            Some(block) => block.text.clone(),
            None => source.build(index, self.width, &self.theme),
        }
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

/// The bytes of the word around `offset` in `line`; empty at a non-word
/// character.
fn word_bounds(line: &str, offset: usize) -> (usize, usize) {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let offset = offset.min(line.len());
    let start = line[..offset]
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_word(*c))
        .last()
        .map_or(offset, |(index, _)| index);
    let end = line[offset..]
        .char_indices()
        .find(|(_, c)| !is_word(*c))
        .map_or(line.len(), |(index, _)| offset + index);
    (start, end)
}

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
    use std::time::Instant;

    use crate::cell::CellBuffer;
    use crate::style::{Color, Style};
    use crate::text::{Line, Prefix, Span, Version};

    use super::*;
    use crate::backend::{ButtonInput, PointerMove, WheelInput};
    use crate::ui::{EventState, FocusTree, Overlay};

    /// Blocks of text, counting the builds; the first `finals` are final,
    /// each has `gap` blank rows after it, and each ends in a span linking to
    /// `link` when it is set.
    struct Blocks {
        builds: Cell<usize>,
        finals: usize,
        gap: u16,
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
        assert!(harness.transcript.cache.get(BlockId(2)).is_some());
        source.items.remove(2);
        let rows = harness.draw(&source);
        assert!(harness.transcript.cache.get(BlockId(2)).is_none());
        assert!(!rows.iter().any(|row| row.contains("block 2")));
    }

    #[test]
    fn test_block_replaced_off_screen_drops_its_cache_within_a_sweep() {
        let mut source = Blocks::new(40);
        let mut harness = Harness::new(Size::new(30, 6));
        harness.draw(&source);
        harness.transcript.scroll().scroll_to(0);
        harness.draw(&source);
        assert!(harness.transcript.cache.get(BlockId(2)).is_some());
        harness.transcript.scroll().scroll_to(30);
        harness.draw(&source);
        source.items[2] = (99, 0, String::from("tool finished"));
        for _ in 0..source.len().div_ceil(SWEEP_BLOCKS) {
            harness.draw(&source);
        }
        assert!(harness.transcript.cache.get(BlockId(2)).is_none());
        assert!(
            harness.transcript.cache.get(BlockId(99)).is_none(),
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
        assert!(harness.transcript.cache.get(BlockId(1)).is_none());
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
        let start = harness.transcript.autoscroll.expect("scrolling").at;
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
        assert!(harness.transcript.autoscroll.is_some());
        harness.input(&source, drag(0, 2), 1);
        assert!(harness.transcript.autoscroll.is_none(), "back inside");
        harness.input(&source, drag(0, 0), 1);
        harness.input(&source, button(0, 0, false), 1);
        assert!(harness.transcript.autoscroll.is_none(), "released");
        harness.input(&source, button(3, 0, true), 1);
        harness.input(&source, drag(9, 0), 1);
        assert!(harness.transcript.autoscroll.is_none(), "along the row");
    }
}
