# Lists, tables, and tabs

[`List`] and [`Table`] show rows of the app's data, and [`Tabs`] shows a row of titles with one selected.

The list and the table are virtualized. The app lends its data as a source on each call, and the widget asks only for the rows on screen, so a hundred thousand rows draw as fast as a screenful. Both widgets share the same keys, cursor, and selection, kept in a [`ListState`].

## List

The app implements [`ListSource`] over its data: how many rows there are, and the line each row shows. `list.lend(&source)` is the widget for one call, the same way a transcript is lent its blocks (see [lending data](widget-contract.md#lending-data)).

```rust
use tuity::geometry::Size;
use tuity::style::Theme;
use tuity::testing::draw_widget;
use tuity::text::Line;
use tuity::ui::WidgetId;
use tuity::widgets::{List, ListSource};

struct Numbers;

impl ListSource for Numbers {
    fn len(&self) -> usize {
        100_000
    }

    fn line(&self, index: usize, _theme: &Theme) -> Line {
        Line::raw(format!("Row {index}"))
    }
}

let mut list = List::new(WidgetId::new("rows"));
list.state_mut().set_count(Numbers.len());
list.state_mut().set_cursor(99_999);
let buffer = draw_widget(&mut list.lend(&Numbers), Size::new(12, 3), &Theme::dark());
assert_eq!(buffer.row_text(2).trim_end(), "Row 99999");
```

| Input                  | Effect                                   |
|------------------------|------------------------------------------|
| Up, Down               | Move the cursor one row                  |
| PageUp, PageDown       | Move the cursor one page                 |
| Home, End              | Move to the first or last row            |
| Enter                  | Activate the row under the cursor        |
| Click                  | Put the cursor on the clicked row        |
| Double click           | Activate the clicked row                 |
| Wheel                  | Scroll                                   |

Each input comes back as a [`ListResponse`]:

```rust
use tuity::input::Input;
use tuity::ui::{EventCx, Widget};
use tuity::widgets::{List, ListResponse, ListSource};

/// The row the input opened, if it opened one.
fn handle(list: &mut List, rows: &impl ListSource, input: &Input, cx: &mut EventCx<'_>) -> Option<usize> {
    match list.lend(rows).handle(input, cx) {
        ListResponse::Activated(row) => Some(row),
        _ => None,
    }
}
```

### Acting on the pointer yourself

`List` moves its cursor on a press and activates a row on a double click. For anything else, such as a menu that chooses on release, ask `list.row_at(point)` which row is there. It answers from where the list was last drawn, so the row it names is the row on screen.

### Selecting several rows

With `.multi_select(true)`:

- Space and Ctrl+click toggle a row and report `Toggled(row)`.
- Shift with a move or a click selects every row from where the range started.
- `list.state().selected()` returns the selected rows in order, and `state_mut()` sets them, for example for an app's own "select all".

The state learns the row count each time the list draws. To place the cursor or select rows before the first draw, as the snippets here do, call `set_count` first.

## Table

A [`Table`] is a list under a header of column titles. Each [`Column`] has a title, a [`ColumnWidth`], and an [`Align`]:

- `Cells(n)` is exactly `n` cells wide.
- `Percent(p)` is `p` percent of the table's width, separators left out.
- `Flex(weight)` shares, by weight, what the other columns leave.

A cell wider than its column is cut at the column's edge, never through a wide character. `.align(Align::Right)` puts numbers against the right edge, and `.separators(true)` draws a line between columns. The app implements [`TableSource`]: the row count and the line each cell shows.

```rust
use tuity::geometry::Size;
use tuity::style::Theme;
use tuity::testing::draw_widget;
use tuity::text::Line;
use tuity::ui::WidgetId;
use tuity::widgets::{Align, Column, ColumnWidth, Table, TableSource};

const PLANETS: [(&str, u16); 3] = [("Earth", 1), ("Mars", 2), ("Jupiter", 95)];

struct Planets;

impl TableSource for Planets {
    fn rows(&self) -> usize {
        PLANETS.len()
    }

    fn cell(&self, row: usize, col: usize, _theme: &Theme) -> Line {
        let (name, moons) = PLANETS[row];
        match col {
            0 => Line::raw(name),
            _ => Line::raw(moons.to_string()),
        }
    }
}

let columns = vec![
    Column::new("Planet", ColumnWidth::Flex(1)),
    Column::new("Moons", ColumnWidth::Cells(5)).align(Align::Right),
];
let mut table = Table::new(WidgetId::new("planets"), columns).multi_select(true);
table.state_mut().set_count(PLANETS.len());
table.state_mut().toggle_selected(2);
let buffer = draw_widget(&mut table.lend(&Planets), Size::new(16, 4), &Theme::dark());
assert!(buffer.row_text(0).starts_with("Planet"));
assert!(buffer.row_text(3).contains("Jupiter"));
assert_eq!(table.state().selected().collect::<Vec<_>>(), [2]);
```

The rows take the same input as a list's and return the same `ListResponse`. `set_columns` changes the columns between frames.

### Sorting by a column

A column made with `.sortable()` asks for its order when its title is clicked. The response is `ListResponse::SortRequested(sort)`: the column, and ascending first, then descending. The table never orders rows itself, so the app sorts its data and calls `set_sort(Some(sort))`, which marks the title with `▲` or `▼`.

```rust
use tuity::widgets::{ListResponse, SortOrder, Table};

/// Sorts `rows` as a click on the header asked.
fn sort(table: &mut Table, rows: &mut [(String, u16)], response: ListResponse) {
    let ListResponse::SortRequested(sort) = response else { return };
    match sort.column {
        0 => rows.sort_by(|a, b| a.0.cmp(&b.0)),
        _ => rows.sort_by_key(|row| row.1),
    }
    if sort.order == SortOrder::Descending {
        rows.reverse();
    }
    table.set_sort(Some(sort));
}
```

The cursor stays on its row number. To keep it on the same item, find the item's new row and set it with `state_mut().set_cursor(row)`.

## Tree

A [`Tree`] shows items inside items, and only what is open is ever asked for. The app implements [`TreeSource`], which knows each item by a number of the app's own: the items inside one, whether one can be opened, the line it shows, and a `version` to change whenever items come, go, or move.

[`FileTree`] is such a source over a folder. It reads each folder the first time it opens, so a large disk costs nothing until it is looked at:

```rust,no_run
use tuity::ui::WidgetId;
use tuity::widgets::{FileTree, Tree, TreeSource};

let mut files = FileTree::new("/home");
let mut tree = Tree::new(WidgetId::new("files"));
let first = files.children(None)[0];
tree.set_open(first, true);
println!("{:?}", files.path(first));
// Later, to see files that came or went; what is open stays open.
files.refresh();
```

Up, Down, and the page keys move as in a list. Right opens an item or steps into it, Left closes it or steps out, and Enter, a double click, or a click on the arrow opens and closes. Enter or a double click on an item that holds no others answers `TreeResponse::Activated` with its number.

To ask for one file, [`FilePicker`] is the two put together, with the folder shown named above and Backspace going up from it. On the view tier it makes a dialog in one line, and `folders()` asks for a folder instead:

```rust
use std::path::PathBuf;

use tuity::geometry::Size;
use tuity::view::controls::file_picker;
use tuity::view::{Element, Layer, layer};

struct Editor {
    asking: bool,
    file: Option<PathBuf>,
}

fn open_dialog(folder: &str) -> Layer<'_, Editor> {
    let picker = file_picker(folder)
        .on_choose(|app: &mut Editor, path| {
            app.file = Some(path);
            app.asking = false;
        })
        .on_cancel(|app| app.asking = false);
    let picker = Element::from(picker).autofocus().bordered("Open a file");
    layer(picker, Size::new(60, 20)).modal()
}
# let _ = open_dialog(".");
```

The `files` example is a small file browser with such a dialog.

## Tabs

[`Tabs`] draws its titles on one row and marks the selected one. Left and Right, or Ctrl+PageUp and Ctrl+PageDown, select the next tab; Home and End select the first and last; a click selects the tab under the pointer. Each reports `TabsResponse::Selected(index)`. When the titles do not fit, they scroll to keep the selected one in sight.

The tabs only choose. The app draws the page of the selected tab itself.

```rust
use tuity::geometry::Size;
use tuity::style::Theme;
use tuity::testing::draw_widget;
use tuity::text::Line;
use tuity::ui::WidgetId;
use tuity::widgets::Tabs;

let titles = ["Inbox", "Archive", "Spam"].map(Line::raw).to_vec();
let mut tabs = Tabs::new(WidgetId::new("folders"), titles);
tabs.set_selected(1);
let buffer = draw_widget(&mut tabs, Size::new(30, 1), &Theme::dark());
assert!(buffer.row_text(0).contains("Archive"));
assert_eq!(tabs.selected(), 1);
```

## On the view tier

The controls `list(source)`, `table(source, &columns)`, and `tabs(titles, selected)` wrap the same widgets (see [the view tier](view-tier.md)). The list and the table report `on_activate(index)` and `on_move(row)`, plus `on_toggle(index)` with `.multi_select(true)`. The tabs report `on_select(index)`. A table control borrows its columns, so the app keeps them in its state:

```rust
use std::collections::BTreeSet;

use tuity::geometry::Size;
use tuity::style::Theme;
use tuity::testing::TreeWindow;
use tuity::text::Line;
use tuity::view::controls::{table, tabs};
use tuity::view::layout::Extent;
use tuity::view::{App, Element, column};
use tuity::widgets::{Column, ColumnWidth, TableSource};

const FOLDERS: [&str; 2] = ["Inbox", "Archive"];

struct Mail;

impl TableSource for Mail {
    fn rows(&self) -> usize {
        3
    }

    fn cell(&self, row: usize, col: usize, _theme: &Theme) -> Line {
        Line::raw(if col == 0 { format!("Message {row}") } else { String::from("ada") })
    }
}

struct Mailbox {
    columns: Vec<Column>,
    folder: usize,
    marked: BTreeSet<usize>,
}

impl App for Mailbox {
    fn view(&self) -> Element<'_, Self> {
        column([
            tabs(&FOLDERS, self.folder)
                .on_select(|app: &mut Self, folder| app.folder = folder)
                .into(),
            Element::from(
                table(&Mail, &self.columns)
                    .multi_select(true)
                    .on_toggle(|app: &mut Self, row| {
                        if !app.marked.remove(&row) {
                            app.marked.insert(row);
                        }
                    }),
            )
            .height(Extent::Flex(1)),
        ])
    }
}

let columns = vec![
    Column::new("Subject", ColumnWidth::Flex(1)),
    Column::new("From", ColumnWidth::Cells(6)),
];
let mailbox = Mailbox { columns, folder: 0, marked: BTreeSet::new() };
let mut window = TreeWindow::new(mailbox, Size::new(30, 6));
window.key("<tab> <right>");
assert_eq!(window.app().folder, 1);
window.key("<tab> SPC <down> <down> SPC");
assert_eq!(window.app().marked, BTreeSet::from([0, 2]));
```

## Keys

The list and the table look up their keys in a `Keymap<ListAction>`. Replace it with `.keymap(..)` on the widget or its view control, for example to move with `j` and `k`, or jump to the first row with `g g` (see [keymaps](widget-contract.md#keymaps)). The tabs' keys are fixed.

[`List`]: https://docs.rs/tuity/latest/tuity/widgets/struct.List.html
[`ListSource`]: https://docs.rs/tuity/latest/tuity/widgets/trait.ListSource.html
[`ListResponse`]: https://docs.rs/tuity/latest/tuity/widgets/enum.ListResponse.html
[`ListState`]: https://docs.rs/tuity/latest/tuity/model/struct.ListState.html
[`Table`]: https://docs.rs/tuity/latest/tuity/widgets/struct.Table.html
[`TableSource`]: https://docs.rs/tuity/latest/tuity/widgets/trait.TableSource.html
[`Column`]: https://docs.rs/tuity/latest/tuity/widgets/struct.Column.html
[`ColumnWidth`]: https://docs.rs/tuity/latest/tuity/widgets/enum.ColumnWidth.html
[`Align`]: https://docs.rs/tuity/latest/tuity/widgets/enum.Align.html
[`Tabs`]: https://docs.rs/tuity/latest/tuity/widgets/struct.Tabs.html
[`FilePicker`]: https://docs.rs/tuity/latest/tuity/widgets/struct.FilePicker.html
[`FileTree`]: https://docs.rs/tuity/latest/tuity/widgets/struct.FileTree.html
[`Tree`]: https://docs.rs/tuity/latest/tuity/widgets/struct.Tree.html
[`TreeSource`]: https://docs.rs/tuity/latest/tuity/widgets/trait.TreeSource.html
