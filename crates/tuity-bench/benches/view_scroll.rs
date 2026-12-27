//! The view tier's cost on a tall form inside a `scroll` container: 200
//! labelled text fields, far more than fit on screen. It times rebuilding
//! and laying out the tree and a whole frame, with the view scrolled to
//! the top and to the last field.

use std::hint::black_box;
use std::time::Instant;

use criterion::{Criterion, criterion_group, criterion_main};
use tuity::backend::{Screen, Surface};
use tuity::geometry::Size;
use tuity::input::Input;
use tuity::key::{Key, KeyCode, Mods};
use tuity::style::{ColorDepth, Theme};
use tuity::text::Line;
use tuity::ui::{Application, EventCx, EventState, FocusTree, Frame, Overlay};
use tuity::view::controls::text_field;
use tuity::view::layout::Extent;
use tuity::view::{App, Element, Store, ViewApp, column, row, scroll, text};

// ========================================================================
// Constants
// ========================================================================

/// The screen the form is drawn on.
const SIZE: Size = Size::new(120, 40);

/// The text fields in the form.
const FIELDS: usize = 200;

/// The columns of a field's label.
const LABEL_WIDTH: u16 = 12;

// ========================================================================
// Data Structures
// ========================================================================

/// A title over a scrolled column of labelled text fields.
struct TallForm {
    values: Vec<String>,
}

// ========================================================================
// TallForm Implementations
// ========================================================================

impl App for TallForm {
    fn view(&self) -> Element<'_, Self> {
        let fields = self.values.iter().enumerate().map(|(index, value)| {
            row([
                text(Line::raw(format!("Field {index}"))).width(Extent::Cells(LABEL_WIDTH)),
                text_field(value)
                    .on_change(move |form: &mut Self, value| form.values[index] = value)
                    .into(),
            ])
        });
        column([
            text(Line::raw("A tall form")),
            scroll(column(fields)).height(Extent::Flex(1)),
        ])
    }
}

// ========================================================================
// Functions
// ========================================================================

/// A form with every field filled.
fn filled_form() -> TallForm {
    TallForm {
        values: (0..FIELDS).map(|index| format!("value {index}")).collect(),
    }
}

/// Draws `app` as one whole frame into `screen` and presents it.
fn draw_frame(
    app: &mut ViewApp<TallForm>,
    screen: &mut Screen<Vec<u8>>,
    focus: &mut FocusTree,
    overlay: &mut Overlay,
    theme: &Theme,
) {
    let buffer = screen.begin_frame(0);
    focus.begin_frame();
    let mut frame = Frame::new(buffer, overlay, focus, Instant::now());
    app.draw(&mut frame, theme);
    frame.finish();
    focus.end_frame();
    screen.present().expect("an in-memory write");
    screen.writer_mut().clear();
}

fn view_scroll(criterion: &mut Criterion) {
    let mut group = criterion.benchmark_group("view_scroll");
    let form = filled_form();
    let theme = Theme::dark();

    let mut store = Store::new();
    store.sync(&form.view());
    group.bench_function("rebuild_and_measure", |bench| {
        bench.iter(|| {
            let root = form.view();
            store.sync(&root);
            black_box(store.rows(&root, SIZE.width, &theme))
        });
    });

    let mut app = ViewApp::new(filled_form());
    let mut screen = Screen::new(Vec::new(), SIZE, ColorDepth::TrueColor);
    let mut focus = FocusTree::new();
    let mut overlay = Overlay::new();
    draw_frame(&mut app, &mut screen, &mut focus, &mut overlay, &theme);
    group.bench_function("frame/top", |bench| {
        bench.iter(|| draw_frame(&mut app, &mut screen, &mut focus, &mut overlay, &theme));
    });

    let last = *focus.tab_stops().last().expect("the form has fields");
    focus.focus(last);
    let ctrl_end = Input::Key(Key::new(KeyCode::End, Mods::CTRL));
    let mut state = EventState::new(Instant::now(), SIZE);
    app.handle(&ctrl_end, &mut EventCx::new(&mut state, &mut focus));
    draw_frame(&mut app, &mut screen, &mut focus, &mut overlay, &theme);
    group.bench_function("frame/end", |bench| {
        bench.iter(|| draw_frame(&mut app, &mut screen, &mut focus, &mut overlay, &theme));
    });
    group.finish();
}

criterion_group!(benches, view_scroll);
criterion_main!(benches);
