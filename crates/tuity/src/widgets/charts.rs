//! Small charts of the app's numbers, drawn in eighths of a cell:
//! [`Sparkline`], a series over time, its latest value at the right edge,
//! and [`BarChart`], a labelled bar per item.

use crate::geometry::Rect;
use crate::input::Input;
use crate::style::{Role, Theme};
use crate::text::width::width;
use crate::ui::{EventCx, Frame, Lent, Widget, WidgetId};

use super::progress::draw_filled;
use super::text_field::saturate;

// ========================================================================
// Constants
// ========================================================================

/// The glyphs of a cell filled one to eight eighths, from the bottom.
const BOTTOM_EIGHTHS: [&str; 8] = ["▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];

/// The blank columns between a bar and the texts beside it.
const TEXT_GAP: u16 = 1;

// ========================================================================
// Data Structures
// ========================================================================

/// A series of numbers as a row of columns, one per value.
#[derive(Clone, Debug)]
pub struct Sparkline {
    /// The widget's id.
    id: WidgetId,
    /// The value that fills the height, or the greatest in sight.
    most: Option<f64>,
}

/// Bars side by side with their labels and values, one row each.
#[derive(Clone, Debug)]
pub struct BarChart {
    /// The widget's id.
    id: WidgetId,
    /// The value that fills the width, or the greatest.
    most: Option<f64>,
}

/// One bar of a [`BarChart`].
#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    /// What it stands for.
    label: String,
    /// The colour it is drawn in.
    role: Role,
    /// What is written after it.
    text: String,
    /// How long it is.
    value: f64,
}

// ========================================================================
// Bar Implementations
// ========================================================================

impl Bar {
    /// A bar `value` long standing for `label`, the value written after it.
    pub fn new(label: impl Into<String>, value: f64) -> Self {
        Self {
            label: label.into(),
            role: Role::Accent,
            text: value.to_string(),
            value,
        }
    }

    /// This bar with `text` written after it in place of its value, as
    /// `1.2 GB`.
    #[must_use]
    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }

    /// This bar drawn as `role`, as [`Role::Error`] for one too long.
    #[must_use]
    pub fn role(mut self, role: Role) -> Self {
        self.role = role;
        self
    }
}

// ========================================================================
// BarChart Implementations
// ========================================================================

impl BarChart {
    /// A chart whose longest bar fills the width.
    pub fn new(id: WidgetId) -> Self {
        Self { id, most: None }
    }

    /// Scales the bars so `most` fills the width, or the greatest value when
    /// `None`.
    pub fn set_most(&mut self, most: Option<f64>) {
        self.most = most;
    }

    /// This chart lent `bars`, top to bottom, for one call.
    pub fn lend<'a>(&'a mut self, bars: &'a [Bar]) -> Lent<'a, Self, &'a [Bar]> {
        Lent::new(self, bars)
    }
}

impl Widget for Lent<'_, BarChart, &[Bar]> {
    type Response = ();
    type Output = ();

    fn id(&self) -> WidgetId {
        self.widget.id
    }

    fn handle(&mut self, _input: &Input, _cx: &mut EventCx<'_>) {}

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        let widest = |part: fn(&Bar) -> &str| {
            let widths = self.model.iter().map(|bar| width(part(bar)));
            match widths.max() {
                Some(columns @ 1..) => saturate(columns).saturating_add(TEXT_GAP),
                Some(0) | None => 0,
            }
        };
        let (labels, texts) = (widest(|bar| &bar.label), widest(|bar| &bar.text));
        let most = greatest(self.widget.most, self.model.iter().map(|bar| bar.value));
        for (y, bar) in (area.y..area.bottom()).zip(self.model) {
            let row = Rect::new(area.x, y, area.width, 1);
            let (label, rest) = row.split_left(labels);
            let (track, after) = rest.split_right(texts);
            frame.draw_str(label, &bar.label, theme.style(Role::Text));
            let style = theme.style(bar.role);
            let taken = match filled(bar.value, most) {
                Some(ratio) if !track.is_empty() => {
                    let mut taken = 0;
                    draw_filled(frame, track, ratio, |frame, area, glyphs| {
                        taken = frame.draw_str(area, glyphs, style);
                    });
                    taken
                }
                Some(_) | None => 0,
            };
            let gap = u16::from(taken > 0 && texts > 0);
            let text = Rect::new(track.x + taken + gap, y, after.width, 1);
            frame.draw_str(text.intersection(row), &bar.text, theme.style(Role::Dim));
        }
    }

    fn measure(&self, _width: u16, _theme: &Theme) -> usize {
        self.model.len()
    }
}

// ========================================================================
// Sparkline Implementations
// ========================================================================

impl Sparkline {
    /// A sparkline whose greatest value in sight fills the height.
    pub fn new(id: WidgetId) -> Self {
        Self { id, most: None }
    }

    /// Scales the columns so `most` fills the height, as 100 for a percent,
    /// or the greatest value in sight when `None`.
    pub fn set_most(&mut self, most: Option<f64>) {
        self.most = most;
    }

    /// This sparkline lent `values`, oldest first, for one call.
    pub fn lend<'a>(&'a mut self, values: &'a [f64]) -> Lent<'a, Self, &'a [f64]> {
        Lent::new(self, values)
    }
}

impl Widget for Lent<'_, Sparkline, &[f64]> {
    type Response = ();
    type Output = ();

    fn id(&self) -> WidgetId {
        self.widget.id
    }

    fn handle(&mut self, _input: &Input, _cx: &mut EventCx<'_>) {}

    /// Draws the latest values that fit, one per column.
    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        let first = self.model.len().saturating_sub(usize::from(area.width));
        let shown = &self.model[first..];
        let most = greatest(self.widget.most, shown.iter().copied());
        let left = area.right() - saturate(shown.len());
        let steps = BOTTOM_EIGHTHS.len();
        let all = usize::from(area.height) * steps;
        let style = theme.style(Role::Accent);
        for (x, value) in (left..area.right()).zip(shown) {
            let Some(ratio) = filled(*value, most) else {
                continue;
            };
            let least = usize::from(ratio > 0.0);
            let height = ((ratio * all as f32).round() as usize).max(least);
            for (row, y) in (area.y..area.bottom()).rev().enumerate() {
                let Some(part) = height.saturating_sub(row * steps).min(steps).checked_sub(1)
                else {
                    break;
                };
                frame.draw_str(Rect::new(x, y, 1, 1), BOTTOM_EIGHTHS[part], style);
            }
        }
    }

    fn measure(&self, _width: u16, _theme: &Theme) -> usize {
        1
    }
}

// ========================================================================
// Functions
// ========================================================================

/// What fills a chart: `most`, or the greatest of `values` when not set.
fn greatest(most: Option<f64>, values: impl Iterator<Item = f64>) -> f64 {
    most.unwrap_or_else(|| values.filter(|value| value.is_finite()).fold(0.0, f64::max))
}

/// How much of a chart `value` fills when `most` fills it all, 0 to 1:
/// nothing below zero, and `None` for a value that is not a number.
fn filled(value: f64, most: f64) -> Option<f32> {
    if value.is_nan() {
        return None;
    }
    let ratio = match most > 0.0 {
        true => (value / most).clamp(0.0, 1.0),
        false => 0.0,
    };
    Some(ratio as f32)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::geometry::Size;
    use crate::testing::draw_widget;

    use super::*;

    const ID: WidgetId = WidgetId::new("chart");

    fn spark(values: &[f64], most: Option<f64>, size: Size) -> Vec<String> {
        let mut sparkline = Sparkline::new(ID);
        sparkline.set_most(most);
        let buffer = draw_widget(&mut sparkline.lend(values), size, &Theme::default());
        (0..size.height).map(|y| buffer.row_text(y)).collect()
    }

    fn bars(bars: &[Bar], columns: u16) -> Vec<String> {
        let size = Size::new(columns, bars.len() as u16);
        let buffer = draw_widget(&mut BarChart::new(ID).lend(bars), size, &Theme::default());
        (0..size.height)
            .map(|y| buffer.row_text(y).trim_end().to_owned())
            .collect()
    }

    #[test]
    fn test_sparkline_scales_to_the_values_in_sight_latest_at_the_right() {
        let values = [800.0, 1.0, 4.0, 8.0];
        assert_eq!(spark(&values, None, Size::new(3, 1)), ["▁▄█"]);
        assert_eq!(spark(&values[1..], None, Size::new(5, 1)), ["  ▁▄█"]);
        assert_eq!(spark(&values[1..], Some(16.0), Size::new(3, 1)), ["▁▂▄"]);
    }

    #[test]
    fn test_sparkline_fills_rows_from_the_bottom() {
        let values = [4.0, 8.0, 12.0, 16.0];
        assert_eq!(spark(&values, None, Size::new(4, 2)), ["  ▄█", "▄███"]);
    }

    #[test]
    fn test_sparkline_draws_numbers_that_are_none_as_nothing() {
        let odd = [f64::NAN, -5.0, 0.0, f64::INFINITY, 1000.0, 0.001];
        assert_eq!(spark(&odd, None, Size::new(6, 1)), ["   ██▁"]);
        assert_eq!(spark(&[0.0, 0.0], None, Size::new(2, 1)), ["  "]);
        assert_eq!(spark(&[], None, Size::new(2, 1)), ["  "]);
    }

    #[test]
    fn test_bars_line_up_past_the_labels_with_their_values_after() {
        let bars_of = [Bar::new("rust", 8.0), Bar::new("c", 2.0).text("two")];
        assert_eq!(bars(&bars_of, 17), ["rust ████████ 8", "c    ██ two"]);
        assert_eq!(bars(&bars_of, 4), ["rust", "c"], "no room for bars");
    }
}
