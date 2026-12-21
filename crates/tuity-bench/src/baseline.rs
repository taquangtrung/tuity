//! The baseline render path: what an app that caches nothing does per frame,
//! drawn with tuity's own wrapping and cells so only the caching differs
//! from the tuity path.

use std::time::Instant;

use tuity::backend::{Screen, Surface};
use tuity::geometry::{Rect, Size};
use tuity::style::ColorDepth;
use tuity::text::{CachedBlock, WrapMode, wrap};
use tuity::ui::{FocusTree, Frame, Overlay};

use super::tuity_path::item_text;
use super::{Fixture, RenderPath};

// ========================================================================
// Data Structures
// ========================================================================

/// The baseline: every frame it rebuilds every item's lines, wraps every
/// line at the current width, and repaints every cell of the screen.
#[derive(Debug)]
pub struct RebuildBaseline {
    /// The focus tree frames register with.
    focus: FocusTree,
    /// The overlay frames composite.
    overlay: Overlay,
    /// The screen drawn into.
    pub(crate) screen: Screen<Vec<u8>>,
}

// ========================================================================
// RebuildBaseline Implementations
// ========================================================================

impl RebuildBaseline {
    /// A baseline drawing into an in-memory screen of `size`.
    pub fn new(size: Size) -> Self {
        Self {
            focus: FocusTree::new(),
            overlay: Overlay::new(),
            screen: Screen::new(Vec::new(), size, ColorDepth::TrueColor),
        }
    }
}

impl RenderPath for RebuildBaseline {
    /// Builds and wraps the whole transcript, as an app with no layout
    /// cache does, then draws the `size.height` rows that end `scroll` rows
    /// above the bottom (or the top rows, when the transcript is shorter),
    /// and repaints the whole screen rather than only the changed cells.
    fn frame(&mut self, fixture: &Fixture, size: Size, scroll: usize) {
        if self.screen.size() != size {
            self.screen.resize(size);
        }
        let blocks: Vec<CachedBlock> = fixture
            .items
            .iter()
            .map(|item| {
                let text = item_text(item);
                let layout = wrap(&text, size.width, WrapMode::Word);
                CachedBlock { layout, text }
            })
            .collect();
        let total: usize = blocks.iter().map(|block| block.layout.row_count()).sum();
        let height = usize::from(size.height);
        let first = total.saturating_sub(height + scroll);
        let visible = blocks
            .iter()
            .flat_map(|block| (0..block.layout.row_count()).map(move |row| (block, row)))
            .skip(first)
            .take(height);
        let buffer = self.screen.begin_frame(0);
        self.focus.begin_frame();
        let mut frame = Frame::new(buffer, &mut self.overlay, &mut self.focus, Instant::now());
        for (y, (block, row)) in (0..size.height).zip(visible) {
            frame.draw_layout_row(Rect::new(0, y, size.width, 1), block, row);
        }
        frame.finish();
        self.focus.end_frame();
        self.screen.invalidate();
        self.screen.present().expect("an in-memory write");
        self.screen.writer_mut().clear();
    }
}
