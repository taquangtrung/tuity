//! What fills a screen besides text. `tree` draws a frame of a tree of
//! 100,000 open items (`idle`), and one after an item closed or opened
//! (`toggle`). `picture` draws a frame with a picture of 256 or 2,048 pixels
//! a side, by each way of drawing it: `still`, or `moved` by a row since the
//! last. `theme` draws a screenful of text in a theme that leaves the
//! terminal's background and in one that paints its own.

use std::hint::black_box;
use std::time::Instant;

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use tuity::backend::{Graphics, GraphicsProtocol, Screen, Surface};
use tuity::geometry::{Rect, Size};
use tuity::image::Image;
use tuity::style::{ColorDepth, Theme};
use tuity::testing::TreeWindow;
use tuity::text::Line;
use tuity::ui::{FocusTree, Frame, Overlay, Widget, WidgetId};
use tuity::view::{App, Element, column, text};
use tuity::widgets::{Tree, TreeSource};

// ========================================================================
// Constants
// ========================================================================

/// The screen drawn on.
const SIZE: Size = Size::new(120, 40);

/// The cells the picture takes.
const PICTURE: Size = Size::new(76, 38);

/// The pixels each side of a cell.
const CELL: Size = Size::new(10, 20);

/// The pixels each side of the pictures.
const SIDES: [u32; 2] = [256, 2_048];

/// The outermost items of the tree, and those in each.
const FOLDERS: usize = 1_000;
const FILES: usize = 99;

/// The themes drawn in: one without a background, one with.
const THEMES: [&str; 2] = ["dark", "nord"];

// ========================================================================
// Data Structures
// ========================================================================

/// A tree of folders of files.
struct Files;

/// A screen of text in one theme.
struct Page {
    /// The theme.
    theme: Theme,
}

/// A screen and what drawing a frame on it needs.
struct Canvas {
    /// The focus tree.
    focus: FocusTree,
    /// The layer above the frame.
    overlay: Overlay,
    /// The screen.
    screen: Screen<Vec<u8>>,
}

// ========================================================================
// Canvas Implementations
// ========================================================================

impl Canvas {
    /// A canvas drawing pictures by `protocol`.
    fn new(protocol: GraphicsProtocol) -> Self {
        let screen = Screen::new(Vec::new(), SIZE, ColorDepth::TrueColor);
        Self {
            focus: FocusTree::new(),
            overlay: Overlay::new(),
            screen: screen.with_graphics(Graphics::new(protocol, CELL)),
        }
    }

    /// Draws one whole frame with `draw` and presents it.
    fn frame(&mut self, draw: impl FnOnce(&mut Frame<'_>)) {
        let buffer = self.screen.begin_frame(0);
        self.focus.begin_frame();
        let mut frame = Frame::new(buffer, &mut self.overlay, &mut self.focus, Instant::now());
        draw(&mut frame);
        frame.finish();
        self.focus.end_frame();
        self.screen.present().expect("an in-memory write");
        black_box(self.screen.writer_mut()).clear();
    }
}

// ========================================================================
// Files Implementations
// ========================================================================

impl TreeSource for Files {
    fn children(&self, node: Option<usize>) -> Vec<usize> {
        match node {
            Some(folder) => (0..FILES)
                .map(|file| FOLDERS + folder * FILES + file)
                .collect(),
            None => (0..FOLDERS).collect(),
        }
    }

    fn is_branch(&self, node: usize) -> bool {
        node < FOLDERS
    }

    fn line(&self, node: usize, _theme: &Theme) -> Line {
        Line::raw(format!("item {node}"))
    }

    fn version(&self) -> u64 {
        0
    }
}

// ========================================================================
// Page Implementations
// ========================================================================

impl App for Page {
    fn view(&self) -> Element<'_, Self> {
        let line = "The quick brown fox jumps over the lazy dog. ".repeat(3);
        column((0..SIZE.height).map(|_| text(Line::raw(line.clone()))))
    }

    fn theme(&self) -> Theme {
        self.theme.clone()
    }
}

// ========================================================================
// Functions
// ========================================================================

fn tree(criterion: &mut Criterion) {
    let mut group = criterion.benchmark_group("tree");
    let theme = Theme::dark();
    let mut canvas = Canvas::new(GraphicsProtocol::HalfBlocks);
    let mut tree = Tree::new(WidgetId::new("tree"));
    for folder in 0..FOLDERS {
        tree.set_open(folder, true);
    }
    let mut draw = |tree: &mut Tree| {
        canvas.frame(|frame| {
            let area = frame.area();
            tree.lend(&Files).draw(frame, area, &theme);
        });
    };
    group.bench_function("idle", |bench| bench.iter(|| draw(&mut tree)));
    group.bench_function("toggle", |bench| {
        bench.iter(|| {
            let open = !tree.is_open(0);
            tree.set_open(0, open);
            draw(&mut tree);
        });
    });
    group.finish();
}

fn picture(criterion: &mut Criterion) {
    let mut group = criterion.benchmark_group("picture");
    group.sample_size(20);
    for side in SIDES {
        let bytes = (0..side * side).flat_map(|n| (n | 0xff00_0000).to_le_bytes());
        let image = Image::from_rgba(side, side, bytes.collect()).expect("a square");
        for (name, protocol) in [
            ("cells", GraphicsProtocol::HalfBlocks),
            ("kitty", GraphicsProtocol::Kitty),
            ("sixel", GraphicsProtocol::Sixel),
        ] {
            let mut canvas = Canvas::new(protocol);
            for moves in [false, true] {
                let way = if moves { "moved" } else { "still" };
                let mut y = 0;
                let id = BenchmarkId::new(format!("{name}/{way}"), side);
                group.bench_function(id, |bench| {
                    bench.iter(|| {
                        y = u16::from(moves && y == 0);
                        let area = Rect::new(0, y, PICTURE.width, PICTURE.height);
                        canvas.frame(|frame| frame.draw_image(area, &image));
                    });
                });
            }
        }
    }
    group.finish();
}

fn theme(criterion: &mut Criterion) {
    let mut group = criterion.benchmark_group("theme");
    for name in THEMES {
        let theme = Theme::named(name).expect("a built-in theme");
        let mut window = TreeWindow::new(Page { theme }, SIZE);
        group.bench_function(name, |bench| {
            bench.iter(|| {
                window.deliver(|_| {});
            });
        });
    }
    group.finish();
}

criterion_group!(benches, tree, picture, theme);
criterion_main!(benches);
