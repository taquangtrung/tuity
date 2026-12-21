//! [`Spinner`]: the theme's spinner frames, one per [`SPINNER_INTERVAL`].
//! The frame shown depends only on the time passed since the spinner was
//! first drawn, so redrawing it for another reason never speeds it up.

use std::time::{Duration, Instant};

use crate::geometry::Rect;
use crate::style::{Role, Theme};

use crate::backend::Input;
use crate::ui::{EventCx, Frame, Widget, WidgetId};

// ========================================================================
// Constants
// ========================================================================

/// How long each spinner frame shows.
pub const SPINNER_INTERVAL: Duration = Duration::from_millis(100);

/// The rows a spinner takes.
const ONE_ROW: usize = 1;

// ========================================================================
// Data Structures
// ========================================================================

/// An animated busy sign, one cell wide.
#[derive(Clone, Debug)]
pub struct Spinner {
    /// The widget's id.
    id: WidgetId,
    /// The frame time it was first drawn at.
    started: Option<Instant>,
}

// ========================================================================
// Spinner Implementations
// ========================================================================

impl Spinner {
    /// A spinner that starts turning when it is first drawn.
    pub fn new(id: WidgetId) -> Self {
        Self { id, started: None }
    }
}

impl Widget for Spinner {
    type Response = ();
    type Output = ();

    fn id(&self) -> WidgetId {
        self.id
    }

    fn handle(&mut self, _input: &Input, _cx: &mut EventCx<'_>) {}

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        let now = frame.now();
        let started = *self.started.get_or_insert(now);
        let frames = theme.spinner();
        if frames.is_empty() {
            return;
        }
        let passed = now.saturating_duration_since(started);
        let ticks = passed.as_nanos() / SPINNER_INTERVAL.as_nanos();
        let index = (ticks % frames.len() as u128) as usize;
        frame.draw_str(area, &frames[index], theme.style(Role::Accent));
    }

    fn measure(&self, _width: u16, _theme: &Theme) -> usize {
        ONE_ROW
    }

    /// The time the next frame is due, once the spinner has been drawn.
    fn about_to_wait(&mut self, cx: &mut EventCx<'_>) -> Option<Instant> {
        let started = self.started?;
        let passed = cx.now().saturating_duration_since(started);
        let into_frame = passed.as_nanos() % SPINNER_INTERVAL.as_nanos();
        let into_frame = Duration::from_nanos(into_frame as u64);
        Some(cx.now() + (SPINNER_INTERVAL - into_frame))
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::cell::CellBuffer;
    use crate::geometry::Size;

    use super::*;
    use crate::ui::{EventState, FocusTree, Overlay};

    fn glyph_at(spinner: &mut Spinner, now: Instant) -> String {
        let mut buffer = CellBuffer::new(Size::new(1, 1));
        let mut overlay = Overlay::new();
        let mut focus = FocusTree::new();
        let mut frame = Frame::new(&mut buffer, &mut overlay, &mut focus, now);
        let area = frame.area();
        spinner.draw(&mut frame, area, &Theme::default());
        frame.finish();
        buffer.row_text(0)
    }

    #[test]
    fn test_spinner_frame_depends_only_on_the_time_passed() {
        let base = Instant::now();
        let later = base + Duration::from_secs(7);
        let passed = SPINNER_INTERVAL * 3 + SPINNER_INTERVAL / 2;
        let mut early = Spinner::new(WidgetId::new("a"));
        let mut late = Spinner::new(WidgetId::new("b"));
        let first = glyph_at(&mut early, base);
        assert_eq!(glyph_at(&mut late, later), first, "both start at frame 0");
        let early_glyph = glyph_at(&mut early, base + passed);
        assert_eq!(glyph_at(&mut early, base + passed), early_glyph, "a redraw");
        assert_eq!(glyph_at(&mut late, later + passed), early_glyph);
        assert_eq!(early_glyph, Theme::default().spinner()[3]);
    }

    #[test]
    fn test_spinner_wakes_at_the_next_frame_boundary() {
        let base = Instant::now();
        let mut spinner = Spinner::new(WidgetId::new("s"));
        let mut focus = FocusTree::new();
        let mut state = EventState::new(base, Size::new(1, 1));
        let mut cx = EventCx::new(&mut state, &mut focus);
        assert_eq!(spinner.about_to_wait(&mut cx), None, "not drawn yet");
        glyph_at(&mut spinner, base);
        let now = base + SPINNER_INTERVAL * 2 + SPINNER_INTERVAL / 4;
        let mut state = EventState::new(now, Size::new(1, 1));
        let mut cx = EventCx::new(&mut state, &mut focus);
        let next = spinner.about_to_wait(&mut cx);
        assert_eq!(next, Some(base + SPINNER_INTERVAL * 3));
    }
}
