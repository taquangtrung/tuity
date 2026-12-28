//! The replay scenarios, each at 100, 1,000, and 10,000 items, for every
//! render path:
//!
//! - `idle_frame`: nothing changed since the last frame.
//! - `stream_append`: one token appended to the last item.
//! - `scroll_back`: the viewport moved by one page, back and forth.
//! - `resize`: the width changed by one column, back and forth.

use std::hint::black_box;

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use tuity::geometry::Size;
use tuity_bench::{
    Fixture, Measured, RatatuiPath, RebuildBaseline, RenderPath, SEED, TOKEN, TuityPath, generate,
};

// ========================================================================
// Constants
// ========================================================================

/// The transcript lengths each scenario runs at.
const ITEM_COUNTS: [usize; 3] = [100, 1_000, 10_000];

/// The terminal size the frames are drawn at.
const SIZE: Size = Size::new(120, 40);

/// The terminal size one column narrower, for `resize`.
const NARROWER: Size = Size::new(SIZE.width - 1, SIZE.height);

// ========================================================================
// Data Structures
// ========================================================================

/// What changes between two frames of a scenario.
#[derive(Clone, Copy)]
enum Scenario {
    /// Nothing.
    IdleFrame,
    /// The width, by one column.
    Resize,
    /// The scroll, by one page.
    ScrollBack,
    /// The last item, by one token.
    StreamAppend,
}

// ========================================================================
// Scenario Implementations
// ========================================================================

impl Scenario {
    /// Every scenario.
    const ALL: [Self; 4] = [
        Self::IdleFrame,
        Self::StreamAppend,
        Self::ScrollBack,
        Self::Resize,
    ];

    /// The scenario's name in the report.
    fn name(self) -> &'static str {
        match self {
            Self::IdleFrame => "idle_frame",
            Self::Resize => "resize",
            Self::ScrollBack => "scroll_back",
            Self::StreamAppend => "stream_append",
        }
    }

    /// Draws frame number `frame` of the scenario with `path`.
    fn step(self, path: &mut impl RenderPath, fixture: &mut Fixture, frame: usize) {
        let odd = frame % 2 == 1;
        match self {
            Self::IdleFrame => path.frame(fixture, SIZE, 0),
            Self::Resize => path.frame(fixture, if odd { NARROWER } else { SIZE }, 0),
            Self::ScrollBack => {
                let scroll = if odd { usize::from(SIZE.height) } else { 0 };
                path.frame(fixture, SIZE, scroll);
            }
            Self::StreamAppend => {
                fixture.append_token(TOKEN);
                path.frame(fixture, SIZE, 0);
            }
        }
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Runs `scenario` with the path `make` builds, after one warm-up frame.
fn run_path<P: RenderPath>(
    criterion: &mut Criterion,
    scenario: Scenario,
    path_name: &str,
    make: impl Fn() -> P,
) {
    let mut group = criterion.benchmark_group(scenario.name());
    for items in ITEM_COUNTS {
        let mut fixture = generate(SEED, items);
        let mut path = make();
        path.frame(&fixture, SIZE, 0);
        let mut frame = 0;
        group.bench_with_input(BenchmarkId::new(path_name, items), &items, |bench, _| {
            bench.iter(|| {
                frame += 1;
                scenario.step(&mut path, &mut fixture, frame);
                black_box(&path);
            });
        });
    }
    group.finish();
}

/// Every scenario for every path.
fn replay(criterion: &mut Criterion) {
    for scenario in Scenario::ALL {
        run_path(criterion, scenario, "rebuild", || {
            RebuildBaseline::new(SIZE)
        });
        run_path(criterion, scenario, "ratatui_all", || {
            RatatuiPath::new(SIZE, Measured::All)
        });
        run_path(criterion, scenario, "ratatui_in_view", || {
            RatatuiPath::new(SIZE, Measured::InView)
        });
        run_path(criterion, scenario, "tuity", || TuityPath::new(SIZE));
    }
}

criterion_group!(benches, replay);
criterion_main!(benches);
