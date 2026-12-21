//! [`Tabs`]: a row of tab titles, one of them selected. It is controlled:
//! it reports the tab the user selected, and shows the tab it is given.
//!
//! While it has the keyboard, Left and Right (or Ctrl+PageUp and
//! Ctrl+PageDown) select the tab before or after, and Home and End the
//! first and last; a click on a title selects it. Titles too wide for the
//! row scroll so the selected tab stays in sight, with `‹` and `›` saying
//! more tabs lie past either edge.

use crate::geometry::Rect;
use crate::key::{Key, KeyCode, Mods};
use crate::style::{Role, Theme};
use crate::text::Line;

use super::button::rest_of;
use super::text_field::{left_press, saturate};
use crate::backend::Input;
use crate::ui::{EventCx, Frame, Response, Widget, WidgetId};

// ========================================================================
// Constants
// ========================================================================

/// Drawn on each side of a title.
const PAD: &str = " ";

/// Drawn between two titles.
const SEPARATOR: &str = "│";

/// Drawn at the left edge when tabs lie before the first in sight.
const MORE_BEFORE: &str = "‹";

/// Drawn at the right edge when tabs lie after the last in sight.
const MORE_AFTER: &str = "›";

/// The columns a separator or an overflow mark takes.
const MARK_WIDTH: u16 = 1;

/// The rows the tabs take.
const TABS_ROWS: usize = 1;

// ========================================================================
// Data Structures
// ========================================================================

/// A row of tabs.
#[derive(Clone, Debug)]
pub struct Tabs {
    /// The first tab in sight when the titles overflow.
    first: usize,
    /// Whether it has the keyboard.
    focused: bool,
    /// Each title in sight at the last draw, where it was drawn.
    hits: Vec<(Rect, usize)>,
    /// Its id.
    id: WidgetId,
    /// The tab shown as selected.
    selected: usize,
    /// The titles, left to right.
    titles: Vec<Line>,
}

/// What the tabs did with an input.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum TabsResponse {
    /// The input was not for them.
    Ignored,
    /// The user selected the tab at this index.
    Selected(usize),
}

// ========================================================================
// Tabs Implementations
// ========================================================================

impl Tabs {
    /// Tabs titled `titles`, the first selected.
    pub fn new(id: WidgetId, titles: Vec<Line>) -> Self {
        Self {
            first: 0,
            focused: false,
            hits: Vec::new(),
            id,
            selected: 0,
            titles,
        }
    }

    /// Changes the titles, keeping the selection inside them. Other titles
    /// than those drawn last are not there to click until drawn.
    pub fn set_titles(&mut self, titles: Vec<Line>) {
        if self.titles != titles {
            self.titles = titles;
            self.hits.clear();
        }
        self.set_selected(self.selected);
    }

    /// Shows the tab at `index` as selected, held inside the titles.
    pub fn set_selected(&mut self, index: usize) {
        self.selected = index.min(self.titles.len().saturating_sub(1));
    }

    /// The tab shown as selected.
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// The columns every title takes on one row, separators included.
    pub fn width(&self) -> u16 {
        self.span(0, self.titles.len())
    }

    /// The tab `key` selects, if it selects another.
    fn target_of(&self, key: Key) -> Option<usize> {
        let last = self.titles.len().checked_sub(1)?;
        let target = match (key.code, key.mods) {
            (KeyCode::Left, Mods::NONE) | (KeyCode::PageUp, Mods::CTRL) => {
                self.selected.checked_sub(1)?
            }
            (KeyCode::Right, Mods::NONE) | (KeyCode::PageDown, Mods::CTRL) => {
                (self.selected < last).then_some(self.selected + 1)?
            }
            (KeyCode::Home, Mods::NONE) => 0,
            (KeyCode::End, Mods::NONE) => last,
            _ => return None,
        };
        (target != self.selected).then_some(target)
    }

    /// Selects tab `index` and reports it.
    fn select(&mut self, index: usize) -> TabsResponse {
        self.selected = index;
        TabsResponse::Selected(index)
    }

    /// The columns tab `index` takes, its padding included.
    fn tab_width(&self, index: usize) -> u16 {
        let padded = self.titles[index].width() + 2 * PAD.len();
        saturate(padded)
    }

    /// The columns tabs `start..end` take, with a separator between each.
    fn span(&self, start: usize, end: usize) -> u16 {
        let separators = saturate(end.saturating_sub(start + 1));
        (start..end)
            .map(|index| self.tab_width(index))
            .fold(separators * MARK_WIDTH, u16::saturating_add)
    }

    /// The tabs in sight in `room` columns of overflowing titles: from the
    /// last first tab, moved just enough to bring the selected one in,
    /// to the last that fits.
    fn visible(&self, room: u16) -> (usize, usize) {
        let mut first = self.first.min(self.selected);
        while first < self.selected && self.span(first, self.selected + 1) > room {
            first += 1;
        }
        let mut end = self.selected + 1;
        while end < self.titles.len() && self.span(first, end + 1) <= room {
            end += 1;
        }
        (first, end)
    }

    /// Draws tab `index` along the top row of `area`; returns its columns.
    fn draw_tab(&self, frame: &mut Frame<'_>, area: Rect, index: usize, theme: &Theme) -> u16 {
        let role = match (index == self.selected, self.focused) {
            (true, true) => Role::Selection,
            (true, false) => Role::Accent,
            (false, _) => Role::Dim,
        };
        let style = theme.style(role);
        let mut title = self.titles[index].clone();
        title.style = style.patch(title.style);
        let mut x = area.x;
        x += frame.draw_str(area, PAD, style);
        x += frame.draw_line(rest_of(area, x), &title);
        x += frame.draw_str(rest_of(area, x), PAD, style);
        x - area.x
    }
}

impl Widget for Tabs {
    type Response = TabsResponse;
    type Output = ();

    fn id(&self) -> WidgetId {
        self.id
    }

    fn handle(&mut self, input: &Input, _cx: &mut EventCx<'_>) -> TabsResponse {
        match input {
            Input::Key(key) if self.focused => match self.target_of(*key) {
                Some(index) => self.select(index),
                None => TabsResponse::Ignored,
            },
            Input::PointerButton(button) => {
                let hit = self.hits.iter().find(|(rect, index)| {
                    *index < self.titles.len() && left_press(button, *rect).is_some()
                });
                match hit {
                    Some((_, index)) => self.select(*index),
                    None => TabsResponse::Ignored,
                }
            }
            _ => TabsResponse::Ignored,
        }
    }

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        frame.focus().register(self.id, area);
        self.hits.clear();
        if self.titles.is_empty() {
            return;
        }
        // The titles may have been taken from under the selection.
        self.set_selected(self.selected);
        let border = theme.style(Role::Border);
        let overflow = self.width() > area.width;
        let content = match overflow {
            true => Rect::new(
                area.x + MARK_WIDTH.min(area.width),
                area.y,
                area.width.saturating_sub(2 * MARK_WIDTH),
                area.height.min(1),
            ),
            false => area,
        };
        let (first, end) = match overflow {
            true => self.visible(content.width),
            false => (0, self.titles.len()),
        };
        self.first = first;
        let mut x = content.x;
        frame.clipped(content, |frame| {
            for index in first..end {
                if index > first {
                    x += frame.draw_str(rest_of(content, x), SEPARATOR, border);
                }
                let columns = self.draw_tab(frame, rest_of(content, x), index, theme);
                let shown = Rect::new(x, content.y, columns, 1).intersection(content);
                self.hits.push((shown, index));
                x = x.saturating_add(columns);
            }
        });
        if overflow {
            if first > 0 {
                frame.draw_str(area, MORE_BEFORE, border);
            }
            if end < self.titles.len() {
                let right = Rect::new(content.right(), area.y, MARK_WIDTH, 1);
                frame.draw_str(right.intersection(area), MORE_AFTER, border);
            }
        }
    }

    fn measure(&self, _width: u16, _theme: &Theme) -> usize {
        TABS_ROWS
    }

    fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    fn is_focused(&self) -> bool {
        self.focused
    }
}

// ========================================================================
// TabsResponse Implementations
// ========================================================================

impl Response for TabsResponse {
    fn is_ignored(&self) -> bool {
        *self == Self::Ignored
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use std::time::Instant;

    use crate::backend::{ButtonInput, PointerButton};
    use crate::geometry::{Point, Size};

    use super::*;
    use crate::testing::draw_widget;
    use crate::ui::{EventState, FocusTree};

    fn tabs(titles: &[&'static str]) -> Tabs {
        let titles = titles.iter().map(|title| Line::raw(*title)).collect();
        Tabs::new(WidgetId::new("tabs"), titles)
    }

    #[test]
    fn test_titles_are_padded_and_separated() {
        let mut tabs = tabs(&["One", "Two"]);
        assert_eq!(tabs.width(), 11);
        let buffer = draw_widget(&mut tabs, Size::new(14, 1), &Theme::dark());
        assert_eq!(buffer.row_text(0), " One │ Two    ");
    }

    #[test]
    fn test_overflowing_titles_scroll_to_the_selected_tab_and_mark_both_edges() {
        let mut tabs = tabs(&["Alpha", "Beta", "Gamma", "Delta"]);
        tabs.set_selected(2);
        let buffer = draw_widget(&mut tabs, Size::new(16, 1), &Theme::dark());
        let row = buffer.row_text(0);
        assert!(row.contains("Gamma"), "{row:?}");
        assert!(!row.contains("Alpha"), "{row:?}");
        assert!(row.starts_with(MORE_BEFORE), "{row:?}");
        assert!(row.trim_end().ends_with(MORE_AFTER), "{row:?}");
        tabs.set_selected(0);
        let buffer = draw_widget(&mut tabs, Size::new(16, 1), &Theme::dark());
        let row = buffer.row_text(0);
        assert!(
            row.contains("Alpha") && !row.starts_with(MORE_BEFORE),
            "{row:?}"
        );
    }

    #[test]
    fn test_a_click_after_fewer_titles_never_selects_a_tab_past_the_end() {
        let mut tabs = tabs(&["Alpha", "Beta", "Gamma", "Delta"]);
        let size = Size::new(40, 1);
        let buffer = draw_widget(&mut tabs, size, &Theme::dark());
        let row = buffer.row_text(0);
        let x = row[..row.find("Delta").expect("drawn")].chars().count();
        tabs.set_titles(vec![Line::raw("One"), Line::raw("Two")]);
        let press = ButtonInput {
            button: PointerButton::Left,
            mods: Mods::NONE,
            position: Point::new(u16::try_from(x).unwrap(), 0),
            pressed: true,
        };
        let mut state = EventState::new(Instant::now(), size);
        let mut focus = FocusTree::new();
        let mut cx = EventCx::new(&mut state, &mut focus);
        let response = tabs.handle(&Input::PointerButton(press), &mut cx);
        assert_eq!(response, TabsResponse::Ignored);
        assert!(tabs.selected() < 2, "selected {}", tabs.selected());
        draw_widget(&mut tabs, Size::new(6, 1), &Theme::dark());
    }
}
