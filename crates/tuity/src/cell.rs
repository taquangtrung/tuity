//! The cell grid a frame is drawn into: [`Cell`]s in a [`CellBuffer`],
//! with an optional [`Cursor`], and [`CellBuffer::diff`], which finds the
//! runs of cells that changed since the last frame.
//!
//! A wide cluster (most CJK characters and emoji) spans two columns: a
//! [`CellWidth::Wide`] cell holding it, then a [`CellWidth::Continuation`]
//! cell holding nothing. The buffer keeps pairs whole: overwriting either
//! half blanks the other.

use std::fmt;

use crate::geometry::{Point, Rect, Size};
use crate::image::{Image, Placement};
use crate::style::Style;
use crate::style::link::{LinkId, LinkTable};
use crate::text::width::{cluster_width, clusters};

// ========================================================================
// Constants
// ========================================================================

/// What an empty cell holds.
const BLANK: char = ' ';

/// The columns a wide character takes.
const WIDE_COLUMNS: usize = 2;

// ========================================================================
// Data Structures
// ========================================================================

/// A grid of cells, row after row, with an optional cursor and the URLs of
/// the hyperlinks its cells name.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CellBuffer {
    /// The colours a cell blanked later takes.
    base: Style,
    /// The cells, row after row.
    cells: Vec<Cell>,
    /// The cursor, or `None` when hidden.
    cursor: Option<Cursor>,
    /// The URLs of the links drawn.
    links: LinkTable,
    /// The pictures drawn.
    placements: Vec<Placement>,
    /// The size in cells.
    size: Size,
}

/// One grid cell: the cluster drawn in it, its style, and its part in
/// double-width layout. The default cell is a blank with no style.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub struct Cell {
    /// How the cell is drawn.
    pub style: Style,
    /// The cluster drawn; ignored in a continuation cell.
    pub symbol: CompactSymbol,
    /// The cell's part in double-width layout.
    pub width: CellWidth,
}

/// A grapheme cluster stored as its first character plus, in the rare case
/// it has more (an emoji ZWJ sequence, a combining mark), the rest on the
/// heap, so the common cell carries no allocation.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct CompactSymbol {
    /// The cluster's first character.
    first: char,
    /// The characters after `first`, or `None` when `first` is all of it.
    tail: Option<Box<str>>,
}

/// A cell's part in double-width layout.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum CellWidth {
    /// The right half of a wide cluster, drawn by the cell to its left.
    Continuation,
    /// A cluster one column wide.
    #[default]
    Single,
    /// The left half of a wide cluster, drawn across this column and the next.
    Wide,
}

/// Where the terminal cursor is shown and how.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Cursor {
    /// The cell the cursor sits on.
    pub position: Point,
    /// How it is drawn.
    pub shape: CursorShape,
}

/// How the cursor is drawn.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum CursorShape {
    /// A thin vertical line, the usual insert cursor.
    Bar,
    /// The whole cell.
    #[default]
    Block,
    /// A line along the cell's bottom.
    Underline,
}

/// A run of changed cells on one row, left to right.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Run<'a> {
    /// The cells, the first at `x`.
    pub cells: &'a [Cell],
    /// The column of the first cell.
    pub x: u16,
    /// The row.
    pub y: u16,
}

// ========================================================================
// Cell Implementations
// ========================================================================

impl Cell {
    /// A cell drawing `c` with no style: wide when `c` takes two columns,
    /// as most CJK characters do, single otherwise.
    pub fn new(c: char) -> Self {
        Self::styled(c, Style::new())
    }

    /// A cell drawing `c` in `style`: wide when `c` takes two columns, as
    /// most CJK characters do, single otherwise.
    pub fn styled(c: char, style: Style) -> Self {
        let width = match cluster_width(c.encode_utf8(&mut [0; 4])) {
            WIDE_COLUMNS => CellWidth::Wide,
            _ => CellWidth::Single,
        };
        Self {
            style,
            symbol: CompactSymbol::from_char(c),
            width,
        }
    }

    /// The right half of a wide cluster drawn in `style`.
    fn continuation(style: Style) -> Self {
        Self {
            style,
            symbol: CompactSymbol::from_char(BLANK),
            width: CellWidth::Continuation,
        }
    }
}

impl Default for Cell {
    fn default() -> Self {
        Self::new(BLANK)
    }
}

// ========================================================================
// CellBuffer Implementations
// ========================================================================

impl CellBuffer {
    /// A grid of `size`, all blank, with no cursor.
    pub fn new(size: Size) -> Self {
        Self {
            cells: vec![Cell::default(); size.area()],
            cursor: None,
            base: Style::new(),
            links: LinkTable::new(),
            placements: Vec::new(),
            size,
        }
    }

    /// The size in cells.
    pub fn size(&self) -> Size {
        self.size
    }

    /// The whole grid as a rect at the origin.
    pub fn area(&self) -> Rect {
        Rect::from_size(self.size)
    }

    /// Changes the size to `size`, blanking every cell and hiding the cursor.
    pub fn resize(&mut self, size: Size) {
        self.size = size;
        self.cells.clear();
        self.cells.resize(size.area(), Cell::default());
        self.cursor = None;
        self.links.clear();
        self.placements.clear();
        self.base = Style::new();
    }

    /// Makes every cell blank, hides the cursor, and drops the links.
    pub fn clear(&mut self) {
        self.cells.fill(Cell::default());
        self.cursor = None;
        self.links.clear();
        self.placements.clear();
        self.base = Style::new();
    }

    /// The cell at `point`, or `None` outside the grid.
    pub fn get(&self, point: Point) -> Option<&Cell> {
        self.index_of(point).map(|index| &self.cells[index])
    }

    /// The cells of row `y`, or an empty slice outside the grid.
    pub fn row(&self, y: u16) -> &[Cell] {
        let width = usize::from(self.size.width);
        let start = usize::from(y) * width;
        self.cells.get(start..start + width).unwrap_or(&[])
    }

    /// Writes `cell` at `point`, keeping wide pairs whole: a half it
    /// overwrites blanks its other half, a wide cell also takes the column
    /// to its right, and a wide cell that would stick out of the grid is
    /// written as a blank. Outside the grid nothing is written.
    pub fn set(&mut self, point: Point, cell: Cell) {
        let Some(index) = self.index_of(point) else {
            return;
        };
        self.break_pair_at(point);
        if cell.width != CellWidth::Wide {
            self.cells[index] = cell;
            return;
        }
        let right = Point::new(point.x.saturating_add(1), point.y);
        let Some(right_index) = self.index_of(right).filter(|_| point.x < u16::MAX) else {
            self.cells[index] = Cell::styled(BLANK, cell.style);
            return;
        };
        self.break_pair_at(right);
        self.cells[right_index] = Cell::continuation(cell.style);
        self.cells[index] = cell;
    }

    /// Writes `text` along the top row of `area` from its left edge, one
    /// cluster per cell or two for a wide one, stopping at the area's right
    /// edge; a wide cluster that would cross it is left off. Zero-width
    /// clusters are skipped. Returns the cells written.
    pub fn set_str(&mut self, area: Rect, text: &str, style: Style) -> u16 {
        let area = area.intersection(self.area());
        if area.is_empty() {
            return 0;
        }
        let mut x = area.x;
        for cluster in clusters(text) {
            let width = match cluster.width {
                0 => continue,
                1 => CellWidth::Single,
                _ => CellWidth::Wide,
            };
            let cells = if width == CellWidth::Wide { 2 } else { 1 };
            let Some(end) = x.checked_add(cells).filter(|end| *end <= area.right()) else {
                break;
            };
            let cell = Cell {
                style,
                symbol: CompactSymbol::new(cluster.text),
                width,
            };
            self.set(Point::new(x, area.y), cell);
            x = end;
        }
        x - area.x
    }

    /// Writes `cell` into every cell of `area`.
    pub fn fill(&mut self, area: Rect, cell: Cell) {
        let area = area.intersection(self.area());
        for y in area.y..area.bottom() {
            for x in area.x..area.right() {
                self.set(Point::new(x, y), cell.clone());
            }
        }
    }

    /// Lays `style` over the style of every cell in `area`.
    pub fn patch_style(&mut self, area: Rect, style: Style) {
        let area = area.intersection(self.area());
        for y in area.y..area.bottom() {
            for x in area.x..area.right() {
                if let Some(index) = self.index_of(Point::new(x, y)) {
                    let cell = &mut self.cells[index];
                    cell.style = cell.style.patch(style);
                }
            }
        }
    }

    /// Shows the cursor at `cursor`, or hides it with `None`.
    pub fn set_cursor(&mut self, cursor: Option<Cursor>) {
        self.cursor = cursor;
    }

    /// The cursor, or `None` when hidden.
    pub fn cursor(&self) -> Option<Cursor> {
        self.cursor
    }

    /// Adds a hyperlink to `url` and returns the id a style names it by.
    pub fn insert_link(&mut self, url: &str) -> LinkId {
        self.links.insert(url)
    }

    /// The URL of the hyperlink `id`, if this frame added it.
    pub fn link_url(&self, id: LinkId) -> Option<&str> {
        self.links.url(id)
    }

    /// Draws `image`, the whole of which takes `whole` cells, in `area`,
    /// showing the part from its cell `offset` on.
    pub fn place(&mut self, image: &Image, whole: Size, area: Rect, offset: Point) {
        self.place_as(Image::half_blocks, image, whole, area, offset);
    }

    /// [`CellBuffer::place`], by characters of different weight instead of
    /// colours.
    pub(crate) fn place_shaded(&mut self, image: &Image, whole: Size, area: Rect, offset: Point) {
        self.place_as(Image::shaded, image, whole, area, offset);
    }

    /// Draws `image` in the cells `draw` makes of it.
    fn place_as(
        &mut self,
        draw: fn(&Image, Size, Rect) -> Vec<Cell>,
        image: &Image,
        whole: Size,
        area: Rect,
        offset: Point,
    ) {
        let area = area.intersection(self.area());
        if area.is_empty() {
            return;
        }
        let shown = Rect::new(offset.x, offset.y, area.width, area.height);
        let placement = Placement {
            area,
            cells: draw(image, whole, shown),
            image: image.clone(),
            offset,
            whole,
        };
        self.insert_placement(placement);
    }

    /// Gives every cell the colours of `base` where it has none of its own,
    /// the clear parts of pictures too.
    pub(crate) fn set_base(&mut self, base: Style) {
        self.base = Style {
            bg: base.bg,
            fg: base.fg,
            ..Style::new()
        };
        let pictures = self.placements.iter_mut();
        let drawn = pictures.flat_map(|placement| &mut placement.cells);
        for cell in self.cells.iter_mut().chain(drawn) {
            cell.style = self.base.patch(cell.style);
        }
    }

    /// Clears `area` to the colours a cell with none of its own has.
    pub(crate) fn blank(&mut self, area: Rect) {
        self.fill(area, Cell::styled(' ', self.base));
    }

    /// The pictures drawn, in the order they were.
    pub(crate) fn placements(&self) -> &[Placement] {
        &self.placements
    }

    /// Notes `placement` and writes its cells.
    fn insert_placement(&mut self, placement: Placement) {
        let area = placement.area;
        let points = (area.y..area.bottom())
            .flat_map(|y| (area.x..area.right()).map(move |x| Point::new(x, y)));
        for (point, cell) in points.zip(&placement.cells) {
            self.set(point, cell.clone());
        }
        self.placements.push(placement);
    }

    /// Notes that the pictures of `other`, whose cells were copied here, are
    /// drawn here too.
    pub(crate) fn take_placements(&mut self, other: &Self) {
        self.placements.extend_from_slice(&other.placements);
    }

    /// The runs of cells that differ from `previous`, in row order. A run
    /// never starts on a continuation cell: it starts at the wide cell that
    /// draws it. When the sizes differ every row is one run. A linked cell
    /// differs when its URL does, even under the same [`LinkId`].
    pub fn diff<'a>(&'a self, previous: &Self) -> impl Iterator<Item = Run<'a>> {
        let same = |cell: &Cell, before: &Cell| {
            cell == before
                && cell
                    .style
                    .link
                    .is_none_or(|id| self.links.url(id) == previous.links.url(id))
        };
        let mut runs = Vec::new();
        for y in 0..self.size.height {
            let row = self.row(y);
            if previous.size != self.size {
                runs.push(Run {
                    cells: row,
                    x: 0,
                    y,
                });
                continue;
            }
            push_row_runs(row, previous.row(y), y, same, &mut runs);
        }
        runs.into_iter()
    }

    /// The symbols of row `y` joined, continuation cells left out.
    pub fn row_text(&self, y: u16) -> String {
        let mut text = String::new();
        for cell in self.row(y) {
            if cell.width != CellWidth::Continuation {
                text.push_str(&cell.symbol.to_string());
            }
        }
        text
    }

    /// Blanks the other half of the wide pair `point` is part of, if any.
    fn break_pair_at(&mut self, point: Point) {
        let Some(index) = self.index_of(point) else {
            return;
        };
        let other = match self.cells[index].width {
            CellWidth::Continuation => point.x.checked_sub(1).map(|x| Point::new(x, point.y)),
            CellWidth::Wide => point.x.checked_add(1).map(|x| Point::new(x, point.y)),
            CellWidth::Single => None,
        };
        let Some(other_index) = other.and_then(|other| self.index_of(other)) else {
            return;
        };
        let style = self.cells[other_index].style;
        self.cells[other_index] = Cell::styled(BLANK, style);
    }

    /// The position of `point` in `cells`, or `None` outside the grid.
    fn index_of(&self, point: Point) -> Option<usize> {
        let inside = point.x < self.size.width && point.y < self.size.height;
        inside.then(|| usize::from(point.y) * usize::from(self.size.width) + usize::from(point.x))
    }
}

// ========================================================================
// CompactSymbol Implementations
// ========================================================================

impl CompactSymbol {
    /// The symbol of the cluster `cluster`; a blank when it is empty.
    pub fn new(cluster: &str) -> Self {
        let mut chars = cluster.chars();
        let Some(first) = chars.next() else {
            return Self::from_char(BLANK);
        };
        let rest = chars.as_str();
        Self {
            first,
            tail: (!rest.is_empty()).then(|| rest.into()),
        }
    }

    /// The symbol of the one character `c`.
    pub const fn from_char(c: char) -> Self {
        Self {
            first: c,
            tail: None,
        }
    }

    /// Whether the symbol is the one character `c`.
    pub fn is_char(&self, c: char) -> bool {
        self.first == c && self.tail.is_none()
    }
}

impl fmt::Display for CompactSymbol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.first)?;
        match &self.tail {
            Some(tail) => f.write_str(tail),
            None => Ok(()),
        }
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Pushes the runs where `row` differs from `previous`, cell by cell as
/// `same` tells, onto `runs`.
fn push_row_runs<'a>(
    row: &'a [Cell],
    previous: &[Cell],
    y: u16,
    same: impl Fn(&Cell, &Cell) -> bool,
    runs: &mut Vec<Run<'a>>,
) {
    let mut x = 0;
    while x < row.len() {
        if same(&row[x], &previous[x]) {
            x += 1;
            continue;
        }
        let mut start = x;
        if row[start].width == CellWidth::Continuation && start > 0 {
            start -= 1;
        }
        while x < row.len() && !same(&row[x], &previous[x]) {
            x += 1;
        }
        if x < row.len() && row[x].width == CellWidth::Continuation {
            x += 1;
        }
        let x_start = u16::try_from(start).unwrap_or(u16::MAX);
        runs.push(Run {
            cells: &row[start..x],
            x: x_start,
            y,
        });
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::Color;

    fn buffer(width: u16, height: u16) -> CellBuffer {
        CellBuffer::new(Size::new(width, height))
    }

    #[test]
    fn test_wide_cluster_occupies_two_cells_and_marks_the_second_as_continuation() {
        let mut buf = buffer(4, 1);
        let written = buf.set_str(buf.area(), "a漢", Style::new());
        assert_eq!(written, 3);
        assert_eq!(
            buf.get(Point::new(1, 0)).map(|c| c.width),
            Some(CellWidth::Wide)
        );
        assert_eq!(
            buf.get(Point::new(2, 0)).map(|c| c.width),
            Some(CellWidth::Continuation)
        );
        assert_eq!(buf.row_text(0), "a漢 ");
    }

    #[test]
    fn test_a_wide_char_cell_occupies_two_columns() {
        let mut buf = buffer(3, 1);
        buf.set(Point::new(0, 0), Cell::new('漢'));
        buf.set(Point::new(2, 0), Cell::new('a'));
        let width = |x| buf.get(Point::new(x, 0)).unwrap().width;
        assert_eq!(width(0), CellWidth::Wide);
        assert_eq!(width(1), CellWidth::Continuation);
        assert_eq!(width(2), CellWidth::Single);
        assert_eq!(buf.row_text(0), "漢a");
    }

    #[test]
    fn test_overwriting_half_of_a_wide_cluster_blanks_the_other_half() {
        let mut buf = buffer(4, 1);
        buf.set_str(buf.area(), "漢字", Style::new());
        buf.set(Point::new(1, 0), Cell::new('x'));
        assert_eq!(buf.row_text(0), " x字");
        buf.set(Point::new(2, 0), Cell::new('y'));
        assert_eq!(buf.row_text(0), " xy ");
        assert!(
            buf.row(0)
                .iter()
                .all(|cell| cell.width == CellWidth::Single)
        );
    }

    #[test]
    fn test_wide_cell_at_the_last_column_becomes_a_blank() {
        let mut buf = buffer(2, 1);
        let wide = Cell {
            width: CellWidth::Wide,
            ..Cell::new('漢')
        };
        buf.set(Point::new(1, 0), wide);
        assert_eq!(buf.row_text(0), "  ");
    }

    #[test]
    fn test_diff_of_identical_buffers_is_empty() {
        let mut a = buffer(5, 2);
        a.set_str(a.area(), "hello", Style::new());
        assert_eq!(a.diff(&a.clone()).count(), 0);
    }

    #[test]
    fn test_diff_reports_only_changed_runs_in_row_order() {
        let previous = buffer(6, 3);
        let mut next = previous.clone();
        next.set_str(Rect::new(1, 2, 2, 1), "zz", Style::new());
        next.set_str(Rect::new(0, 0, 1, 1), "a", Style::new());
        next.set_str(Rect::new(4, 0, 2, 1), "bc", Style::new());
        let runs: Vec<(u16, u16, usize)> = next
            .diff(&previous)
            .map(|run| (run.x, run.y, run.cells.len()))
            .collect();
        assert_eq!(runs, [(0, 0, 1), (4, 0, 2), (1, 2, 2)]);
    }

    #[test]
    fn test_diff_starts_a_run_at_the_wide_cell_of_a_changed_continuation() {
        let mut previous = buffer(4, 1);
        previous.set_str(previous.area(), "漢", Style::new());
        let mut next = previous.clone();
        let red = Style::new().fg(Color::Indexed(1));
        next.patch_style(Rect::new(1, 0, 1, 1), red);
        let runs: Vec<(u16, usize)> = next
            .diff(&previous)
            .map(|run| (run.x, run.cells.len()))
            .collect();
        assert_eq!(runs, [(0, 2)]);
    }

    #[test]
    fn test_diff_reports_a_cell_whose_link_id_now_names_another_url() {
        let hash = LinkId::new("https://a.example");
        let mut previous = buffer(2, 1);
        let a = previous.links.insert_at(hash, "https://a.example");
        previous.set_str(previous.area(), "go", Style::new().link(a));
        let mut next = buffer(2, 1);
        let b = next.links.insert_at(hash, "https://b.example");
        next.set_str(next.area(), "go", Style::new().link(b));
        assert_eq!(a, b, "the id is free again in the next frame");
        let runs: Vec<(u16, usize)> = next
            .diff(&previous)
            .map(|run| (run.x, run.cells.len()))
            .collect();
        assert_eq!(runs, [(0, 2)]);
    }

    #[test]
    fn test_set_str_leaves_off_a_wide_cluster_at_the_last_u16_column() {
        let mut buf = buffer(u16::MAX, 1);
        let area = Rect::new(u16::MAX - 1, 0, u16::MAX, 1);
        assert_eq!(buf.set_str(area, "漢", Style::new()), 0);
        assert_eq!(buf.get(Point::new(u16::MAX - 1, 0)), Some(&Cell::default()));
    }

    #[test]
    fn test_set_str_clips_at_the_area_edge() {
        let mut buf = buffer(10, 2);
        assert_eq!(
            buf.set_str(Rect::new(2, 1, 3, 1), "abcdef", Style::new()),
            3
        );
        assert_eq!(buf.row_text(1), "  abc     ");
        assert_eq!(
            buf.set_str(Rect::new(0, 0, 3, 1), "ab漢", Style::new()),
            2,
            "wide left off"
        );
        assert_eq!(
            buf.set_str(Rect::new(8, 5, 3, 1), "abc", Style::new()),
            0,
            "outside"
        );
    }
}
