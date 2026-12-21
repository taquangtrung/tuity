//! Scroll elements: the view each keeps between frames, laying its child
//! out and drawing it scrolled with its bars, and the wheel and keys that
//! scroll it.

use crate::geometry::{Point, Rect};
use crate::model::ScrollState;
use crate::style::{Role, Theme};

use super::draw::BORDER;
use super::{Store, saturate};
use crate::backend::Input;
use crate::key::{Key, KeyCode, Mods};
use crate::ui::{EventCx, Frame, WidgetId};
use crate::view::element::{Element, Kind, Layer, ROOT, ScrollAxes, Scrolled};
use crate::view::layout::{Axis, Edges};

// ========================================================================
// Constants
// ========================================================================

/// The rows one notch of the wheel scrolls a scroll element.
const WHEEL_ROWS: isize = 3;

/// The columns one notch of a sideways wheel, or of the wheel with Shift,
/// scrolls a scroll element.
const WHEEL_COLS: isize = 3;

/// The columns a scroll element's bar down its right edge takes.
const SCROLLBAR_WIDTH: u16 = 1;

/// The rows a scroll element's bar along its bottom edge takes.
pub(super) const SCROLLBAR_HEIGHT: u16 = 1;

/// Drawn down a scroll element's bar where the view is not.
const TRACK: &str = "│";

/// Drawn down a scroll element's bar where the view is.
const THUMB: &str = "┃";

/// Drawn along a scroll element's bottom bar where the view is not.
const TRACK_ACROSS: &str = "─";

/// Drawn along a scroll element's bottom bar where the view is.
const THUMB_ACROSS: &str = "━";

// ========================================================================
// Data Structures
// ========================================================================

/// How a key no control used scrolls the scroll element around the
/// focused control, or under the pointer when no control is focused.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum KeyScroll {
    /// To the end of the content: End or Ctrl+End.
    Bottom,
    /// By this many views: PageDown forward, PageUp back.
    Page(isize),
    /// To the top of the content: Home or Ctrl+Home.
    Top,
}

/// The view of a scroll element, kept between frames.
#[derive(Default)]
pub(super) struct Scroll {
    /// The directions it scrolled in when it last drew.
    axes: ScrollAxes,
    /// How far it is scrolled sideways, in columns.
    cols: ScrollState,
    /// The columns and rows it was scrolled by when it last drew, which
    /// the controls in it were placed at: input after a scroll not yet
    /// drawn still lands where those controls showed.
    pub(super) drawn: Point,
    /// The control that had the keyboard when it last drew.
    focused: Option<WidgetId>,
    /// How far it is scrolled down, in rows.
    rows: ScrollState,
    /// Where it showed on screen when it last drew.
    viewport: Rect,
}

/// How a scroll element's child is laid out in it: the view it shows in
/// and the size it is laid out at.
struct ScrollLayout {
    /// Whether a bar runs along the bottom edge.
    across: bool,
    /// Where the child is laid out: at the corner of the view, as wide as
    /// it is laid out across, and as tall as the view or, when it scrolls
    /// down, as it needs, cut at the last row a `u16` coordinate reaches,
    /// past which nothing can be drawn. The view and its bars take their
    /// extent from it, so they end where drawing does.
    content: Rect,
    /// Whether a bar runs down the right edge.
    down: bool,
    /// What shows of the child, inside the bars.
    view: Rect,
}

/// Where a control is found under an element.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Within {
    /// In the content of a layer shown under the element.
    Layer,
    /// Not under the element.
    Missing,
    /// In the element's own tree, outside any layer.
    Tree,
}

// ========================================================================
// Store Implementations
// ========================================================================

impl Store {
    // --------------------------------------------------------------------
    // Layout and drawing
    // --------------------------------------------------------------------

    /// Where control `target` shows when `element`, with id `id`, is laid
    /// out in `area`: its rect, moved by the scroll elements under
    /// `element` holding it as they scroll to show it, and cut to their
    /// views.
    fn locate<A>(
        &self,
        element: &Element<'_, A>,
        id: WidgetId,
        area: Rect,
        target: WidgetId,
        theme: &Theme,
    ) -> Option<Rect> {
        if id == target {
            return Some(area);
        }
        let framed = match element.border {
            Some(_) => Edges::all(BORDER).shrink(area),
            None => area,
        };
        let inner = element.style.padding.shrink(framed);
        match &element.kind {
            Kind::Container(container) => self
                .place_children(element, container, id, inner, theme)
                .into_iter()
                .zip(&container.children)
                .find_map(|((child_id, rect), child)| {
                    self.locate(child, child_id, rect, target, theme)
                }),
            Kind::Scroll(scrolled) => {
                let child = scrolled.child.as_ref();
                let child_id = self.resolve(child, id.child(0));
                let laid = self.scroll_layout(scrolled, child_id, inner, theme);
                let rect = self.locate(child, child_id, laid.content, target, theme)?;
                let (cols, rows) = self.views(id, &laid, Some(rect));
                let x = rect.x.saturating_sub(saturate(cols.offset()));
                let y = rect.y.saturating_sub(saturate(rows.offset()));
                Some(Rect::new(x, y, rect.width, rect.height).intersection(laid.view))
            }
            Kind::Control(_) | Kind::Text(_) => None,
        }
    }

    /// Draws the child of `scrolled`, scroll element `id`, in `viewport`:
    /// laid out at its full height, and at its natural width when it
    /// scrolls sideways, and scrolled, with a bar down the right edge when
    /// it is taller than the view and along the bottom edge when it is
    /// wider. A control that took the keyboard since the last draw is
    /// scrolled into view.
    pub(super) fn draw_scroll<'t, 'a, A>(
        &mut self,
        scrolled: &'t Scrolled<'a, A>,
        id: WidgetId,
        viewport: Rect,
        frame: &mut Frame<'_>,
        theme: &Theme,
        layers: &mut Vec<(WidgetId, &'t Layer<'a, A>)>,
    ) {
        let child = scrolled.child.as_ref();
        let child_id = self.resolve(child, id.child(0));
        let laid = self.scroll_layout(scrolled, child_id, viewport, theme);
        let (view, content) = (laid.view, laid.content);
        let focused = frame.focus().focused();
        let moved = self
            .scrolls
            .get(&id)
            .is_none_or(|scroll| scroll.focused != focused);
        let focused_at = focused
            .filter(|_| moved)
            .and_then(|target| self.locate(child, child_id, content, target, theme));
        let (cols, rows) = self.views(id, &laid, focused_at);
        let offset = Point::new(saturate(cols.offset()), saturate(rows.offset()));
        let scroll = self.scrolls.entry(id).or_default();
        scroll.axes = scrolled.axes;
        scroll.cols = cols;
        scroll.drawn = offset;
        scroll.focused = focused;
        scroll.rows = rows;
        scroll.viewport = frame.on_screen(viewport);
        self.drawn_scrolls.push(id);
        frame.scrolled_by(view, offset, |frame| {
            self.draw_element(child, child_id, content, frame, theme, layers);
        });
        if laid.down {
            let bar = Rect::new(view.right(), view.y, SCROLLBAR_WIDTH, view.height);
            draw_scrollbar(frame, bar, Axis::Column, &rows, theme);
        }
        if laid.across {
            let bar = Rect::new(view.x, view.bottom(), view.width, SCROLLBAR_HEIGHT);
            draw_scrollbar(frame, bar, Axis::Row, &cols, theme);
        }
    }

    /// The views of scroll element `id`, its child laid out as `laid`, as
    /// it draws them: where it was scrolled, held to the child, then
    /// scrolled just enough to show `focused_at`, a rect of the child's
    /// cells, when there is one.
    fn views(
        &self,
        id: WidgetId,
        laid: &ScrollLayout,
        focused_at: Option<Rect>,
    ) -> (ScrollState, ScrollState) {
        let (mut cols, mut rows) = self
            .scrolls
            .get(&id)
            .map(|scroll| (scroll.cols, scroll.rows))
            .unwrap_or_default();
        let (content, view) = (laid.content, laid.view);
        let (left, top) = (cols.offset(), rows.offset());
        cols.set_extent(usize::from(content.width), view.width);
        cols.scroll_to(left);
        rows.set_extent(usize::from(content.height), view.height);
        rows.scroll_to(top);
        if let Some(rect) = focused_at {
            let left = usize::from(rect.x.saturating_sub(content.x));
            reveal(&mut cols, left, usize::from(rect.width));
            let top = usize::from(rect.y.saturating_sub(content.y));
            reveal(&mut rows, top, usize::from(rect.height));
        }
        (cols, rows)
    }

    /// How the child of `scrolled`, with id `child_id`, is laid out in
    /// `viewport`. A bar on one edge narrows the view, which may make the
    /// child overflow the other way too, so the bars are added until both
    /// settle.
    fn scroll_layout<A>(
        &self,
        scrolled: &Scrolled<'_, A>,
        child_id: WidgetId,
        viewport: Rect,
        theme: &Theme,
    ) -> ScrollLayout {
        let child = scrolled.child.as_ref();
        let (mut down, mut across) = (false, false);
        loop {
            let mut view = viewport;
            if down {
                view = view.split_right(SCROLLBAR_WIDTH).0;
            }
            if across {
                view = view.split_bottom(SCROLLBAR_HEIGHT).0;
            }
            let cols = self.scrolled_cols(scrolled, child_id, view.width, theme);
            let rows = self.element_rows(child, child_id, cols, theme);
            let more_down = !down && scrolled.axes.down() && rows > usize::from(view.height);
            let more_across = !across && cols > view.width;
            if !more_down && !more_across {
                let height = match scrolled.axes.down() {
                    true => saturate(rows).min(u16::MAX - view.y),
                    false => view.height,
                };
                return ScrollLayout {
                    across,
                    content: Rect::new(view.x, view.y, cols, height),
                    down,
                    view,
                };
            }
            down |= more_down;
            across |= more_across;
        }
    }

    /// The columns the child of `scrolled`, with id `child_id`, is laid out
    /// across in a view `width` wide: its natural width when it scrolls
    /// sideways and that is wider, else `width`.
    pub(super) fn scrolled_cols<A>(
        &self,
        scrolled: &Scrolled<'_, A>,
        child_id: WidgetId,
        width: u16,
        theme: &Theme,
    ) -> u16 {
        if !scrolled.axes.across() {
            return width;
        }
        self.natural_width(&scrolled.child, child_id, theme)
            .map_or(width, |natural| natural.max(width))
    }

    // --------------------------------------------------------------------
    // Input
    // --------------------------------------------------------------------

    /// Scrolls the innermost scroll element under a wheel `input` that can
    /// still scroll that way; returns whether one did. A sideways wheel,
    /// or the wheel with Shift over an element that scrolls sideways,
    /// scrolls columns.
    pub(super) fn scroll_under(&mut self, input: &Input) -> bool {
        let Input::Wheel(wheel) = input else {
            return false;
        };
        for id in self.drawn_scrolls.iter().rev() {
            let Some(scroll) = self.scrolls.get_mut(id) else {
                continue;
            };
            if !scroll.viewport.contains(wheel.position) {
                continue;
            }
            let sideways = wheel.mods.contains(Mods::SHIFT) && scroll.axes.across();
            let (cols, rows) = match sideways {
                true => (wheel.cols.saturating_add(wheel.rows), 0),
                false => (wheel.cols, wheel.rows),
            };
            let before = (scroll.cols.offset(), scroll.rows.offset());
            scroll.cols.scroll_by(isize::from(cols) * WHEEL_COLS);
            scroll.rows.scroll_by(isize::from(rows) * WHEEL_ROWS);
            if (scroll.cols.offset(), scroll.rows.offset()) != before {
                return true;
            }
        }
        false
    }

    /// Scrolls the innermost scroll element around the focused control
    /// that can still move under a scrolling key `input` no control used;
    /// returns whether one did. With no control focused, the scroll
    /// elements under the pointer are tried instead, as
    /// [`Store::scrolls_unfocused`] picks them.
    pub(super) fn scroll_by_key<A>(
        &mut self,
        root: &Element<'_, A>,
        input: &Input,
        cx: &mut EventCx<'_>,
    ) -> bool {
        let Input::Key(key) = input else {
            return false;
        };
        let Some(motion) = KeyScroll::of(*key) else {
            return false;
        };
        let around = match cx.focus().focused() {
            Some(focused) => {
                let mut around = Vec::new();
                if self.scrolls_around(root, ROOT, focused, &mut around) == Within::Missing {
                    return false;
                }
                around
            }
            None => self.scrolls_unfocused(),
        };
        for id in around {
            let Some(scroll) = self.scrolls.get_mut(&id) else {
                continue;
            };
            if !scroll.axes.down() {
                continue;
            }
            let before = scroll.rows.offset();
            motion.apply(&mut scroll.rows);
            if scroll.rows.offset() != before {
                return true;
            }
        }
        false
    }

    /// The scroll elements a scrolling key tries when no control has the
    /// keyboard: those under the pointer's last cell, innermost first, or,
    /// when the pointer is over none or unseen, the outermost drawn that
    /// scrolls down.
    fn scrolls_unfocused(&self) -> Vec<WidgetId> {
        let shows_at = |id: &&WidgetId, point: Point| {
            self.scrolls
                .get(*id)
                .is_some_and(|scroll| scroll.viewport.contains(point))
        };
        let under: Vec<WidgetId> = match self.pointer {
            Some(point) => self
                .drawn_scrolls
                .iter()
                .rev()
                .filter(|id| shows_at(id, point))
                .copied()
                .collect(),
            None => Vec::new(),
        };
        if !under.is_empty() {
            return under;
        }
        self.drawn_scrolls
            .iter()
            .find(|id| {
                self.scrolls
                    .get(*id)
                    .is_some_and(|scroll| scroll.axes.down())
            })
            .copied()
            .into_iter()
            .collect()
    }

    /// Where control `target` is under `element`, whose path id is `path`,
    /// pushing the ids of the scroll elements around it onto `around`,
    /// innermost first. A layer's content is not scrolled with the
    /// elements around the layer, so none around a layer holding `target`
    /// is pushed.
    fn scrolls_around<A>(
        &self,
        element: &Element<'_, A>,
        path: WidgetId,
        target: WidgetId,
        around: &mut Vec<WidgetId>,
    ) -> Within {
        let id = self.resolve(element, path);
        if id == target {
            return Within::Tree;
        }
        for (child_path, child) in element.children(id) {
            match self.scrolls_around(child, child_path, target, around) {
                Within::Missing => {}
                Within::Tree => {
                    if matches!(element.kind, Kind::Scroll(_)) {
                        around.push(id);
                    }
                    return Within::Tree;
                }
                Within::Layer => return Within::Layer,
            }
        }
        let in_layer = element.shown_layers(id).any(|(layer_id, layer)| {
            self.scrolls_around(&layer.content, layer_id.child(0), target, around)
                != Within::Missing
        });
        match in_layer {
            true => Within::Layer,
            false => Within::Missing,
        }
    }
}

// ========================================================================
// KeyScroll Implementations
// ========================================================================

impl KeyScroll {
    /// The scrolling `key` asks for, if it is a scrolling key.
    fn of(key: Key) -> Option<Self> {
        let plain = key.mods == Mods::NONE;
        let plain_or_ctrl = plain || key.mods == Mods::CTRL;
        match key.code {
            KeyCode::End if plain_or_ctrl => Some(Self::Bottom),
            KeyCode::Home if plain_or_ctrl => Some(Self::Top),
            KeyCode::PageDown if plain => Some(Self::Page(1)),
            KeyCode::PageUp if plain => Some(Self::Page(-1)),
            _ => None,
        }
    }

    /// Scrolls `state` as the key asks.
    fn apply(self, state: &mut ScrollState) {
        match self {
            Self::Bottom => state.to_bottom(),
            Self::Page(pages) => state.page(pages),
            Self::Top => state.scroll_to(0),
        }
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Scrolls `state` just enough to show the `length` cells from cell
/// `start`, or their start when they are longer than the view.
fn reveal(state: &mut ScrollState, start: usize, length: usize) {
    let offset = state.offset();
    let view = usize::from(state.viewport_rows());
    let end = start.saturating_add(length);
    if start < offset {
        state.scroll_to(start);
    } else if end > offset + view {
        state.scroll_to(end.saturating_sub(view).min(start));
    }
}

/// Draws the bar of a scroll element scrolled to `state` in `bar`, down
/// it for [`Axis::Column`] and along it for [`Axis::Row`]: the track, with
/// the thumb where the view is and as long as its share.
fn draw_scrollbar(
    frame: &mut Frame<'_>,
    bar: Rect,
    axis: Axis,
    state: &ScrollState,
    theme: &Theme,
) {
    let length = match axis {
        Axis::Column => usize::from(bar.height),
        Axis::Row => usize::from(bar.width),
    };
    let content = state.content_rows().max(1);
    let thumb = (length * length / content).clamp(1, length.max(1));
    let room = content.saturating_sub(length).max(1);
    let start = state.offset() * (length - thumb.min(length)) / room;
    let (track_style, thumb_style) = (theme.style(Role::Border), theme.style(Role::Accent));
    let (track, thumb_symbol) = match axis {
        Axis::Column => (TRACK, THUMB),
        Axis::Row => (TRACK_ACROSS, THUMB_ACROSS),
    };
    for cell in 0..length {
        let (symbol, style) = match (start..start + thumb).contains(&cell) {
            true => (thumb_symbol, thumb_style),
            false => (track, track_style),
        };
        let at = saturate(cell);
        let area = match axis {
            Axis::Column => Rect::new(bar.x, bar.y + at, bar.width, 1),
            Axis::Row => Rect::new(bar.x + at, bar.y, 1, bar.height),
        };
        frame.draw_str(area, symbol, style);
    }
}

// ========================================================================
// Tests
// ========================================================================

/// The scroll element, driven through the whole view tier.
#[cfg(all(test, feature = "testing"))]
mod tests {
    use std::iter;

    use crate::backend::{ButtonInput, Input, PointerButton, WheelInput};
    use crate::geometry::{Point, Size};
    use crate::key::{Key, KeyCode, Mods};
    use crate::style::Theme;
    use crate::testing::TreeWindow;
    use crate::text::{Line, Text};
    use crate::view::controls::{button, list, text_field};
    use crate::view::element::{layer, scroll, text};
    use crate::view::layout::Extent;
    use crate::view::{App, Element, column, row};
    use crate::widgets::ListSource;

    use super::{THUMB, THUMB_ACROSS, TRACK, TRACK_ACROSS, WHEEL_ROWS};

    const LABELS: [&str; 10] = ["B0", "B1", "B2", "B3", "B4", "B5", "B6", "B7", "B8", "B9"];

    /// The column a bar is drawn down, the last.
    const BAR_COLUMN: usize = 9;

    /// A column of buttons in a scroll element, each saying which it
    /// is when pressed.
    struct Buttons {
        count: usize,
        pressed: Option<usize>,
    }

    impl App for Buttons {
        fn view(&self) -> Element<'_, Self> {
            let buttons = LABELS[..self.count]
                .iter()
                .enumerate()
                .map(|(index, label)| {
                    button(label)
                        .on_press(move |app: &mut Self| app.pressed = Some(index))
                        .into()
                });
            scroll(column(buttons))
        }
    }

    fn window(count: usize) -> TreeWindow<Buttons> {
        let app = Buttons {
            count,
            pressed: None,
        };
        TreeWindow::new(app, Size::new(10, 4))
    }

    /// What each row shows in the bar column.
    fn bar(window: &TreeWindow<Buttons>) -> String {
        let rows = window.rows();
        rows.iter()
            .map(|row| row.chars().nth(BAR_COLUMN).unwrap_or(' '))
            .collect()
    }

    #[test]
    fn test_content_taller_than_the_view_shows_its_top_with_a_bar() {
        let window = window(10);
        assert_eq!(
            window.rows()[0].trim_end(),
            "[ B0 ]   ┃",
            "{:?}",
            window.rows()
        );
        assert_eq!(window.rows()[3].trim_end(), "[ B3 ]   │");
        assert_eq!(bar(&window), format!("{THUMB}{TRACK}{TRACK}{TRACK}"));
    }

    #[test]
    fn test_wheel_scrolls_and_a_click_reaches_the_control_it_lands_on() {
        let mut window = window(10);
        window.window().wheel(Point::new(1, 1), 1);
        assert!(
            window.rows()[0].starts_with("[ B3 ]"),
            "{:?}",
            window.rows()
        );
        window.click_on("B4");
        assert_eq!(window.app().pressed, Some(4));
        window.window().wheel(Point::new(1, 1), -1);
        window.click(window.locate("B1"));
        assert_eq!(window.app().pressed, Some(1));
    }

    /// A left button press or release at `point`.
    fn button_at(point: Point, pressed: bool) -> Input {
        Input::PointerButton(ButtonInput {
            button: PointerButton::Left,
            mods: Mods::NONE,
            position: point,
            pressed,
        })
    }

    /// A click at `point`, a press then a release.
    fn click_at(point: Point) -> [Input; 2] {
        [button_at(point, true), button_at(point, false)]
    }

    #[test]
    fn test_click_after_an_undrawn_wheel_reaches_the_control_shown_there() {
        let mut window = window(10);
        let at = window.locate("B1");
        let wheel = Input::Wheel(WheelInput {
            cols: 0,
            mods: Mods::NONE,
            position: at,
            rows: 1,
        });
        let [press, release] = click_at(at);
        window.window().send_batch([wheel, press, release]);
        assert_eq!(window.app().pressed, Some(1));
    }

    #[test]
    fn test_click_after_an_undrawn_page_down_reaches_the_control_shown_there() {
        let mut window = window(10);
        let at = window.locate("B2");
        let page = Input::Key(Key::new(KeyCode::PageDown, Mods::NONE));
        let [press, release] = click_at(at);
        window.window().send_batch([page, press, release]);
        assert_eq!(window.app().pressed, Some(2));
    }

    #[test]
    fn test_wheel_while_a_button_is_held_scrolls_the_view() {
        let mut window = window(10);
        let at = window.locate("B0");
        window.window().send_input(button_at(at, true));
        window.window().wheel(at, 1);
        let rows = window.rows();
        assert!(rows[0].starts_with("[ B3 ]"), "{rows:?}");
    }

    #[test]
    fn test_tab_to_a_control_below_the_fold_scrolls_it_into_view() {
        let mut window = window(10);
        for _ in 0..7 {
            window.key("<tab>");
        }
        let rows = window.rows();
        assert!(rows[3].starts_with("[ B6 ]"), "{rows:?}");
        window.key("RET");
        assert_eq!(window.app().pressed, Some(6));
        window
            .key("S-<tab>")
            .key("S-<tab>")
            .key("S-<tab>")
            .key("S-<tab>");
        assert!(
            window.rows()[0].starts_with("[ B2 ]"),
            "{:?}",
            window.rows()
        );
    }

    /// The size of the modal dialog over [`Dialog`].
    const DIALOG_SIZE: Size = Size::new(8, 3);

    /// A column of buttons in a scroll element, the first showing a
    /// modal dialog holding an OK button.
    struct Dialog;

    impl App for Dialog {
        fn view(&self) -> Element<'_, Self> {
            let ok = button("OK").on_press(|_: &mut Self| {});
            let dialog = layer(ok.into(), DIALOG_SIZE).modal();
            let first = Element::from(button(LABELS[0]).on_press(|_: &mut Self| {}))
                .overlay_if(true, dialog);
            let rest = LABELS[1..]
                .iter()
                .map(|label| button(label).on_press(|_: &mut Self| {}).into());
            scroll(column(iter::once(first).chain(rest)))
        }
    }

    #[test]
    fn test_page_keys_in_a_modal_layer_leave_the_content_behind_it() {
        let mut window = TreeWindow::new(Dialog, Size::new(20, 6));
        window.key("<tab>");
        assert!(window.find("OK").is_some(), "{:?}", window.rows());
        window.key("<pagedown>");
        let rows = window.rows();
        assert!(rows[0].starts_with("[ B0 ]"), "{rows:?}");
    }

    /// The rows the inner view of [`Nested`] takes: more than the
    /// window shows.
    const INNER_ROWS: u16 = 6;

    /// A scroll element of ten buttons, taller than the window, inside
    /// another scroll element.
    struct Nested;

    impl App for Nested {
        fn view(&self) -> Element<'_, Self> {
            let buttons = LABELS
                .iter()
                .map(|label| button(label).on_press(|_: &mut Self| {}).into());
            let inner = scroll(column(buttons)).height(Extent::Cells(INNER_ROWS));
            scroll(column([inner]))
        }
    }

    #[test]
    fn test_tab_in_a_nested_view_taller_than_the_outer_shows_the_control() {
        let mut window = TreeWindow::new(Nested, Size::new(12, 4));
        for (tabs, label) in [(6, "[ B5 ]"), (3, "[ B8 ]"), (6, "[ B4 ]")] {
            for _ in 0..tabs {
                window.key("<tab>");
            }
            let rows = window.rows();
            assert!(
                rows.iter().any(|row| row.contains(label)),
                "{label}: {rows:?}"
            );
        }
    }

    /// The lines of [`Tall`]: more than a cell coordinate reaches.
    const TALL_LINES: usize = 100_000;

    /// The rows the heading of [`Tall`] takes.
    const HEADING_ROWS: u16 = 10;

    /// A heading above a scroll element holding [`TALL_LINES`] lines
    /// of text.
    struct Tall;

    impl App for Tall {
        fn view(&self) -> Element<'_, Self> {
            let heading = (0..HEADING_ROWS).map(|_| Line::raw("heading"));
            let lines = (0..TALL_LINES).map(|index| Line::raw(format!("row {index}")));
            let rows = scroll(text(Text::new(lines.collect())));
            column([text(Text::new(heading.collect())), rows])
        }
    }

    #[test]
    fn test_content_past_the_last_cell_is_cut_where_drawing_ends() {
        let height = HEADING_ROWS + 4;
        let mut window = TreeWindow::new(Tall, Size::new(12, height));
        let bottom = usize::from(height - 1);
        let last = usize::from(u16::MAX - HEADING_ROWS) - 1;
        window.key("<end>");
        let rows = window.rows();
        assert_eq!(rows[bottom], format!("row {last}  {THUMB}"), "{rows:?}");
        let at = Point::new(1, HEADING_ROWS);
        window.window().wheel(at, -1);
        let rows = window.rows();
        let moved = last - WHEEL_ROWS.unsigned_abs();
        assert!(
            rows[bottom].starts_with(&format!("row {moved} ")),
            "{rows:?}"
        );
    }

    /// A text field above eight buttons, or a list of ten rows above
    /// them, in a scroll element.
    struct Form {
        moved_to: Option<usize>,
        rows: Rows,
        use_list: bool,
        value: String,
    }

    /// The rows of the form's list.
    struct Rows;

    impl ListSource for Rows {
        fn len(&self) -> usize {
            LABELS.len()
        }

        fn line(&self, index: usize, _theme: &Theme) -> Line {
            Line::raw(format!("row {index}"))
        }
    }

    impl App for Form {
        fn view(&self) -> Element<'_, Self> {
            let first = match self.use_list {
                true => list(&self.rows)
                    .on_move(|app: &mut Self, row| app.moved_to = Some(row))
                    .into(),
                false => text_field(&self.value)
                    .on_change(|app: &mut Self, value| app.value = value)
                    .into(),
            };
            let buttons = LABELS[..8]
                .iter()
                .map(|label| button(label).on_press(|_: &mut Self| {}).into());
            scroll(column(iter::once(first).chain(buttons)))
        }
    }

    fn form(use_list: bool) -> TreeWindow<Form> {
        let app = Form {
            moved_to: None,
            rows: Rows,
            use_list,
            value: String::new(),
        };
        let mut window = TreeWindow::new(app, Size::new(10, 4));
        window.key("<tab>");
        window
    }

    #[test]
    fn test_page_keys_a_focused_field_leaves_unused_scroll_the_view() {
        let mut window = form(false);
        window.key("<pagedown>");
        assert!(
            window.rows()[0].starts_with("[ B3 ]"),
            "{:?}",
            window.rows()
        );
        window.key("<pageup>").type_text("a");
        assert_eq!(window.app().value, "a", "the field keeps the keyboard");
        assert!(window.rows()[1].starts_with("[ B0 ]"));
    }

    #[test]
    fn test_home_and_end_go_to_a_field_but_ctrl_scrolls_the_view() {
        let mut window = form(false);
        window.type_text("ab").key("<home>").key("<end>");
        assert!(
            window.rows()[1].starts_with("[ B0 ]"),
            "the field used them"
        );
        window.key("C-<end>");
        assert!(
            window.rows()[3].starts_with("[ B7 ]"),
            "{:?}",
            window.rows()
        );
        window.key("C-<home>");
        assert!(window.rows()[1].starts_with("[ B0 ]"));
    }

    #[test]
    fn test_home_and_end_scroll_the_view_around_a_button() {
        let mut window = form(false);
        window.key("<tab>").key("<end>");
        assert!(
            window.rows()[3].starts_with("[ B7 ]"),
            "{:?}",
            window.rows()
        );
        window.key("<home>");
        assert!(window.rows()[1].starts_with("[ B0 ]"));
    }

    #[test]
    fn test_a_control_that_uses_page_down_keeps_it() {
        let mut window = form(true);
        window.key("<pagedown>");
        assert!(window.app().moved_to.is_some());
        assert!(window.rows()[0].starts_with("row 0"), "{:?}", window.rows());
    }

    #[test]
    fn test_content_that_fits_draws_no_bar_and_ignores_the_wheel() {
        let mut window = window(3);
        assert_eq!(bar(&window), "    ");
        window.window().wheel(Point::new(1, 1), 1);
        assert!(window.rows()[0].starts_with("[ B0 ]"));
    }

    #[test]
    fn test_page_keys_scroll_the_only_view_when_nothing_is_focused() {
        let mut window = window(10);
        window.key("<pagedown>");
        assert!(
            window.rows()[0].starts_with("[ B4 ]"),
            "{:?}",
            window.rows()
        );
        window.key("<end>");
        assert!(window.rows()[3].starts_with("[ B9 ]"));
        window.key("<home>");
        assert!(window.rows()[0].starts_with("[ B0 ]"));
    }

    /// The columns each of the panes takes.
    const PANE_WIDTH: u16 = 10;

    /// Two scroll elements side by side, each a column of buttons.
    struct Panes;

    impl App for Panes {
        fn view(&self) -> Element<'_, Self> {
            let pane = |labels: &'static [&'static str]| {
                let buttons = labels
                    .iter()
                    .map(|label| button(label).on_press(|_: &mut Self| {}).into());
                scroll(column(buttons)).width(Extent::Cells(PANE_WIDTH))
            };
            row([pane(&LABELS[..5]), pane(&LABELS[5..])])
        }
    }

    fn panes() -> TreeWindow<Panes> {
        TreeWindow::new(Panes, Size::new(2 * PANE_WIDTH, 3))
    }

    #[test]
    fn test_page_keys_with_nothing_focused_scroll_the_view_under_the_pointer() {
        let mut window = panes();
        window
            .hover(Point::new(PANE_WIDTH + 1, 1))
            .key("<pagedown>");
        let rows = window.rows();
        assert!(rows[0].starts_with("[ B0 ]"), "{rows:?}");
        assert!(rows[0].contains("[ B7 ]"), "{rows:?}");
    }

    #[test]
    fn test_page_keys_with_nothing_focused_or_hovered_scroll_the_first_view() {
        let mut window = panes();
        window.key("<pagedown>");
        let rows = window.rows();
        assert!(rows[0].starts_with("[ B2 ]"), "{rows:?}");
        assert!(rows[0].contains("[ B5 ]"), "{rows:?}");
    }

    /// A row of buttons, one gap apart, in a scroll element that
    /// scrolls sideways.
    struct Wide {
        count: usize,
        pressed: Option<usize>,
    }

    impl App for Wide {
        fn view(&self) -> Element<'_, Self> {
            let buttons = LABELS[..self.count]
                .iter()
                .enumerate()
                .map(|(index, label)| {
                    button(label)
                        .on_press(move |app: &mut Self| app.pressed = Some(index))
                        .into()
                });
            scroll(row(buttons).gap(1)).horizontal()
        }
    }

    /// The row a sideways bar is drawn along, the last.
    const ACROSS_ROW: usize = 2;

    fn wide(count: usize) -> TreeWindow<Wide> {
        let app = Wide {
            count,
            pressed: None,
        };
        TreeWindow::new(app, Size::new(10, 3))
    }

    /// A wheel turned `cols` notches sideways and `rows` down over the
    /// top left cell, with `mods` held.
    fn turn(window: &mut TreeWindow<Wide>, cols: i16, rows: i16, mods: Mods) {
        window.window().send_input(Input::Wheel(WheelInput {
            cols,
            mods,
            position: Point::new(1, 0),
            rows,
        }));
    }

    #[test]
    fn test_wide_content_shows_its_left_slice_with_a_bar_along_the_bottom() {
        let window = wide(6);
        let rows = window.rows();
        assert_eq!(rows[0], "[ B0 ] [ B", "{rows:?}");
        assert!(rows[ACROSS_ROW].starts_with(THUMB_ACROSS), "{rows:?}");
        assert!(rows[ACROSS_ROW].ends_with(TRACK_ACROSS), "{rows:?}");
    }

    #[test]
    fn test_sideways_wheel_and_shift_wheel_scroll_and_clicks_reach_controls() {
        let mut window = wide(6);
        turn(&mut window, 1, 0, Mods::NONE);
        assert_eq!(window.rows()[0], "0 ] [ B1 ]", "{:?}", window.rows());
        window.click_on("B1");
        assert_eq!(window.app().pressed, Some(1));
        window.click(Point::new(0, 0));
        assert_eq!(window.app().pressed, Some(0), "a control cut on the left");
        turn(&mut window, 0, 2, Mods::SHIFT);
        assert_eq!(window.rows()[0], " [ B1 ] [", "{:?}", window.rows());
        turn(&mut window, -2, 0, Mods::NONE);
        assert_eq!(window.rows()[0], "[ B0 ] [ B");
    }

    #[test]
    fn test_tab_to_a_control_off_to_the_right_scrolls_it_into_view() {
        let mut window = wide(6);
        window.key("<tab>").key("<tab>").key("<tab>").key("<tab>");
        let rows = window.rows();
        assert_eq!(rows[0], "2 ] [ B3 ]", "{rows:?}");
        window.key("RET");
        assert_eq!(window.app().pressed, Some(3));
        window.key("S-<tab>").key("S-<tab>").key("S-<tab>");
        assert_eq!(window.rows()[0], "[ B0 ] [ B");
    }

    #[test]
    fn test_content_that_fits_draws_no_sideways_bar_and_ignores_the_wheel() {
        let mut window = wide(1);
        turn(&mut window, 1, 0, Mods::NONE);
        let rows = window.rows();
        assert_eq!(rows[0], "[ B0 ]", "{rows:?}");
        assert_eq!(rows[ACROSS_ROW], "");
    }

    /// A line exactly as wide as the both-ways window.
    const FULL_LINE: &str = "0123456789";

    /// The size of the both-ways window: as wide as [`FULL_LINE`].
    const BOTH_SIZE: Size = Size::new(10, 4);

    /// Lines of [`FULL_LINE`] in a scroll element that scrolls both
    /// ways.
    struct Both {
        lines: usize,
    }

    impl App for Both {
        fn view(&self) -> Element<'_, Self> {
            let lines = iter::repeat_with(|| text(Line::raw(FULL_LINE))).take(self.lines);
            scroll(column(lines)).both()
        }
    }

    fn both(lines: usize) -> TreeWindow<Both> {
        TreeWindow::new(Both { lines }, BOTH_SIZE)
    }

    #[test]
    fn test_the_bar_down_a_full_width_view_forces_a_bar_across() {
        let mut window = both(8);
        let rows = window.rows();
        assert_eq!(rows[0], format!("012345678{THUMB}"), "{rows:?}");
        assert_eq!(rows[2], format!("012345678{TRACK}"), "{rows:?}");
        let across = usize::from(BOTH_SIZE.height) - 1;
        assert!(rows[across].starts_with(THUMB_ACROSS), "{rows:?}");
        assert!(rows[across].ends_with(TRACK_ACROSS), "{rows:?}");
        window.window().send_input(Input::Wheel(WheelInput {
            cols: 1,
            mods: Mods::NONE,
            position: Point::new(1, 0),
            rows: 0,
        }));
        let rows = window.rows();
        assert_eq!(rows[0], format!("123456789{THUMB}"), "{rows:?}");
    }

    #[test]
    fn test_content_that_fits_both_ways_draws_no_bar() {
        let window = both(3);
        let rows = window.rows();
        assert_eq!(rows[0], FULL_LINE, "{rows:?}");
        assert_eq!(rows[2], FULL_LINE, "{rows:?}");
        assert_eq!(rows[3], "", "{rows:?}");
    }
}
