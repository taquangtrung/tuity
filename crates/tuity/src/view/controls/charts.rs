//! [`sparkline`] and [`bar_chart`]: small charts of the app's numbers.

use std::marker::PhantomData;

use crate::geometry::Rect;
use crate::input::Input;
use crate::style::Theme;
use crate::ui::{EventCx, Frame, Widget, WidgetId};
use crate::view::{Calls, Control, Element};
use crate::widgets::{Bar, BarChart, Sparkline};

// ========================================================================
// Data Structures
// ========================================================================

/// A bar chart element.
#[derive(Debug)]
pub struct BarChartControl<'a, A> {
    /// The app it is drawn for.
    app: PhantomData<fn(&mut A)>,
    /// The app's bars.
    bars: &'a [Bar],
    /// The value that fills the width, or the greatest.
    most: Option<f64>,
}

/// A sparkline element.
#[derive(Debug)]
pub struct SparklineControl<'a, A> {
    /// The app it is drawn for.
    app: PhantomData<fn(&mut A)>,
    /// The value that fills the height, or the greatest in sight.
    most: Option<f64>,
    /// The app's values, oldest first.
    values: &'a [f64],
}

// ========================================================================
// BarChartControl Implementations
// ========================================================================

impl<A> BarChartControl<'_, A> {
    /// Scales the bars so `most` fills the width.
    #[must_use]
    pub fn most(mut self, most: f64) -> Self {
        self.most = Some(most);
        self
    }
}

impl<A: 'static> Control<A> for BarChartControl<'_, A> {
    type Widget = BarChart;

    fn create(&self, id: WidgetId) -> BarChart {
        BarChart::new(id)
    }

    fn sync(&self, widget: &mut BarChart) {
        widget.set_most(self.most);
    }

    fn handle(
        &self,
        _widget: &mut BarChart,
        _input: &Input,
        _cx: &mut EventCx<'_>,
        _calls: &mut Calls<A>,
    ) -> bool {
        false
    }

    fn draw(&self, widget: &mut BarChart, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        widget.lend(self.bars).draw(frame, area, theme);
    }

    fn measure(&self, _widget: &BarChart, _width: u16, _theme: &Theme) -> usize {
        self.bars.len()
    }
}

impl<'a, A: 'static> From<BarChartControl<'a, A>> for Element<'a, A> {
    fn from(control: BarChartControl<'a, A>) -> Self {
        Element::control(control)
    }
}

// ========================================================================
// SparklineControl Implementations
// ========================================================================

impl<A> SparklineControl<'_, A> {
    /// Scales the columns so `most` fills the height, as 100 for a percent.
    #[must_use]
    pub fn most(mut self, most: f64) -> Self {
        self.most = Some(most);
        self
    }
}

impl<A: 'static> Control<A> for SparklineControl<'_, A> {
    type Widget = Sparkline;

    fn create(&self, id: WidgetId) -> Sparkline {
        Sparkline::new(id)
    }

    fn sync(&self, widget: &mut Sparkline) {
        widget.set_most(self.most);
    }

    fn handle(
        &self,
        _widget: &mut Sparkline,
        _input: &Input,
        _cx: &mut EventCx<'_>,
        _calls: &mut Calls<A>,
    ) -> bool {
        false
    }

    fn draw(&self, widget: &mut Sparkline, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        widget.lend(self.values).draw(frame, area, theme);
    }

    fn measure(&self, _widget: &Sparkline, _width: u16, _theme: &Theme) -> usize {
        1
    }
}

impl<'a, A: 'static> From<SparklineControl<'a, A>> for Element<'a, A> {
    fn from(control: SparklineControl<'a, A>) -> Self {
        Element::control(control)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// A row per bar of `bars`, the longest filling the width unless
/// [`BarChartControl::most`] says what does.
pub fn bar_chart<A>(bars: &[Bar]) -> BarChartControl<'_, A> {
    BarChartControl {
        app: PhantomData,
        bars,
        most: None,
    }
}

/// `values`, oldest first, as columns side by side, one row tall unless the
/// element is given a height.
pub fn sparkline<A>(values: &[f64]) -> SparklineControl<'_, A> {
    SparklineControl {
        app: PhantomData,
        most: None,
        values,
    }
}
