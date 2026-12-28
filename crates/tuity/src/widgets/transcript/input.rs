//! What a transcript does with input: scrolling, the keys bound to it, and
//! the pointer selecting text.

use std::mem;
use std::sync::LazyLock;
use std::time::Instant;

use crate::geometry::Point;
use crate::key::{Key, Keymap, Resolution};
use crate::text::{BlockId, LineOffset, RowCol, is_word_char};

use super::search::SearchDirection;
use super::selection::{Granularity, TextPosition};
use super::source::TranscriptSource;
use super::{BlockFold, Transcript, TranscriptResponse};
use crate::input::{Input, PointerButton};
use crate::ui::{Effect, EventCx, Response};
use crate::widgets::ScrollAction;

// ========================================================================
// Constants
// ========================================================================

/// The rows one wheel notch scrolls.
const WHEEL_ROWS: isize = 3;

/// The keymap a transcript without one of its own uses.
static DEFAULT_KEYMAP: LazyLock<Keymap<ScrollAction>> = LazyLock::new(Transcript::default_keymap);

// ========================================================================
// Transcript Implementations
// ========================================================================

impl Transcript {
    /// Reacts to `input` over `source`.
    pub(super) fn handle_input(
        &mut self,
        source: &impl TranscriptSource,
        input: &Input,
        cx: &mut EventCx<'_>,
    ) -> TranscriptResponse {
        self.folds_toggled.clear();
        match input {
            Input::Wheel(wheel) if wheel.rows != 0 && self.area.contains(wheel.position) => {
                self.target = None;
                self.scroll.scroll_by(isize::from(wheel.rows) * WHEEL_ROWS);
                TranscriptResponse::Scrolled
            }
            Input::Key(key) if self.focused => self.press_key(source, *key, cx),
            Input::PointerButton(button) if button.button == PointerButton::Left => {
                let fold_pressed = mem::take(&mut self.fold_pressed);
                match button.pressed {
                    true if self.area.contains(button.position) => {
                        self.press_at(source, button.position, cx.click_count())
                    }
                    true => TranscriptResponse::Ignored,
                    false if self.selection.is_held() => {
                        self.selection.release();
                        match self.selection().is_some() {
                            true => TranscriptResponse::SelectionChanged,
                            false => TranscriptResponse::Ignored,
                        }
                    }
                    // The fold took the press, so the whole click is its own.
                    false if fold_pressed => TranscriptResponse::Scrolled,
                    false => TranscriptResponse::Ignored,
                }
            }
            Input::PointerMoved(moved)
                if self.selection.is_held() && moved.button == Some(PointerButton::Left) =>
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
            ScrollAction::ToggleFolds => {
                let blocks = self.foldable_in_view();
                let unfold = blocks.iter().any(|id| !self.is_unfolded(*id));
                return self.toggle_folds(&blocks, unfold);
            }
            ScrollAction::Top => self.scroll.scroll_to(0),
        }
        self.target = None;
        TranscriptResponse::Scrolled
    }

    /// The blocks drawn last frame that have a fold line, top first.
    fn foldable_in_view(&self) -> Vec<BlockId> {
        let mut indices: Vec<usize> = self.visible.iter().map(|row| row.index).collect();
        indices.dedup();
        indices
            .into_iter()
            .filter(|index| self.blocks.has_fold_line(*index))
            .filter_map(|index| self.blocks.id(index))
            .collect()
    }

    /// Shows each of `blocks` whole, or folds it, keeping the first that
    /// changes in view, and notes those that changed.
    fn toggle_folds(&mut self, blocks: &[BlockId], unfolded: bool) -> TranscriptResponse {
        for &block in blocks {
            if self.is_unfolded(block) != unfolded {
                self.set_unfolded(block, unfolded);
                self.folds_toggled.push(BlockFold { block, unfolded });
            }
        }
        let Some(first) = self.folds_toggled.first() else {
            return TranscriptResponse::Ignored;
        };
        self.reveal_block(first.block);
        TranscriptResponse::FoldToggled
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
        if self
            .blocks
            .is_fold_line(position.index, position.offset.line)
            && let Some(id) = self.blocks.id(position.index)
        {
            self.fold_pressed = true;
            return self.toggle_folds(&[id], !self.is_unfolded(id));
        }
        let granularity = Granularity::from_clicks(click_count);
        let ends = self.expand(source, position, granularity);
        self.selection.press(ends, granularity, point.y);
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
        let rows = self.selection.rows_past_edge(self.area, point, cx.size());
        if self.selection.hold_at(point, rows, cx.now()) {
            self.scroll.scroll_by(rows);
        }
        self.extend_selection(source, point)
    }

    /// Scrolls a row further when a drag held past an edge is due one, and
    /// says when the next is; `None` once there is nowhere left to scroll.
    pub(super) fn continue_autoscroll(
        &mut self,
        source: &impl TranscriptSource,
        cx: &mut EventCx<'_>,
    ) -> Option<Instant> {
        let held = self.selection.autoscroll()?;
        if held.at > cx.now() {
            return Some(held.at);
        }
        let before = self.scroll.offset();
        let rows = self
            .selection
            .rows_past_edge(self.area, held.point, cx.size());
        self.scroll.scroll_by(rows);
        let extended = self.extend_selection(source, held.point);
        cx.request_redraw();
        let goes_on = !extended.is_ignored() && self.scroll.offset() != before;
        self.selection.continue_scrolling(goes_on, cx.now());
        self.selection.autoscroll().map(|held| held.at)
    }

    /// Moves the selection's head to the text drawn nearest `point`.
    fn extend_selection(
        &mut self,
        source: &impl TranscriptSource,
        point: Point,
    ) -> TranscriptResponse {
        let Some(granularity) = self.selection.granularity() else {
            return TranscriptResponse::Ignored;
        };
        let Some(position) = self.position_at(self.area.nearest(point)) else {
            return TranscriptResponse::Ignored;
        };
        let ends = self.expand(source, position, granularity);
        self.selection.extend(position, ends);
        TranscriptResponse::SelectionChanged
    }

    /// The text position drawn at `point` last frame; a gap row is the end
    /// of its block's last line.
    pub(super) fn position_at(&self, point: Point) -> Option<TextPosition> {
        if !self.area.contains(point) {
            return None;
        }
        let visible = self.visible.get(usize::from(point.y - self.area.y))?;
        let block = self.blocks.built_at(visible.index)?;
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
        let text = self.blocks.drawn_text(source, position.index);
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
}

// ========================================================================
// Functions
// ========================================================================

/// The bytes of the word around `offset` in `line`; empty at a non-word
/// character.
fn word_bounds(line: &str, offset: usize) -> (usize, usize) {
    let offset = offset.min(line.len());
    let start = line[..offset]
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_word_char(*c))
        .last()
        .map_or(offset, |(index, _)| index);
    let end = line[offset..]
        .char_indices()
        .find(|(_, c)| !is_word_char(*c))
        .map_or(line.len(), |(index, _)| offset + index);
    (start, end)
}
