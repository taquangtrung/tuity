//! [`Progress`]: a bar filled by how much of a task is done, to an eighth
//! of a cell, with a label before it and the percent after; or, while how
//! much is not known, a block going back and forth.

use std::time::{Duration, Instant};

use crate::geometry::Rect;
use crate::input::Input;
use crate::style::{Role, Theme};
use crate::text::width::width;
use crate::ui::{EventCx, Frame, Widget, WidgetId};

use super::text_field::saturate;

// ========================================================================
// Constants
// ========================================================================

/// How long the block of a bar of unknown length stays on each cell.
const STEP_INTERVAL: Duration = Duration::from_millis(100);

/// The columns that block takes.
const BLOCK_COLUMNS: u16 = 4;

/// The rows a bar takes.
const ONE_ROW: u16 = 1;

/// The columns of the percent after the bar: a blank and up to `100%`.
const PERCENT_COLUMNS: u16 = 5;

/// The fewest columns left for the bar when the label and percent show.
const LEAST_BAR: u16 = 4;

/// The blank columns after the label.
const LABEL_GAP: u16 = 1;

/// The glyphs of a cell filled one to eight eighths, from the left.
pub(super) const LEFT_EIGHTHS: [&str; 8] = ["▏", "▎", "▍", "▌", "▋", "▊", "▉", "█"];

/// What the part not done is drawn with.
const TRACK: &str = "─";

// ========================================================================
// Data Structures
// ========================================================================

/// A progress bar, one row tall.
#[derive(Clone, Debug)]
pub struct Progress {
    /// The widget's id.
    id: WidgetId,
    /// What is under way, drawn before the bar.
    label: String,
    /// How much is done, 0 to 1, or `None` when not known.
    ratio: Option<f32>,
    /// The frame time a bar of unknown length was first drawn at.
    started: Option<Instant>,
}

// ========================================================================
// Progress Implementations
// ========================================================================

impl Progress {
    /// A bar of a task whose progress is not known yet.
    pub fn new(id: WidgetId) -> Self {
        Self {
            id,
            label: String::new(),
            ratio: None,
            started: None,
        }
    }

    /// This bar with `label` before it.
    #[must_use]
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// Shows `label` before the bar from now on.
    pub fn set_label(&mut self, label: &str) {
        if self.label != label {
            label.clone_into(&mut self.label);
        }
    }

    /// This bar with `ratio` of the task done, as [`Progress::set_ratio`].
    #[must_use]
    pub fn ratio(mut self, ratio: f32) -> Self {
        self.set_ratio(Some(ratio));
        self
    }

    /// Shows `ratio` of the task done, held to 0 to 1, or a moving block
    /// when `None` or not a number.
    pub fn set_ratio(&mut self, ratio: Option<f32>) {
        self.ratio = ratio
            .filter(|ratio| !ratio.is_nan())
            .map(|ratio| ratio.clamp(0.0, 1.0));
        if self.ratio.is_some() {
            self.started = None;
        }
    }
}

impl Widget for Progress {
    type Response = ();
    type Output = ();

    fn id(&self) -> WidgetId {
        self.id
    }

    fn handle(&mut self, _input: &Input, _cx: &mut EventCx<'_>) {}

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        let (mut row, _) = area.split_top(ONE_ROW);
        let label = saturate(width(&self.label));
        if label > 0 && row.width >= label + LABEL_GAP + LEAST_BAR {
            frame.draw_str(row, &self.label, theme.style(Role::Text));
            (_, row) = row.split_left(label + LABEL_GAP);
        }
        let Some(ratio) = self.ratio else {
            let started = *self.started.get_or_insert(frame.now());
            let passed = frame.now().saturating_duration_since(started);
            draw_unknown(frame, row, passed, theme);
            return;
        };
        if row.width >= PERCENT_COLUMNS + LEAST_BAR {
            let (bar, after) = row.split_right(PERCENT_COLUMNS);
            let percent = format!("{:>5}", format!("{}%", percent(ratio)));
            frame.draw_str(after, &percent, theme.style(Role::Dim));
            row = bar;
        }
        draw_track(frame, row, theme);
        let filled = theme.style(Role::Accent);
        draw_filled(frame, row, ratio, |frame, area, glyphs| {
            frame.draw_str(area, glyphs, filled);
        });
    }

    fn measure(&self, _width: u16, _theme: &Theme) -> usize {
        usize::from(ONE_ROW)
    }

    /// The time the block next moves, while progress is not known.
    fn about_to_wait(&mut self, cx: &mut EventCx<'_>) -> Option<Instant> {
        let passed = cx.now().saturating_duration_since(self.started?);
        let steps = passed.as_nanos() / STEP_INTERVAL.as_nanos();
        let next = u32::try_from(steps + 1).unwrap_or(u32::MAX);
        Some(self.started? + STEP_INTERVAL * next)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The whole percent `ratio` is, 100 only when all is done.
fn percent(ratio: f32) -> u8 {
    (ratio * 100.0).floor() as u8
}

/// Passes `draw` the glyphs filling `ratio` of the top row of `area`, to the
/// nearest eighth of a cell; any progress at all shows at least one.
pub(super) fn draw_filled(
    frame: &mut Frame<'_>,
    area: Rect,
    ratio: f32,
    draw: impl FnOnce(&mut Frame<'_>, Rect, &str),
) {
    let steps = LEFT_EIGHTHS.len();
    let all = usize::from(area.width) * steps;
    let least = usize::from(ratio > 0.0);
    let filled = ((ratio * all as f32).round() as usize).clamp(least, all.max(least));
    let mut glyphs = LEFT_EIGHTHS[steps - 1].repeat(filled / steps);
    if let Some(part) = (filled % steps).checked_sub(1) {
        glyphs.push_str(LEFT_EIGHTHS[part]);
    }
    draw(frame, area, &glyphs);
}

/// Draws the track along the whole of `row`.
fn draw_track(frame: &mut Frame<'_>, row: Rect, theme: &Theme) {
    let track = TRACK.repeat(usize::from(row.width));
    frame.draw_str(row, &track, theme.style(Role::Border));
}

/// Draws the block where it is after `passed`, going back and forth in
/// `row`.
fn draw_unknown(frame: &mut Frame<'_>, row: Rect, passed: Duration, theme: &Theme) {
    draw_track(frame, row, theme);
    let columns = BLOCK_COLUMNS.min(row.width);
    let travel = u128::from(row.width - columns);
    let step = passed.as_nanos() / STEP_INTERVAL.as_nanos() % (2 * travel).max(1);
    let offset = saturate(step.min(2 * travel - step) as usize);
    let block = Rect::new(row.x + offset, row.y, columns, row.height);
    let glyphs = LEFT_EIGHTHS[LEFT_EIGHTHS.len() - 1].repeat(usize::from(columns));
    frame.draw_str(block, &glyphs, theme.style(Role::Accent));
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::geometry::Size;
    use crate::testing::{TestWindow, draw_widget};
    use crate::ui::Application;

    use super::*;

    const ID: WidgetId = WidgetId::new("progress");

    fn drawn(progress: Progress, columns: u16) -> String {
        let mut progress = progress;
        draw_widget(&mut progress, Size::new(columns, 1), &Theme::default()).row_text(0)
    }

    #[test]
    fn test_bar_fills_to_an_eighth_of_a_cell_and_says_the_percent() {
        assert_eq!(drawn(Progress::new(ID).ratio(0.0), 13), "────────   0%");
        assert_eq!(drawn(Progress::new(ID).ratio(0.5), 13), "████────  50%");
        assert_eq!(drawn(Progress::new(ID).ratio(0.57), 13), "████▌───  57%");
        assert_eq!(drawn(Progress::new(ID).ratio(1.0), 13), "████████ 100%");
    }

    #[test]
    fn test_only_a_finished_task_says_100_and_a_begun_one_shows() {
        assert!(drawn(Progress::new(ID).ratio(0.999), 13).ends_with(" 99%"));
        assert!(drawn(Progress::new(ID).ratio(0.0001), 13).starts_with('▏'));
    }

    #[test]
    fn test_ratios_out_of_range_are_held_and_nan_is_unknown() {
        assert_eq!(drawn(Progress::new(ID).ratio(7.0), 13), "████████ 100%");
        assert_eq!(drawn(Progress::new(ID).ratio(-1.0), 13), "────────   0%");
        assert_eq!(drawn(Progress::new(ID).ratio(f32::NAN), 6), "████──");
    }

    #[test]
    fn test_label_and_percent_give_way_to_the_bar_when_narrow() {
        let bar = |columns| drawn(Progress::new(ID).label("Copying").ratio(1.0), columns);
        assert_eq!(bar(17), "Copying ████ 100%");
        assert_eq!(bar(12), "Copying ████");
        assert_eq!(bar(9), "████ 100%");
        assert_eq!(bar(3), "███");
        assert_eq!(bar(0), "");
    }

    struct Waiting(Progress);

    impl Application for Waiting {
        type Message = ();

        fn handle(&mut self, _input: &Input, _cx: &mut EventCx<'_>) {}

        fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}

        fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
            self.0.draw(frame, frame.area(), theme);
        }

        fn about_to_wait(&mut self, cx: &mut EventCx<'_>) -> Option<Instant> {
            self.0.about_to_wait(cx)
        }
    }

    #[test]
    fn test_unknown_progress_moves_there_and_back_by_itself() {
        let mut window = TestWindow::new(Waiting(Progress::new(ID)), Size::new(6, 1));
        let mut seen = vec![window.rows()[0].clone()];
        for _ in 0..4 {
            window.advance(STEP_INTERVAL);
            seen.push(window.rows()[0].clone());
        }
        assert_eq!(seen, ["████──", "─████─", "──████", "─████─", "████──"]);
    }
}
