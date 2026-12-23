//! Property tests that what a widget draws and what it answers agree: a
//! click on a row acts on the item shown there, whatever the size, the
//! length, and the scroll, and a layout never overlaps or overflows.

#![cfg(feature = "testing")]

use proptest::prelude::*;
use proptest::test_runner::Config;

use tuity::backend::Input;
use tuity::geometry::{Point, Rect, Size};
use tuity::style::Theme;
use tuity::testing::TestWindow;
use tuity::text::Line;
use tuity::ui::{Application, EventCx, Frame, Widget, WidgetId};
use tuity::view::layout::{Axis, Extent, LayoutStyle, place};
use tuity::widgets::{
    Column, ColumnWidth, ContextMenu, List, ListSource, MenuItem, MenuResponse, Picker,
    PickerResponse, PickerSource, Table, TableSource,
};

// ========================================================================
// Constants
// ========================================================================

/// The cases each property runs: few, since each draws several frames.
const CASES: u32 = 128;

/// The columns of the screen, wide enough for any item and a menu's frame.
const WIDTH: u16 = 20;

/// The tallest screen tried.
const MAX_HEIGHT: u16 = 12;

/// The most items tried, several screens of them.
const MAX_ITEMS: usize = 60;

/// The most rows the wheel scrolls before the click, either way.
const MAX_WHEEL: i16 = 70;

/// The longest side of an area laid out.
const MAX_LENGTH: u16 = 40;

/// The widget under test.
const WIDGET: WidgetId = WidgetId::new("widget");

// ========================================================================
// Data Structures
// ========================================================================

/// Items named by their index.
struct Items(Vec<String>);

/// The widget an app shows.
enum Shown {
    List(List),
    Menu(ContextMenu),
    Picker(Box<Picker>),
    Table(Table),
}

/// An app showing one widget over the whole screen, keeping the item it
/// last chose.
struct PointerApp {
    chosen: Option<usize>,
    items: Items,
    shown: Shown,
}

// ========================================================================
// Items Implementations
// ========================================================================

impl Items {
    fn new(count: usize) -> Self {
        Self((0..count).map(|index| format!("item {index}.")).collect())
    }
}

impl ListSource for Items {
    fn len(&self) -> usize {
        self.0.len()
    }

    fn line(&self, index: usize, _theme: &Theme) -> Line {
        Line::raw(self.0[index].clone())
    }
}

impl PickerSource for Items {
    fn len(&self) -> usize {
        self.0.len()
    }

    fn label(&self, index: usize) -> &str {
        &self.0[index]
    }
}

impl TableSource for Items {
    fn rows(&self) -> usize {
        self.0.len()
    }

    fn cell(&self, row: usize, _col: usize, _theme: &Theme) -> Line {
        Line::raw(self.0[row].clone())
    }
}

// ========================================================================
// PointerApp Implementations
// ========================================================================

impl Application for PointerApp {
    type Message = ();

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
        let items = &self.items;
        match &mut self.shown {
            Shown::List(list) => {
                list.lend(items).handle(input, cx);
                self.chosen = Some(list.cursor());
            }
            Shown::Menu(menu) => {
                if let MenuResponse::Chosen(index) = menu.handle(input, cx) {
                    self.chosen = Some(index);
                }
            }
            Shown::Picker(picker) => {
                if let PickerResponse::Chosen(index) = picker.lend(items).handle(input, cx) {
                    self.chosen = Some(index);
                }
            }
            Shown::Table(table) => {
                table.lend(items).handle(input, cx);
                self.chosen = Some(table.cursor());
            }
        }
        cx.request_redraw();
    }

    fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}

    fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
        let area = frame.area();
        let items = &self.items;
        match &mut self.shown {
            Shown::List(list) => list.lend(items).draw(frame, area, theme),
            Shown::Menu(menu) => menu.draw(frame, area, theme),
            Shown::Picker(picker) => picker.lend(items).draw(frame, area, theme),
            Shown::Table(table) => table.lend(items).draw(frame, area, theme),
        }
    }
}

// ========================================================================
// Strategies
// ========================================================================

/// One of the widgets that show items in rows, by a number.
fn shown(kind: u8, items: &Items) -> Shown {
    match kind {
        0 => Shown::List(List::new(WIDGET)),
        1 => {
            let entries = items.0.iter().map(MenuItem::new).collect();
            Shown::Menu(ContextMenu::new(WIDGET, Point::new(0, 0), entries))
        }
        2 => Shown::Picker(Box::new(Picker::new(WIDGET))),
        _ => {
            let column = Column::new("Items", ColumnWidth::Flex(1));
            Shown::Table(Table::new(WIDGET, vec![column]))
        }
    }
}

/// A size along the stacking axis, with its minimum and keep rank.
fn child() -> impl Strategy<Value = LayoutStyle> {
    let extent = prop_oneof![
        (0..MAX_LENGTH).prop_map(Extent::Cells),
        (1..4u16).prop_map(Extent::Flex),
        (0..=100u8).prop_map(Extent::Percent),
    ];
    (extent, 0..6u16, 0..4u8)
        .prop_map(|(extent, min, keep)| LayoutStyle::default().height(extent).min(min).keep(keep))
}

// ========================================================================
// Helpers
// ========================================================================

/// The item `row` of the screen shows, if it shows one.
fn item_shown(row: &str) -> Option<usize> {
    let (_, after) = row.split_once("item ")?;
    after.split_once('.')?.0.parse().ok()
}

/// No child has rows of its own.
fn no_rows(_index: usize, _width: u16) -> usize {
    0
}

// ========================================================================
// Properties
// ========================================================================

proptest! {
    #![proptest_config(Config { cases: CASES, failure_persistence: None, ..Config::default() })]

    #[test]
    fn test_a_click_acts_on_the_item_drawn_under_it(
        kind in 0..4u8,
        count in 1..MAX_ITEMS,
        height in 1..=MAX_HEIGHT,
        wheel in -MAX_WHEEL..MAX_WHEEL,
        y in 0..MAX_HEIGHT,
    ) {
        let items = Items::new(count);
        let shown = shown(kind, &items);
        let app = PointerApp { chosen: None, items, shown };
        let mut window = TestWindow::new(app, Size::new(WIDTH, height));
        let middle = Point::new(2, height / 2);
        window.wheel(middle, wheel);
        let y = y % height;
        let Some(drawn) = item_shown(&window.rows()[usize::from(y)]) else {
            return Ok(());
        };
        let at = Point::new(2, y);
        if let Shown::List(list) = &window.app().shown {
            prop_assert_eq!(list.row_at(at), Some(drawn));
        }
        window.app_mut().chosen = None;
        window.click(at);
        if matches!(window.app().shown, Shown::Picker(_)) {
            window.key("<cr>");
        }
        prop_assert_eq!(window.app().chosen, Some(drawn), "row {} of {:#?}", y, window.rows());
    }

    #[test]
    fn test_a_list_names_no_row_where_it_drew_none(
        count in 0..MAX_ITEMS,
        height in 1..=MAX_HEIGHT,
    ) {
        let app = PointerApp {
            chosen: None,
            items: Items::new(count),
            shown: Shown::List(List::new(WIDGET)),
        };
        let window = TestWindow::new(app, Size::new(WIDTH, height));
        let Shown::List(list) = &window.app().shown else {
            unreachable!("a list was shown")
        };
        for y in 0..height + 2 {
            let drawn = window.rows().get(usize::from(y)).and_then(|row| item_shown(row));
            prop_assert_eq!(list.row_at(Point::new(0, y)), drawn);
        }
    }

    #[test]
    fn test_placed_children_stay_in_order_inside_the_area(
        children in proptest::collection::vec(child(), 0..7),
        height in 0..MAX_LENGTH,
        gap in 0..3u16,
    ) {
        let area = Rect::new(3, 5, WIDTH, height);
        let rects = place(Axis::Column, area, gap, &children, &no_rows);
        prop_assert_eq!(rects.len(), children.len());
        for rect in &rects {
            prop_assert!(rect.y >= area.y && rect.bottom() <= area.bottom(), "{rect:?}");
        }
        for pair in rects.windows(2) {
            prop_assert!(pair[0].bottom() <= pair[1].y, "{pair:?}");
        }
    }

    #[test]
    fn test_minimums_hold_when_all_fit_and_lower_ranks_give_way_first(
        sizes in proptest::collection::vec((0..12u16, 0..4u16, 0..4u8), 1..7),
        flex_min in 0..6u16,
        height in 0..MAX_LENGTH,
    ) {
        // Fixed children, and one that takes the rest but no less than its
        // minimum, each wanting a known number of rows.
        let mut children: Vec<LayoutStyle> = sizes
            .iter()
            .map(|&(cells, min, keep)| {
                LayoutStyle::default().height(Extent::Cells(cells)).min(min).keep(keep)
            })
            .collect();
        children.push(LayoutStyle::default().height(Extent::Flex(1)).min(flex_min).keep(1));
        let mut wanted: Vec<u16> = sizes.iter().map(|&(cells, min, _)| cells.max(min)).collect();
        wanted.push(flex_min);
        let area = Rect::new(0, 0, WIDTH, height);
        let rects = place(Axis::Column, area, 0, &children, &no_rows);
        let needed: u16 = wanted.iter().sum();
        if needed <= height {
            for (rect, want) in rects.iter().zip(&wanted) {
                prop_assert!(rect.height >= *want, "{rects:?} for {wanted:?}");
            }
            let used: u16 = rects.iter().map(|rect| rect.height).sum();
            prop_assert_eq!(used, height, "the flexible child takes the rest");
            return Ok(());
        }
        for (short, child) in children.iter().enumerate() {
            if rects[short].height >= wanted[short] {
                continue;
            }
            for (index, other) in children.iter().enumerate() {
                prop_assert!(
                    other.keep >= child.keep || rects[index].height == 0,
                    "{index} outlasts {short}: {rects:?} for {wanted:?}"
                );
            }
        }
    }
}
