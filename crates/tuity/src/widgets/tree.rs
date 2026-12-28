//! [`Tree`]: nested items the app lends as a [`TreeSource`], one row each,
//! the items inside an open one below it. Only the open part of the tree is
//! ever asked for, and only its rows on screen are drawn.
//!
//! Up and Down move, Right opens an item or steps into it, Left closes it
//! or steps out, and Enter or a double click activates an item or, when it
//! holds others, opens or closes it. A click on the arrow does that too.

use std::collections::HashSet;

use crate::geometry::Rect;
use crate::input::Input;
use crate::key::{Key, KeyCode, Mods};
use crate::style::{Role, Theme};
use crate::text::Line;
use crate::ui::{EventCx, Frame, Lent, Response, Widget, WidgetId};

use super::list::{List, ListResponse};
use super::text_field::{left_press, saturate};

// ========================================================================
// Constants
// ========================================================================

/// The columns each level is indented by, those of the arrow.
const INDENT: usize = 2;

/// The arrows of an open and a closed item, and what one holding nothing
/// has in their place.
const OPEN: &str = "▾ ";
const CLOSED: &str = "▸ ";
const LEAF: &str = "  ";

// ========================================================================
// Data Structures
// ========================================================================

/// A tree with a cursor on one of its items and some of them open.
#[derive(Clone, Debug)]
pub struct Tree {
    /// Where it was last drawn, for the pointer.
    area: Rect,
    /// The cursor, scroll, and keyboard over the rows.
    list: List,
    /// The open items.
    open: HashSet<usize>,
    /// The rows of the open part, top to bottom.
    rows: Vec<Row>,
    /// The version of the source `rows` was made from, or `None` when an
    /// item opened or closed since.
    version: Option<u64>,
}

/// One row of a tree.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Row {
    /// How many items it is inside.
    depth: usize,
    /// Whether it can be opened.
    is_branch: bool,
    /// Its item.
    node: usize,
}

/// What a tree did with an input.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum TreeResponse {
    /// Enter or a double click activated this item, which holds no others.
    Activated(usize),
    /// This item closed.
    Closed(usize),
    /// The input was not for the tree.
    Ignored,
    /// The cursor moved, or the tree scrolled.
    Moved,
    /// This item opened.
    Opened(usize),
}

// ========================================================================
// Traits
// ========================================================================

/// The items a [`Tree`] shows, each known by a number of the app's own that
/// stays the same while the item exists.
pub trait TreeSource {
    /// The items inside `node`, or the outermost ones when `None`. Asked
    /// only for open items, when they open or the version changes.
    fn children(&self, node: Option<usize>) -> Vec<usize>;

    /// Whether `node` can be opened, asked without opening it.
    fn is_branch(&self, node: usize) -> bool;

    /// The line `node` shows, styled by `theme`. Asked for only the rows on
    /// screen, each frame, so it should be cheap.
    fn line(&self, node: usize, theme: &Theme) -> Line;

    /// A number the app changes whenever items come, go, or move.
    fn version(&self) -> u64;
}

// ========================================================================
// Tree Implementations
// ========================================================================

impl Tree {
    /// A tree with every item closed and the cursor on the first.
    pub fn new(id: WidgetId) -> Self {
        Self {
            area: Rect::default(),
            list: List::new(id),
            open: HashSet::new(),
            rows: Vec::new(),
            version: None,
        }
    }

    /// This tree lent `source`, the items it shows, for one call.
    pub fn lend<'a, S: TreeSource>(&'a mut self, source: &'a S) -> Lent<'a, Self, &'a S> {
        Lent::new(self, source)
    }

    /// The item under the cursor, or `None` in an empty tree or one not yet
    /// drawn.
    pub fn cursor(&self) -> Option<usize> {
        self.rows.get(self.list.cursor()).map(|row| row.node)
    }

    /// Whether `node` is open.
    pub fn is_open(&self, node: usize) -> bool {
        self.open.contains(&node)
    }

    /// Opens or closes `node`.
    pub fn set_open(&mut self, node: usize, open: bool) {
        let changed = match open {
            true => self.open.insert(node),
            false => self.open.remove(&node),
        };
        if changed {
            self.version = None;
        }
    }

    /// Moves the cursor to `node` of `source`, if it has a row.
    pub(super) fn move_to(&mut self, source: &impl TreeSource, node: usize) {
        self.refresh(source);
        if let Some(row) = self.rows.iter().position(|row| row.node == node) {
            self.list.state_mut().set_cursor(row);
        }
    }

    /// Makes the rows afresh when the source or what is open changed,
    /// keeping the cursor on its item, or when that is gone, on its row.
    fn refresh(&mut self, source: &impl TreeSource) {
        let version = source.version();
        if self.version == Some(version) {
            return;
        }
        let under = self.cursor();
        self.rows = self.flatten(source);
        self.version = Some(version);
        self.list.state_mut().set_count(self.rows.len());
        let row = under.and_then(|node| self.rows.iter().position(|row| row.node == node));
        if let Some(row) = row {
            self.list.state_mut().set_cursor(row);
        }
    }

    /// The rows of the open part of `source`. An item met a second time is
    /// shown but not opened again, so one inside itself does no harm.
    fn flatten(&self, source: &impl TreeSource) -> Vec<Row> {
        let row = |node, depth| Row {
            depth,
            is_branch: source.is_branch(node),
            node,
        };
        let outermost = source.children(None).into_iter().rev();
        let mut waiting: Vec<Row> = outermost.map(|node| row(node, 0)).collect();
        let mut opened = HashSet::new();
        let mut rows = Vec::new();
        while let Some(next) = waiting.pop() {
            rows.push(next);
            if next.is_branch && self.is_open(next.node) && opened.insert(next.node) {
                let inside = source.children(Some(next.node)).into_iter().rev();
                waiting.extend(inside.map(|node| row(node, next.depth + 1)));
            }
        }
        rows
    }

    /// The rows the open part of `source` takes.
    pub(crate) fn row_count(&self, source: &impl TreeSource) -> usize {
        match self.version == Some(source.version()) {
            true => self.rows.len(),
            false => self.flatten(source).len(),
        }
    }

    /// Opens or closes `row`, which can be.
    fn toggle(&mut self, row: Row) -> TreeResponse {
        let open = !self.is_open(row.node);
        self.set_open(row.node, open);
        match open {
            true => TreeResponse::Opened(row.node),
            false => TreeResponse::Closed(row.node),
        }
    }

    /// Moves the cursor to row `index`.
    fn step_to(&mut self, index: usize) -> TreeResponse {
        self.list.state_mut().set_cursor(index);
        TreeResponse::Moved
    }

    /// Opens the item under the cursor, or steps into it when open.
    fn step_in(&mut self) -> TreeResponse {
        let at = self.list.cursor();
        match self.rows.get(at).copied() {
            Some(row) if row.is_branch && !self.is_open(row.node) => self.toggle(row),
            Some(row) => match self.rows.get(at + 1) {
                Some(below) if below.depth > row.depth => self.step_to(at + 1),
                Some(_) | None => TreeResponse::Ignored,
            },
            None => TreeResponse::Ignored,
        }
    }

    /// Closes the item under the cursor, or steps out to the one it is in.
    fn step_out(&mut self) -> TreeResponse {
        let at = self.list.cursor();
        let Some(row) = self.rows.get(at).copied() else {
            return TreeResponse::Ignored;
        };
        if row.is_branch && self.is_open(row.node) {
            return self.toggle(row);
        }
        let outer = self.rows[..at]
            .iter()
            .rposition(|above| above.depth < row.depth);
        match outer {
            Some(outer) => self.step_to(outer),
            None => TreeResponse::Ignored,
        }
    }

    /// The row whose arrow a left press of `input` landed on.
    fn arrow_under(&self, input: &Input) -> Option<Row> {
        let Input::PointerButton(button) = input else {
            return None;
        };
        let at = left_press(button, self.area)?;
        let row = *self.rows.get(self.list.row_at(button.position)?)?;
        let arrow = row.depth * INDENT..(row.depth + 1) * INDENT;
        (row.is_branch && arrow.contains(&usize::from(at.x))).then_some(row)
    }
}

impl<S: TreeSource> Widget for Lent<'_, Tree, &S> {
    type Response = TreeResponse;
    type Output = ();

    fn id(&self) -> WidgetId {
        self.widget.list.id
    }

    fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) -> TreeResponse {
        let tree = &mut *self.widget;
        tree.refresh(self.model);
        match input {
            Input::Key(key) if *key == Key::new(KeyCode::Right, Mods::NONE) => {
                return tree.step_in();
            }
            Input::Key(key) if *key == Key::new(KeyCode::Left, Mods::NONE) => {
                return tree.step_out();
            }
            _ => {}
        }
        if let Some(row) = tree.arrow_under(input) {
            tree.list.handle_rows(tree.rows.len(), input, cx);
            return tree.toggle(row);
        }
        match tree.list.handle_rows(tree.rows.len(), input, cx) {
            ListResponse::Activated(index) => match tree.rows.get(index).copied() {
                Some(row) if row.is_branch => tree.toggle(row),
                Some(row) => TreeResponse::Activated(row.node),
                None => TreeResponse::Ignored,
            },
            ListResponse::Ignored | ListResponse::SortRequested(_) => TreeResponse::Ignored,
            ListResponse::Moved | ListResponse::Toggled(_) => TreeResponse::Moved,
        }
    }

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        frame.focus().register(self.widget.list.id, area);
        let source = self.model;
        let tree = &mut *self.widget;
        tree.refresh(source);
        tree.area = area;
        let (rows, open) = (&tree.rows, &tree.open);
        let draw_row = |frame: &mut Frame<'_>, area: Rect, index: usize| {
            let row = rows[index];
            let (_, rest) = area.split_left(saturate(row.depth * INDENT));
            let arrow = match (row.is_branch, open.contains(&row.node)) {
                (false, _) => LEAF,
                (true, true) => OPEN,
                (true, false) => CLOSED,
            };
            let taken = frame.draw_str(rest, arrow, theme.style(Role::Dim));
            let (_, rest) = rest.split_left(taken);
            frame.draw_line(rest, &source.line(row.node, theme));
        };
        tree.list
            .draw_rows(rows.len(), frame, area, theme, draw_row);
    }

    fn measure(&self, _width: u16, _theme: &Theme) -> usize {
        self.widget.row_count(self.model)
    }

    fn set_focused(&mut self, focused: bool) {
        self.widget.list.set_focused(focused);
    }

    fn is_focused(&self) -> bool {
        self.widget.list.focused
    }
}

// ========================================================================
// TreeResponse Implementations
// ========================================================================

impl Response for TreeResponse {
    fn is_ignored(&self) -> bool {
        *self == Self::Ignored
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::geometry::{Point, Size};
    use crate::testing::TestWindow;
    use crate::ui::Application;

    use super::*;

    /// Items named by their number: 1 holds 2 and 3, 3 holds 4, and 5 holds
    /// itself.
    struct Items {
        children: Vec<(Option<usize>, Vec<usize>)>,
        version: u64,
    }

    impl Items {
        fn new() -> Self {
            Self {
                children: vec![
                    (None, vec![1, 5]),
                    (Some(1), vec![2, 3]),
                    (Some(3), vec![4]),
                    (Some(5), vec![5]),
                ],
                version: 0,
            }
        }
    }

    impl TreeSource for Items {
        fn children(&self, node: Option<usize>) -> Vec<usize> {
            let found = self.children.iter().find(|(parent, _)| *parent == node);
            found.map_or_else(Vec::new, |(_, children)| children.clone())
        }

        fn is_branch(&self, node: usize) -> bool {
            !self.children(Some(node)).is_empty()
        }

        fn line(&self, node: usize, _theme: &Theme) -> Line {
            Line::raw(node.to_string())
        }

        fn version(&self) -> u64 {
            self.version
        }
    }

    struct Browser {
        items: Items,
        last: TreeResponse,
        tree: Tree,
    }

    impl Application for Browser {
        type Message = ();

        fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
            self.last = self.tree.lend(&self.items).handle(input, cx);
            cx.request_redraw();
        }

        fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}

        fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
            let area = frame.area();
            self.tree.lend(&self.items).draw(frame, area, theme);
        }
    }

    fn window() -> TestWindow<Browser> {
        let browser = Browser {
            items: Items::new(),
            last: TreeResponse::Ignored,
            tree: Tree::new(WidgetId::new("tree")),
        };
        TestWindow::new(browser, Size::new(12, 6))
    }

    fn rows(window: &TestWindow<Browser>) -> Vec<String> {
        let rows = window.rows().into_iter();
        rows.map(|row| row.trim_end().to_owned())
            .filter(|row| !row.is_empty())
            .collect()
    }

    #[test]
    fn test_right_opens_then_steps_in_and_left_steps_out_then_closes() {
        let mut window = window();
        assert_eq!(rows(&window), ["▸ 1", "▸ 5"]);
        window.key("<right>");
        assert_eq!(window.app().last, TreeResponse::Opened(1));
        assert_eq!(rows(&window), ["▾ 1", "    2", "  ▸ 3", "▸ 5"]);
        window
            .key("<right>")
            .key("<down>")
            .key("<right>")
            .key("<right>");
        assert_eq!(window.app().tree.cursor(), Some(4));
        window.key("<left>");
        assert_eq!(window.app().tree.cursor(), Some(3));
        window.key("<left>").key("<left>").key("<left>");
        assert_eq!(rows(&window), ["▸ 1", "▸ 5"]);
        window.key("<left>");
        assert!(window.app().last.is_ignored(), "nowhere left to go");
    }

    #[test]
    fn test_enter_activates_a_leaf_and_toggles_a_branch() {
        let mut window = window();
        window.key("RET");
        assert_eq!(window.app().last, TreeResponse::Opened(1));
        window.key("<down>").key("RET");
        assert_eq!(window.app().last, TreeResponse::Activated(2));
    }

    #[test]
    fn test_a_click_on_the_arrow_opens_and_on_the_name_only_moves() {
        let mut window = window();
        window.click(Point::new(2, 1));
        assert_eq!(window.app().tree.cursor(), Some(5));
        assert!(!window.app().tree.is_open(5));
        window.click(Point::new(0, 0));
        assert!(window.app().tree.is_open(1));
    }

    #[test]
    fn test_the_cursor_stays_on_its_item_as_others_come_above_it() {
        let mut window = window();
        window.key("<down>");
        window.app_mut().items.children[0].1.insert(0, 9);
        window.app_mut().items.version += 1;
        window.resize(Size::new(12, 7));
        assert_eq!(rows(&window), ["  9", "▸ 1", "▸ 5"]);
        assert_eq!(window.app().tree.cursor(), Some(5));
    }

    #[test]
    fn test_an_item_inside_itself_opens_once() {
        let mut window = window();
        window.key("<down>").key("<right>");
        assert_eq!(rows(&window), ["▸ 1", "▾ 5", "  ▾ 5"]);
    }
}
