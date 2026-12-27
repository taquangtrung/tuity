//! The view tier's cost per frame on a 9-field form: rebuilding the tree
//! from the app's state and syncing it into the store, measuring it as an
//! inline viewport does, a key routed to the focused field, and a whole
//! frame drawn into a damage-tracked screen.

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
use tuity::view::controls::{button, checkbox, select, text_field};
use tuity::view::layout::Extent;
use tuity::view::{App, Element, Store, ViewApp, column, row, text};

// ========================================================================
// Constants
// ========================================================================

/// The screen the form is drawn on.
const SIZE: Size = Size::new(120, 40);

/// The text fields, by label.
const FIELDS: [&str; 7] = [
    "Name", "Email", "Phone", "Street", "City", "Postcode", "Country",
];

/// The plans the select offers.
const PLANS: [(u8, &str); 3] = [(0, "Free"), (1, "Team"), (2, "Enterprise")];

/// The columns of a field's label.
const LABEL_WIDTH: u16 = 10;

// ========================================================================
// Data Structures
// ========================================================================

/// A form of seven text fields, a select, and a checkbox: nine fields.
struct Form {
    newsletter: bool,
    plan: u8,
    values: Vec<String>,
}

// ========================================================================
// Form Implementations
// ========================================================================

impl App for Form {
    fn view(&self) -> Element<'_, Self> {
        let fields = FIELDS.iter().enumerate().map(|(index, label)| {
            row([
                text(Line::raw(*label)).width(Extent::Cells(LABEL_WIDTH)),
                text_field(&self.values[index])
                    .on_change(move |form: &mut Self, value| form.values[index] = value)
                    .into(),
            ])
        });
        let rest = [
            select(&PLANS, &self.plan)
                .on_change(|form: &mut Self, plan| form.plan = plan)
                .into(),
            checkbox("Newsletter", self.newsletter)
                .on_change(|form: &mut Self, on| form.newsletter = on)
                .into(),
            row([
                button("Save").on_press(|_: &mut Self| {}).into(),
                button("Cancel").into(),
            ])
            .gap(2),
        ];
        column(fields.chain(rest)).gap(1)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// A form with every text field filled.
fn filled_form() -> Form {
    Form {
        newsletter: false,
        plan: 1,
        values: FIELDS
            .iter()
            .map(|label| format!("{label} value"))
            .collect(),
    }
}

fn view_form(criterion: &mut Criterion) {
    let mut group = criterion.benchmark_group("view_form");
    let form = filled_form();
    let theme = Theme::dark();

    let mut store = Store::new();
    store.sync(&form.view());
    group.bench_function("rebuild", |bench| {
        bench.iter(|| store.sync(black_box(&form.view())));
    });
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
    group.bench_function("frame", |bench| {
        bench.iter(|| {
            let buffer = screen.begin_frame(0);
            focus.begin_frame();
            let mut frame = Frame::new(buffer, &mut overlay, &mut focus, Instant::now());
            app.draw(&mut frame, &theme);
            frame.finish();
            focus.end_frame();
            screen.present().expect("an in-memory write");
            screen.writer_mut().clear();
        });
    });

    let first = focus.tab_stops()[0];
    focus.focus(first);
    let home = Input::Key(Key {
        code: KeyCode::Home,
        mods: Mods::NONE,
    });
    group.bench_function("key", |bench| {
        bench.iter(|| {
            let mut state = EventState::new(Instant::now(), SIZE);
            let mut cx = EventCx::new(&mut state, &mut focus);
            app.handle(black_box(&home), &mut cx);
        });
    });
    group.finish();
}

criterion_group!(benches, view_form);
criterion_main!(benches);
