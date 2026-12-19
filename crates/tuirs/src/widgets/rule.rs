//! [`Rule`]: a horizontal line across its area, with an optional title,
//! and [`Fill`]: a line of text whose background runs to the right edge,
//! as a band behind a heading or a selected row.

use tuirs_core::geometry::Rect;
use tuirs_core::style::Style;
use tuirs_core::text::Line;

use crate::app::{EventCx, Frame, Role, Theme, Widget, WidgetId};
use crate::backend::Input;

// ========================================================================
// Constants
// ========================================================================

/// The glyph a rule is drawn with.
const RULE_GLYPH: &str = "─";

/// The rule glyphs drawn left of a title.
const TITLE_LEAD: u16 = 2;

/// The blank drawn each side of a title.
const TITLE_PAD: &str = " ";

/// The rows a rule or a fill takes.
const ROW_HEIGHT: u16 = 1;

// ========================================================================
// Data Structures
// ========================================================================

/// A line whose background runs to the area's right edge.
#[derive(Clone, Debug)]
pub struct Fill {
    /// The widget's id.
    id: WidgetId,
    /// The text, its style the band's under its own.
    line: Line,
}

/// A horizontal line across the top row of its area.
#[derive(Clone, Debug)]
pub struct Rule {
    /// The widget's id.
    id: WidgetId,
    /// The title drawn into the line, near its left end.
    title: Option<Line>,
}

// ========================================================================
// Fill Implementations
// ========================================================================

impl Fill {
    /// `line` drawn over a band of `style` the width of the area.
    pub fn new(id: WidgetId, mut line: Line, style: Style) -> Self {
        line.style = style.patch(line.style);
        Self { id, line }
    }
}

impl Widget for Fill {
    type Response = ();
    type Output = ();

    fn id(&self) -> WidgetId {
        self.id
    }

    fn handle(&mut self, _input: &Input, _cx: &mut EventCx<'_>) {}

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, _theme: &Theme) {
        let (row, _) = area.split_top(ROW_HEIGHT);
        frame.fill(row, self.line.style);
        frame.draw_line(row, &self.line);
    }

    fn measure(&self, _width: u16, _theme: &Theme) -> usize {
        usize::from(ROW_HEIGHT)
    }
}

// ========================================================================
// Rule Implementations
// ========================================================================

impl Rule {
    /// A rule with no title.
    pub fn new(id: WidgetId) -> Self {
        Self { id, title: None }
    }

    /// The rule with `title` drawn into it.
    pub fn title(self, title: Line) -> Self {
        Self {
            title: Some(title),
            ..self
        }
    }
}

impl Widget for Rule {
    type Response = ();
    type Output = ();

    fn id(&self) -> WidgetId {
        self.id
    }

    fn handle(&mut self, _input: &Input, _cx: &mut EventCx<'_>) {}

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        let (row, _) = area.split_top(ROW_HEIGHT);
        let border = theme.style(Role::Border);
        frame.draw_str(row, &RULE_GLYPH.repeat(usize::from(row.width)), border);
        let Some(title) = &self.title else {
            return;
        };
        let (_, rest) = row.split_left(TITLE_LEAD);
        let (_, rest) = rest.split_left(frame.draw_str(rest, TITLE_PAD, border));
        let (_, rest) = rest.split_left(frame.draw_line(rest, title));
        frame.draw_str(rest, TITLE_PAD, border);
    }

    fn measure(&self, _width: u16, _theme: &Theme) -> usize {
        usize::from(ROW_HEIGHT)
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use tuirs_core::geometry::{Point, Size};
    use tuirs_core::style::Color;

    use super::*;
    use crate::testing::draw_widget;

    const BAND: Color = Color::Indexed(4);

    #[test]
    fn test_rule_spans_the_full_area_width_at_any_width() {
        for width in [1, 7, 80] {
            let mut rule = Rule::new(WidgetId::new("rule"));
            let buffer = draw_widget(&mut rule, Size::new(width, 2), &Theme::default());
            assert_eq!(buffer.row_text(0), RULE_GLYPH.repeat(usize::from(width)));
            assert_eq!(buffer.row_text(1).trim(), "", "one row only");
        }
    }

    #[test]
    fn test_titled_rule_still_reaches_both_edges() {
        let mut rule = Rule::new(WidgetId::new("rule")).title(Line::raw("Log"));
        let buffer = draw_widget(&mut rule, Size::new(12, 1), &Theme::default());
        assert_eq!(buffer.row_text(0), "── Log ─────");
    }

    #[test]
    fn test_fill_paints_the_band_to_the_right_edge_past_the_text() {
        let style = Style::new().bg(BAND);
        let mut fill = Fill::new(WidgetId::new("fill"), Line::raw("hi"), style);
        let buffer = draw_widget(&mut fill, Size::new(10, 2), &Theme::default());
        assert_eq!(buffer.row_text(0).trim_end(), "hi");
        for x in 0..10 {
            let cell = buffer.get(Point::new(x, 0)).expect("on screen");
            assert_eq!(cell.style.bg, Some(BAND), "column {x}");
        }
        let below = buffer.get(Point::new(0, 1)).expect("on screen");
        assert_eq!(below.style.bg, None, "the band is one row");
    }
}
