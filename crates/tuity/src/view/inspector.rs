//! [`Inspector`]: what the elements of a view turned into, shown over the
//! app itself for whoever builds it: the element under the pointer and the
//! ones it is in, with their sizes, what has the keyboard, and how long
//! frames take to draw.

use std::collections::VecDeque;
use std::time::Duration;

use crate::geometry::{Point, Rect};
use crate::style::{Role, Theme};
use crate::text::Line;
use crate::ui::{Frame, Widget, WidgetId};
use crate::widgets::{Block, Borders};

// ========================================================================
// Constants
// ========================================================================

/// The id the panel's border is drawn under.
const PANEL: WidgetId = WidgetId::new("tuity.inspector");

/// The panel's title.
const TITLE: &str = "Inspector";

/// The columns of the panel, and the rows its border takes.
const PANEL_WIDTH: u16 = 46;
const BORDER_ROWS: usize = 2;

/// The frames the slowest is looked for in.
const TIMES_KEPT: usize = 60;

/// The columns each level of elements is indented by.
const INDENT: usize = 1;

// ========================================================================
// Data Structures
// ========================================================================

/// What the inspector remembers between frames.
#[derive(Debug, Default)]
pub(super) struct Inspector {
    /// How long the last frames took to draw, newest last.
    times: VecDeque<Duration>,
}

/// The elements drawn in a frame, noted as they are.
#[derive(Debug, Default)]
pub(super) struct Drawn {
    /// How many elements the one drawn now is in.
    depth: usize,
    /// The elements, each after the one it is in.
    elements: Vec<DrawnElement>,
}

/// An element drawn in a frame.
#[derive(Debug)]
pub(super) struct DrawnElement {
    /// The part of the screen it shows in.
    pub(super) area: Rect,
    /// How many elements it is in.
    depth: usize,
    /// Its id.
    pub(super) id: WidgetId,
    /// What it is, and its name when it has one.
    pub(super) label: String,
    /// Its whole size, cut or not.
    pub(super) size: (u16, u16),
}

// ========================================================================
// Drawn Implementations
// ========================================================================

impl Drawn {
    /// Notes an element; what is noted until [`Self::leave`] is in it.
    pub(super) fn enter(&mut self, area: Rect, id: WidgetId, label: String, size: (u16, u16)) {
        self.elements.push(DrawnElement {
            area,
            depth: self.depth,
            id,
            label,
            size,
        });
        self.depth += 1;
    }

    /// Ends the element entered last.
    pub(super) fn leave(&mut self) {
        self.depth -= 1;
    }

    /// The element at `point`: the innermost, of those drawn last.
    fn at(&self, point: Point) -> Option<usize> {
        self.elements
            .iter()
            .rposition(|element| element.area.contains(point))
    }

    /// The element whose id is `id`.
    fn of(&self, id: WidgetId) -> Option<usize> {
        self.elements.iter().position(|element| element.id == id)
    }

    /// The element at `index` and those it is in, outermost first.
    fn path_to(&self, index: usize) -> Vec<&DrawnElement> {
        let mut path: Vec<&DrawnElement> = Vec::new();
        for element in self.elements[..=index].iter().rev() {
            if path.last().is_none_or(|inner| element.depth < inner.depth) {
                path.push(element);
            }
        }
        path.reverse();
        path
    }
}

// ========================================================================
// Inspector Implementations
// ========================================================================

impl Inspector {
    /// Takes in how long a frame took to draw.
    pub(super) fn time(&mut self, took: Duration) {
        if self.times.len() == TIMES_KEPT {
            self.times.pop_front();
        }
        self.times.push_back(took);
    }

    /// Marks the element at `pointer`, or the one with the keyboard when
    /// there is none, and draws what is known of it over the app, on the
    /// half of the screen the pointer is not in.
    pub(super) fn draw(
        &self,
        drawn: &Drawn,
        pointer: Option<Point>,
        frame: &mut Frame<'_>,
        theme: &Theme,
    ) {
        let focused = frame.focus().focused().and_then(|id| drawn.of(id));
        let at = pointer.and_then(|point| drawn.at(point)).or(focused);
        let path = at.map(|index| drawn.path_to(index)).unwrap_or_default();
        let mut lines = vec![
            Line::styled(self.timing(), theme.style(Role::Dim)),
            Line::styled(
                format!("{} elements", drawn.elements.len()),
                theme.style(Role::Dim),
            ),
            Line::raw(match focused {
                Some(index) => format!("Keyboard: {}", drawn.elements[index].label),
                None => "Keyboard: nothing".to_owned(),
            }),
        ];
        for (level, element) in path.iter().enumerate() {
            let style = match level + 1 == path.len() {
                true => theme.style(Role::Accent),
                false => theme.style(Role::Text),
            };
            let indent = " ".repeat(level * INDENT);
            let (width, height) = element.size;
            let Rect { x, y, .. } = element.area;
            let text = format!("{indent}{} {width}x{height} at {x},{y}", element.label);
            lines.push(Line::styled(text, style));
        }
        if let Some(element) = path.last() {
            frame.highlight(element.area, theme.style(Role::Selection));
        }
        let screen = frame.area();
        let rows = u16::try_from(lines.len() + BORDER_ROWS).unwrap_or(u16::MAX);
        let (width, height) = (PANEL_WIDTH.min(screen.width), rows.min(screen.height));
        let is_low = pointer.is_some_and(|point| point.y >= screen.y + screen.height / 2);
        let y = match is_low {
            true => screen.y,
            false => screen.bottom() - height,
        };
        let panel = Rect::new(screen.right() - width, y, width, height);
        frame.overlay(|frame| {
            frame.fill(panel, theme.style(Role::Text));
            let inner = Block::new(PANEL, Borders::ALL)
                .title(Line::raw(TITLE))
                .draw(frame, panel, theme);
            for (row, line) in (inner.y..inner.bottom()).zip(&lines) {
                frame.draw_line(Rect::new(inner.x, row, inner.width, 1), line);
            }
        });
    }

    /// How long the last frame took, and the slowest of late.
    fn timing(&self) -> String {
        let milliseconds = |time: Duration| time.as_secs_f64() * 1000.0;
        match (self.times.back(), self.times.iter().max()) {
            (Some(last), Some(slowest)) => format!(
                "Drawn in {:.2} ms, at most {:.2} ms of late",
                milliseconds(*last),
                milliseconds(*slowest),
            ),
            _ => "First frame".to_owned(),
        }
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use crate::geometry::Size;
    use crate::testing::TreeWindow;
    use crate::text::Line;
    use crate::view::controls::{button, text_field};
    use crate::view::layout::Extent;
    use crate::view::{App, Element, column, layer, row, scroll, text};

    use super::*;

    /// A field beside a scroll holding a button below the fold, all under
    /// the inspector, and a box over them when asked for.
    #[derive(Default)]
    struct Inspected {
        boxed: bool,
        idle: bool,
    }

    impl App for Inspected {
        fn view(&self) -> Element<'_, Self> {
            let field: Element<'_, Self> = text_field("").into();
            let list = column([
                text(Line::raw("tall")).height(Extent::Cells(12)),
                button("Go").into(),
            ]);
            row([
                field.id("name").width(Extent::Cells(20)),
                scroll(list).id("list").width(Extent::Flex(1)),
            ])
            .overlay_if(self.boxed, layer(text(Line::raw("over")), Size::new(6, 3)))
        }

        fn is_inspecting(&self) -> bool {
            !self.idle
        }
    }

    fn window(app: Inspected) -> TreeWindow<Inspected> {
        TreeWindow::new(app, Size::new(80, 20))
    }

    #[test]
    fn test_the_panel_names_what_is_under_the_pointer_and_around_it() {
        let mut window = window(Inspected::default());
        assert!(window.find("Keyboard: nothing").is_some());
        window.hover(Point::new(3, 0));
        assert!(
            window.find("Row 80x20 at 0,0").is_some(),
            "{:?}",
            window.rows()
        );
        let field = window.find(" TextField #name 20x20 at 0,0");
        assert!(field.is_some(), "{:?}", window.rows());
        window.key("<tab>");
        assert!(window.find("Keyboard: TextField #name").is_some());
    }

    #[test]
    fn test_a_box_above_is_found_before_what_it_covers() {
        let mut window = window(Inspected {
            boxed: true,
            ..Inspected::default()
        });
        let over = window.find("over").unwrap();
        window.hover(over);
        assert!(window.find("Text 6x3").is_some(), "{:?}", window.rows());
    }

    #[test]
    fn test_the_panel_stays_clear_of_the_pointer() {
        let mut window = window(Inspected::default());
        window.hover(Point::new(70, 2));
        assert!(window.find(TITLE).unwrap().y > 10);
        window.hover(Point::new(70, 18));
        assert_eq!(window.find(TITLE).unwrap().y, 0);
    }

    #[test]
    fn test_nothing_shows_and_moves_draw_nothing_unless_asked() {
        let mut window = window(Inspected {
            idle: true,
            ..Inspected::default()
        });
        let frames = window.window().frames_drawn();
        window.hover(Point::new(3, 0));
        assert_eq!(window.window().frames_drawn(), frames);
        assert_eq!(window.find(TITLE), None);
    }
}
