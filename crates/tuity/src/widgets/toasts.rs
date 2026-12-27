//! [`Toasts`]: short notices the app raises, and [`ToastStack`], which
//! shows them above everything in the bottom right corner of the screen,
//! each for its own while. The app only adds them: a notice leaves by
//! itself, timed from the first frame that showed it.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use crate::geometry::Rect;
use crate::input::Input;
use crate::style::{Role, Theme};
use crate::text::{CachedBlock, Text, WrapMode, wrap};
use crate::ui::{EventCx, Frame, Lent, Widget, WidgetId};

use super::text_field::saturate;

// ========================================================================
// Constants
// ========================================================================

/// How long a toast shows unless it says otherwise.
const DEFAULT_DURATION: Duration = Duration::from_secs(4);

/// The most toasts kept; a new one pushes the oldest out.
const MOST_KEPT: usize = 8;

/// The most columns a toast's text takes before it wraps.
const MOST_COLUMNS: u16 = 48;

/// The columns around the text: the bar, a blank, and a blank after.
const SIDE_COLUMNS: u16 = 3;

/// The columns left of the text.
const LEAD_COLUMNS: u16 = 2;

/// The blank columns right of a toast and rows between two.
const MARGIN: u16 = 1;

/// What a toast's edge is drawn with, in the colour of its kind.
const EDGE: &str = "▌";

// ========================================================================
// Data Structures
// ========================================================================

/// One notice.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Toast {
    /// How long it shows.
    duration: Duration,
    /// What kind of news it is, for the colour of its edge.
    role: Role,
    /// What it says.
    text: String,
}

/// The notices raised lately, kept by the app.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Toasts {
    /// The notices with their numbers, oldest first.
    kept: VecDeque<(u64, Toast)>,
    /// The number the next one gets.
    next: u64,
}

/// Shows the app's [`Toasts`], lent for each call.
#[derive(Clone, Debug)]
pub struct ToastStack {
    /// The widget's id.
    id: WidgetId,
    /// When each notice kept was first shown, by number.
    shown: HashMap<u64, Instant>,
}

// ========================================================================
// Toast Implementations
// ========================================================================

impl Toast {
    /// A neutral notice saying `text`.
    pub fn info(text: impl Into<String>) -> Self {
        Self::of(Role::Info, text)
    }

    /// Good news saying `text`.
    pub fn success(text: impl Into<String>) -> Self {
        Self::of(Role::Success, text)
    }

    /// A warning saying `text`.
    pub fn warning(text: impl Into<String>) -> Self {
        Self::of(Role::Warning, text)
    }

    /// An error saying `text`.
    pub fn error(text: impl Into<String>) -> Self {
        Self::of(Role::Error, text)
    }

    /// This notice showing for `duration`.
    #[must_use]
    pub fn lasting(mut self, duration: Duration) -> Self {
        self.duration = duration;
        self
    }

    /// A notice saying `text`, its edge drawn as `role`.
    fn of(role: Role, text: impl Into<String>) -> Self {
        Self {
            duration: DEFAULT_DURATION,
            role,
            text: text.into(),
        }
    }
}

// ========================================================================
// Toasts Implementations
// ========================================================================

impl Toasts {
    /// No notices.
    pub fn new() -> Self {
        Self::default()
    }

    /// Raises `toast`. Only the latest few are kept, so an app never has to
    /// take one away.
    pub fn push(&mut self, toast: Toast) {
        self.kept.push_back((self.next, toast));
        self.next += 1;
        if self.kept.len() > MOST_KEPT {
            self.kept.pop_front();
        }
    }

    /// Takes every notice off the screen.
    pub fn clear(&mut self) {
        self.kept.clear();
    }
}

// ========================================================================
// ToastStack Implementations
// ========================================================================

impl ToastStack {
    /// A stack that has shown nothing yet.
    pub fn new(id: WidgetId) -> Self {
        Self {
            id,
            shown: HashMap::new(),
        }
    }

    /// This stack lent `toasts`, the notices it shows, for one call.
    pub fn lend<'a>(&'a mut self, toasts: &'a Toasts) -> Lent<'a, Self, &'a Toasts> {
        Lent::new(self, toasts)
    }

    /// When toast `number` leaves, or `None` before it was shown.
    fn leaves_at(&self, number: u64, toast: &Toast) -> Option<Instant> {
        Some(*self.shown.get(&number)? + toast.duration)
    }
}

impl Widget for Lent<'_, ToastStack, &Toasts> {
    type Response = ();
    type Output = ();

    fn id(&self) -> WidgetId {
        self.widget.id
    }

    fn handle(&mut self, _input: &Input, _cx: &mut EventCx<'_>) {}

    /// Draws the notices still showing up from the bottom right corner of
    /// the screen, the latest lowest, wherever `area` is; those there is no
    /// room for wait unseen, their time not yet running.
    fn draw(&mut self, frame: &mut Frame<'_>, _area: Rect, theme: &Theme) {
        let now = frame.now();
        let kept = &self.model.kept;
        let stack = &mut *self.widget;
        stack
            .shown
            .retain(|number, _| kept.iter().any(|(kept, _)| kept == number));
        frame.overlay(|frame| {
            let screen = frame.area();
            let mut bottom = screen.bottom().saturating_sub(MARGIN);
            for (number, toast) in kept.iter().rev() {
                if stack
                    .leaves_at(*number, toast)
                    .is_some_and(|leaves| leaves <= now)
                {
                    continue;
                }
                let room = screen.width.saturating_sub(SIDE_COLUMNS + 2 * MARGIN);
                let text = Text::raw(toast.text.clone());
                let layout = wrap(&text, room.clamp(1, MOST_COLUMNS), WrapMode::Word);
                let longest = layout.rows().iter().map(|row| row.width).max();
                let columns = longest.unwrap_or(0) + SIDE_COLUMNS;
                let rows = saturate(layout.row_count());
                let Some(top) = bottom.checked_sub(rows).filter(|top| *top >= screen.y) else {
                    break;
                };
                let left = screen.right().saturating_sub(columns + MARGIN);
                let toast_area = Rect::new(left, top, columns, rows);
                frame.fill(toast_area, theme.style(Role::Text));
                frame.patch_style(toast_area, theme.style(Role::CodeBlock));
                let (edge, _) = toast_area.split_left(1);
                let edge_style = theme.style(Role::CodeBlock).patch(theme.style(toast.role));
                for y in edge.y..edge.bottom() {
                    frame.draw_str(Rect::new(edge.x, y, 1, 1), EDGE, edge_style);
                }
                let (_, body) = toast_area.split_left(LEAD_COLUMNS);
                let block = CachedBlock { layout, text };
                frame.draw_layout(body, &block, 0);
                frame.patch_style(body, theme.style(Role::CodeBlock));
                stack.shown.entry(*number).or_insert(now);
                bottom = top.saturating_sub(MARGIN);
            }
        });
    }

    fn measure(&self, _width: u16, _theme: &Theme) -> usize {
        0
    }

    /// The time the next notice leaves.
    fn about_to_wait(&mut self, cx: &mut EventCx<'_>) -> Option<Instant> {
        let leaving = self.model.kept.iter();
        leaving
            .filter_map(|(number, toast)| self.widget.leaves_at(*number, toast))
            .filter(|leaves| *leaves > cx.now())
            .min()
    }
}
