//! [`Paragraph`]: styled text wrapped to its area's width, its layout kept
//! between frames and rebuilt only when the text, the wrap mode, or the
//! width changes.

use crate::geometry::Rect;
use crate::style::Theme;
use crate::text::{CachedBlock, Text, WrapMode, wrap};

use crate::backend::Input;
use crate::ui::{EventCx, Frame, Widget, WidgetId};

// ========================================================================
// Data Structures
// ========================================================================

/// Wrapped text, drawn from its first row.
#[derive(Clone, Debug)]
pub struct Paragraph {
    /// The text and its layout at the last width drawn.
    block: CachedBlock,
    /// The widget's id.
    id: WidgetId,
    /// Where lines may break.
    wrap: WrapMode,
}

// ========================================================================
// Paragraph Implementations
// ========================================================================

impl Paragraph {
    /// A paragraph showing `text`, wrapped by word.
    pub fn new(id: WidgetId, text: Text) -> Self {
        let mode = WrapMode::default();
        Self {
            block: CachedBlock {
                layout: wrap(&text, 0, mode),
                text,
            },
            id,
            wrap: mode,
        }
    }

    /// The paragraph wrapped by `mode`.
    #[must_use]
    pub fn wrap(mut self, mode: WrapMode) -> Self {
        self.wrap = mode;
        self.relayout(self.block.layout.width());
        self
    }

    /// Replaces the text shown.
    pub fn set_text(&mut self, text: Text) {
        self.block.text = text;
        self.relayout(self.block.layout.width());
    }

    /// Wraps the text to `width` again.
    fn relayout(&mut self, width: u16) {
        self.block.layout = wrap(&self.block.text, width, self.wrap);
    }
}

impl Widget for Paragraph {
    type Response = ();
    type Output = ();

    fn id(&self) -> WidgetId {
        self.id
    }

    fn handle(&mut self, _input: &Input, _cx: &mut EventCx<'_>) {}

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, _theme: &Theme) {
        if self.block.layout.width() != area.width {
            self.relayout(area.width);
        }
        frame.draw_layout(area, &self.block, 0);
    }

    fn measure(&self, width: u16, _theme: &Theme) -> usize {
        match self.block.layout.width() == width {
            true => self.block.layout.row_count(),
            false => wrap(&self.block.text, width, self.wrap).row_count(),
        }
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::geometry::Size;

    use super::*;
    use crate::testing::draw_widget;

    const WIDTH: u16 = 10;

    fn drawn_rows(paragraph: &mut Paragraph, width: u16) -> usize {
        let buffer = draw_widget(paragraph, Size::new(width, 8), &Theme::default());
        (0..buffer.size().height)
            .filter(|y| !buffer.row_text(*y).trim().is_empty())
            .count()
    }

    #[test]
    fn test_paragraph_measure_equals_rows_drawn() {
        let theme = Theme::default();
        let text = Text::raw("alpha beta gamma delta\nshort");
        let mut paragraph = Paragraph::new(WidgetId::new("p"), text);
        assert_eq!(paragraph.measure(WIDTH, &theme), 4, "before any draw");
        assert_eq!(drawn_rows(&mut paragraph, WIDTH), 4);
        assert_eq!(paragraph.measure(WIDTH * 3, &theme), 2, "another width");
        assert_eq!(drawn_rows(&mut paragraph, WIDTH * 3), 2);
        paragraph.set_text(Text::raw("one\ntwo\nthree"));
        assert_eq!(paragraph.measure(WIDTH * 3, &theme), 3, "new text");
        assert_eq!(drawn_rows(&mut paragraph, WIDTH * 3), 3);
    }

    #[test]
    fn test_paragraph_without_wrapping_draws_one_row_per_line() {
        let text = Text::raw("alpha beta gamma delta\nshort");
        let mut paragraph = Paragraph::new(WidgetId::new("p"), text).wrap(WrapMode::None);
        assert_eq!(paragraph.measure(WIDTH, &Theme::default()), 2);
        let buffer = draw_widget(&mut paragraph, Size::new(WIDTH, 3), &Theme::default());
        assert_eq!(buffer.row_text(0), "alpha beta");
        assert_eq!(buffer.row_text(1).trim_end(), "short");
    }
}
