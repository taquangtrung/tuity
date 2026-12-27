//! Every page of widgets shown in the README, each in a theme of its own.
//! F1 to F5 turn the pages, Tab moves the keyboard, `m` opens a menu, and
//! Ctrl+C quits. Run
//! with `cargo run --example gallery --features testing,syntax`, or add
//! `-- docs/images` to write the README's pictures instead.

use std::env;
use std::error::Error;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use tuity::geometry::{Point, Rect, Size};
use tuity::image::Image;
use tuity::input::Input;
use tuity::key::{Key, KeyCode, Mods};
use tuity::runtime::RunOptions;
use tuity::style::{Color, Rgb, Role, Theme};
use tuity::testing::{TreeWindow, render_svg};
use tuity::text::{DiffOptions, Line, SyntaxHighlighter, render_diff_highlighted};
use tuity::ui::{EventCx, Frame, Widget, WidgetId};
use tuity::view::controls::{
    bar_chart, button, checkbox, list, picker, picture, progress, rule, select, sparkline,
    splitter, status_line, table, tabs, text_area, text_field, toasts, transcript, tree,
};
use tuity::view::layout::{Edges, Extent};
use tuity::view::{App, Calls, Control, Element, column, layer, row, run_app, scroll, text};
use tuity::widgets::{
    Bar, Column, ColumnWidth, ContextMenu, ListSource, MarkdownLog, MenuItem, MenuResponse, Panes,
    PickerSource, Segment, Spinner, Suggestion, TableSource, Toast, Toasts, TreeSource, Trigger,
};

// ========================================================================
// Constants
// ========================================================================

/// The size of the pictures, in cells.
const PICTURE: Size = Size::new(92, 26);

/// The pages: a title, the file its picture goes to, its theme, and the keys
/// pressed before the picture is taken.
const PAGES: [Page; 5] = [
    Page {
        file: "chat.svg",
        keys: &["/"],
        theme: "nord",
        title: "Chat",
    },
    Page {
        file: "browse.svg",
        keys: &["<right>", "<down>", "<down>", "<right>", "<down>", "m"],
        theme: "catppuccin",
        title: "Browse",
    },
    Page {
        file: "form.svg",
        keys: &[],
        theme: "gruvbox",
        title: "Form",
    },
    Page {
        file: "charts.svg",
        keys: &[],
        theme: "dracula",
        title: "Charts",
    },
    Page {
        file: "diff.svg",
        keys: &[],
        theme: "solarized-light",
        title: "Diff",
    },
];

/// The titles of the pages, for the tabs.
const TITLES: [&str; PAGES.len()] = [
    PAGES[0].title,
    PAGES[1].title,
    PAGES[2].title,
    PAGES[3].title,
    PAGES[4].title,
];

/// The reply the chat shows.
const REPLY: &str = "\
## Reading a file by lines

Open the file, wrap it in a **buffered** reader, and take its [lines][docs]:

```rust
let file = File::open(\"notes.txt\")?;
for line in BufReader::new(file).lines() {
    println!(\"{}\", line?); // one at a time
}
```

| Way | Memory |
|-----|--------|
| `lines` | one line |
| `read_to_string` | the whole file |

[docs]: https://doc.rust-lang.org/std/io/trait.BufRead.html
";

/// The change the diff page shows.
const DIFF: &str = "\
--- a/src/greet.rs
+++ b/src/greet.rs
@@ -1,9 +1,12 @@
 use std::env;
 
-/// Greets the world.
-fn greet(name: &str) -> String {
-    format!(\"Hello, {name}\")
+/// Greets whoever is asked for, politely when it is early.
+fn greet(name: &str, hour: u32) -> String {
+    match hour {
+        0..12 => format!(\"Good morning, {name}\"),
+        _ => format!(\"Hello, {name}\"),
+    }
 }
 
 fn main() {
-    println!(\"{}\", greet(\"world\"));
+    let name = env::args().nth(1).unwrap_or(\"world\".into());
+    println!(\"{}\", greet(&name, 9));
 }
";

/// The files the tree shows: each its name, and the numbers of those in it.
const FILES: [(&str, &[usize]); 11] = [
    ("src", &[1, 2, 5]),
    ("main.rs", &[]),
    ("parser", &[3, 4]),
    ("lexer.rs", &[]),
    ("mod.rs", &[]),
    ("render.rs", &[]),
    ("tests", &[7]),
    ("parser.rs", &[]),
    ("Cargo.toml", &[]),
    ("LICENSE", &[]),
    ("README.md", &[]),
];

/// The outermost of them.
const ROOTS: [usize; 5] = [0, 6, 8, 9, 10];

/// The rows of the table.
const JOBS: [[&str; 4]; 6] = [
    ["build", "passed", "1m 12s", "main"],
    ["test", "passed", "3m 40s", "main"],
    ["lint", "failed", "0m 18s", "parser"],
    ["docs", "passed", "0m 51s", "main"],
    ["bench", "running", "2m 05s", "parser"],
    ["release", "waiting", "", "main"],
];

/// The entries of the list and the picker.
const COMMANDS: [&str; 7] = [
    "Open file",
    "Open recent",
    "Close tab",
    "Split pane",
    "Switch theme",
    "Copy path",
    "Reopen closed tab",
];

/// The choices of the select.
const REGIONS: [(u8, &str); 3] = [(0, "Europe"), (1, "Asia"), (2, "Americas")];

/// The pixels each side of the picture shown.
const SIDE: u32 = 96;

/// The values of the sparkline.
const SAMPLES: usize = 120;

/// The cell the menu opens below.
const MENU_ANCHOR: Point = Point::new(14, 8);

/// The size of the dialog.
const DIALOG: Size = Size::new(36, 7);

// ========================================================================
// Data Structures
// ========================================================================

/// One page of the gallery.
struct Page {
    /// The file its picture goes to.
    file: &'static str,
    /// The keys pressed before the picture is taken.
    keys: &'static [&'static str],
    /// The name of its theme.
    theme: &'static str,
    /// Its title.
    title: &'static str,
}

/// The gallery.
struct Gallery {
    /// The bars of the chart.
    bars: Vec<Bar>,
    /// Whether the checkbox is checked.
    checked: bool,
    /// The columns of the table.
    columns: [Column; 4],
    /// What the text area of the chat holds, and how often it changed.
    draft: (String, u64),
    /// Highlights the diff.
    highlighter: Arc<SyntaxHighlighter>,
    /// The picture.
    image: Image,
    /// The chat's replies.
    log: MarkdownLog,
    /// Whether the menu is open.
    menu: bool,
    /// What the field holds.
    name: String,
    /// The notices of the chat.
    notices: Toasts,
    /// The page shown.
    page: usize,
    /// The region chosen.
    region: u8,
    /// The values of the sparkline.
    samples: Vec<f64>,
    /// The columns the tree takes.
    side: u16,
    /// What `/` offers in the chat.
    triggers: [Trigger<'static>; 1],
}

/// The items of the tree, the table, the list, and the picker.
struct Items;

/// The context menu as a control: the view tier has none of its own.
struct Menu;

/// The spinner as a control.
struct Turning;

// ========================================================================
// Gallery Implementations
// ========================================================================

impl Gallery {
    /// The gallery on page `page`.
    fn new(page: usize) -> Self {
        let highlighter = Arc::new(SyntaxHighlighter::new());
        let mut log = MarkdownLog::new()
            .with_highlighter(Arc::clone(&highlighter))
            .with_framed_code();
        log.append(REPLY);
        log.finish();
        let mut notices = Toasts::new();
        notices.push(Toast::success("Saved to notes.md"));
        let offered = vec![
            Suggestion::new("/clear").detail("start again"),
            Suggestion::new("/compact").detail("shorten the history"),
            Suggestion::new("/theme").detail("choose the colours"),
        ];
        Self {
            bars: vec![
                Bar::new("Rust", 68.2).text("68.2%"),
                Bar::new("TypeScript", 21.4).text("21.4%"),
                Bar::new("Shell", 7.9).text("7.9%").role(Role::Warning),
                Bar::new("Other", 2.5).text("2.5%").role(Role::Error),
            ],
            checked: true,
            columns: [
                Column::new("Job", ColumnWidth::Flex(1)),
                Column::new("State", ColumnWidth::Flex(1)),
                Column::new("Took", ColumnWidth::Cells(8)),
                Column::new("Branch", ColumnWidth::Flex(1)),
            ],
            draft: (String::new(), 0),
            highlighter,
            image: sphere(),
            log,
            menu: false,
            name: "Ada".into(),
            notices,
            page,
            region: 1,
            samples: (0..SAMPLES).map(sample).collect(),
            side: 24,
            triggers: [Trigger::new('/', Vec::leak(offered)).at_start()],
        }
    }

    /// A streamed reply, an editor, suggestions, and a notice.
    fn chat(&self) -> Element<'_, Self> {
        let replies: Element<'_, Self> = transcript(&self.log).copy_on_select().into();
        let draft: Element<'_, Self> = text_area(&self.draft.0, self.draft.1)
            .placeholder("Ask anything, or type / for commands")
            .suggest(&self.triggers)
            .on_change(|app: &mut Self, text| {
                app.draft = (text, app.draft.1 + 1);
            })
            .into();
        column([
            replies.height(Extent::Flex(1)),
            draft.id("draft").autofocus().bordered("Message"),
            toasts(&self.notices).into(),
        ])
    }

    /// A tree, a line to drag, a table, and a list.
    fn browse(&self) -> Element<'_, Self> {
        let files: Element<'_, Self> = tree(&Items).into();
        let line = splitter(Panes::SideBySide).on_move(|app: &mut Self, cells| {
            app.side = app.side.saturating_add_signed(cells).clamp(12, 48);
        });
        let jobs: Element<'_, Self> = table(&Items, &self.columns).separators(true).into();
        let commands: Element<'_, Self> = list(&Items).into();
        let panes = row([
            files
                .id("files")
                .autofocus()
                .width(Extent::Cells(self.side)),
            line.into(),
            column([
                jobs.height(Extent::Cells(9)),
                rule(Some("Commands")).into(),
                commands.height(Extent::Flex(1)),
            ])
            .width(Extent::Flex(1)),
        ])
        .gap(1)
        .height(Extent::Flex(1));
        let mut parts = vec![panes.id("panes")];
        if self.menu {
            parts.push(Element::control(Menu).id("menu"));
        }
        column(parts)
    }

    /// Fields, choices, buttons, a picker, and a dialog above them.
    fn form(&self) -> Element<'_, Self> {
        let name = text_field(&self.name).on_change(|app: &mut Self, name| app.name = name);
        let region =
            select(&REGIONS, &self.region).on_change(|app: &mut Self, region| app.region = region);
        let news = checkbox("Send me the news", self.checked)
            .on_change(|app: &mut Self, on| app.checked = on);
        let secret = text_field("correct horse").masked();
        let fields = column([
            Element::from(name).bordered("Name"),
            Element::from(secret).bordered("Password"),
            Element::from(region).bordered("Region"),
            news.into(),
            row([
                button("Sign up").on_press(|_| {}).into(),
                button("Cancel").on_press(|_| {}).into(),
            ])
            .gap(2),
        ])
        .gap(1);
        let commands: Element<'_, Self> = picker(&Items).into();
        let dialog = column([
            text(Line::raw("Throw the draft away?")),
            row([
                button("Discard").on_press(|_| {}).into(),
                button("Keep").on_press(|_| {}).into(),
            ])
            .gap(2),
        ])
        .gap(1)
        .padding(Edges::all(1))
        .bordered("Confirm");
        row([
            fields.width(Extent::Flex(1)),
            commands
                .bordered("Run a command")
                .height(Extent::Cells(12))
                .width(Extent::Flex(1)),
        ])
        .gap(2)
        .overlay_if(true, layer(dialog, DIALOG))
    }

    /// A sparkline, bars, progress, and a picture.
    fn charts(&self) -> Element<'_, Self> {
        let load: Element<'_, Self> = sparkline(&self.samples).most(100.0).into();
        let bars: Element<'_, Self> = bar_chart(&self.bars).into();
        let known: Element<'_, Self> = progress(0.62).label("Copying").into();
        let done: Element<'_, Self> = progress(1.0).label("Checked").into();
        let image: Element<'_, Self> = picture(&self.image).into();
        column([
            load.bordered("Load").height(Extent::Cells(7)),
            row([
                column([
                    bars.bordered("Languages"),
                    column([
                        known,
                        done,
                        row([Element::control(Turning), text(Line::raw("Fetching"))]),
                    ])
                    .gap(1)
                    .bordered("Progress"),
                ])
                .width(Extent::Flex(1)),
                image.bordered("Picture").width(Extent::Cells(36)),
            ])
            .height(Extent::Flex(1)),
        ])
    }

    /// A change to a file.
    fn diff(&self) -> Element<'_, Self> {
        let options = DiffOptions::default();
        let theme = self.theme();
        let diff = render_diff_highlighted(DIFF, None, &theme, options, &self.highlighter);
        scroll(text(diff)).id("diff")
    }
}

impl App for Gallery {
    fn view(&self) -> Element<'_, Self> {
        let page = match self.page {
            0 => self.chat(),
            1 => self.browse(),
            2 => self.form(),
            3 => self.charts(),
            _ => self.diff(),
        };
        let theme = self.theme();
        let dim = theme.style(Role::Dim);
        let hint = Line::styled("F1 to F5 turn the page", dim);
        let name = Line::styled(PAGES[self.page].theme, theme.style(Role::Accent));
        let pages: Element<'_, Self> = tabs(&TITLES, self.page)
            .on_select(|app: &mut Self, page| app.page = page)
            .into();
        let status: Element<'_, Self> = status_line()
            .left(Segment::new(hint, 1))
            .right(Segment::new(name, 2))
            .into();
        column([
            pages.id("pages"),
            page.id(PAGES[self.page].title).height(Extent::Flex(1)),
            status.id("status"),
        ])
        .gap(1)
    }

    fn key(&mut self, key: Key, cx: &mut EventCx<'_>) -> bool {
        match key.code {
            KeyCode::F(number) if (1..=PAGES.len()).contains(&usize::from(number)) => {
                self.page = usize::from(number) - 1;
            }
            KeyCode::Char('m') => self.menu = self.page == 1,
            KeyCode::Char('c') if key.mods == Mods::CTRL => cx.quit(),
            _ => return false,
        }
        true
    }

    fn theme(&self) -> Theme {
        Theme::named(PAGES[self.page].theme).unwrap_or_default()
    }
}

// ========================================================================
// Items Implementations
// ========================================================================

impl ListSource for Items {
    fn len(&self) -> usize {
        COMMANDS.len()
    }

    fn line(&self, index: usize, _theme: &Theme) -> Line {
        Line::raw(COMMANDS[index])
    }
}

impl PickerSource for Items {
    fn len(&self) -> usize {
        COMMANDS.len()
    }

    fn label(&self, index: usize) -> &str {
        COMMANDS[index]
    }
}

impl TableSource for Items {
    fn rows(&self) -> usize {
        JOBS.len()
    }

    fn cell(&self, row: usize, col: usize, theme: &Theme) -> Line {
        let cell = JOBS[row][col];
        let role = match cell {
            "passed" => Role::Success,
            "failed" => Role::Error,
            "running" => Role::Info,
            _ => Role::Text,
        };
        Line::styled(cell, theme.style(role))
    }
}

impl TreeSource for Items {
    fn children(&self, node: Option<usize>) -> Vec<usize> {
        match node {
            Some(node) => FILES[node].1.to_vec(),
            None => ROOTS.to_vec(),
        }
    }

    fn is_branch(&self, node: usize) -> bool {
        !FILES[node].1.is_empty()
    }

    fn line(&self, node: usize, theme: &Theme) -> Line {
        let role = match TreeSource::is_branch(self, node) {
            true => Role::Accent,
            false => Role::Text,
        };
        Line::styled(FILES[node].0, theme.style(role))
    }

    fn version(&self) -> u64 {
        0
    }
}

// ========================================================================
// Menu Implementations
// ========================================================================

impl Control<Gallery> for Menu {
    type Widget = ContextMenu;

    fn create(&self, id: WidgetId) -> ContextMenu {
        let items = vec![
            MenuItem::new("Open").hint("RET"),
            MenuItem::new("Rename").hint("r"),
            MenuItem::new("Paste").enabled(false),
            MenuItem::new("Delete").hint("d"),
        ];
        ContextMenu::new(id, MENU_ANCHOR, items)
    }

    fn handle(
        &self,
        widget: &mut ContextMenu,
        input: &Input,
        cx: &mut EventCx<'_>,
        calls: &mut Calls<Gallery>,
    ) -> bool {
        match widget.handle(input, cx) {
            MenuResponse::Ignored => return false,
            MenuResponse::Chosen(_) | MenuResponse::Dismissed => {
                calls.push(|app: &mut Gallery| app.menu = false);
            }
            _ => {}
        }
        true
    }

    fn draw(&self, widget: &mut ContextMenu, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        widget.draw(frame, area, theme);
    }

    /// It is drawn over the page, so it takes no row of it.
    fn measure(&self, _widget: &ContextMenu, _width: u16, _theme: &Theme) -> usize {
        0
    }
}

// ========================================================================
// Turning Implementations
// ========================================================================

impl Control<Gallery> for Turning {
    type Widget = Spinner;

    fn create(&self, id: WidgetId) -> Spinner {
        Spinner::new(id)
    }

    fn handle(
        &self,
        _widget: &mut Spinner,
        _input: &Input,
        _cx: &mut EventCx<'_>,
        _calls: &mut Calls<Gallery>,
    ) -> bool {
        false
    }

    fn draw(&self, widget: &mut Spinner, frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
        widget.draw(frame, area, theme);
    }

    fn measure(&self, widget: &Spinner, width: u16, theme: &Theme) -> usize {
        widget.measure(width, theme)
    }

    fn natural_width(&self, _widget: &Spinner, _theme: &Theme) -> Option<u16> {
        Some(2)
    }

    fn about_to_wait(&self, widget: &mut Spinner, cx: &mut EventCx<'_>) -> Option<Instant> {
        widget.about_to_wait(cx)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Value `index` of the sparkline: two waves laid over each other.
fn sample(index: usize) -> f64 {
    let at = index as f64;
    52.0 + (at / 9.0).sin() * 30.0 + (at / 2.3).sin() * 13.0
}

/// A ball lit from the upper left, clear around it.
fn sphere() -> Image {
    let radius = f64::from(SIDE) / 2.0;
    let mut pixels = Vec::new();
    for y in 0..SIDE {
        for x in 0..SIDE {
            let across = (f64::from(x) + 0.5) / radius - 1.0;
            let down = (f64::from(y) + 0.5) / radius - 1.0;
            let toward = 1.0 - across * across - down * down;
            let light = (toward.max(0.0).sqrt() - 0.6 * across - 0.6 * down) / 1.36;
            let shade = |full: f64| (full * light.clamp(0.12, 1.0)) as u8;
            let opacity = if toward > 0.0 { u8::MAX } else { 0 };
            pixels.extend([shade(255.0), shade(121.0), shade(198.0), opacity]);
        }
    }
    Image::from_rgba(SIDE, SIDE, pixels).expect("four bytes for each pixel")
}

/// The picture of page `index`, as an SVG.
fn draw_page(index: usize) -> String {
    let mut window = TreeWindow::new(Gallery::new(index), PICTURE);
    for key in PAGES[index].keys {
        window.key(key);
    }
    let style = window.app().theme().style(Role::Text);
    let exact = |color| match color {
        Some(Color::Rgb(rgb)) => rgb,
        _ => Rgb::default(),
    };
    render_svg(window.window().frame(), exact(style.fg), exact(style.bg))
}

/// Writes the picture of every page into `folder`.
fn write_pictures(folder: &Path) -> Result<(), Box<dyn Error>> {
    fs::create_dir_all(folder)?;
    for (index, page) in PAGES.iter().enumerate() {
        fs::write(folder.join(page.file), draw_page(index))?;
    }
    Ok(())
}

/// Writes the pictures into the folder given, or runs until told to quit.
fn main() -> Result<(), Box<dyn Error>> {
    match env::args_os().nth(1) {
        Some(folder) => write_pictures(Path::new(&folder))?,
        None => {
            run_app(RunOptions::default(), |_waker| Gallery::new(0))?;
        }
    }
    Ok(())
}
