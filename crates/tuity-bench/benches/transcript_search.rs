//! One search of a transcript of 100, 1,000, and 10,000 replies for a text
//! none of them holds, the worst case: every block is read. `cold` runs
//! after one frame, with only the blocks in view built; `warm` after every
//! block was in view once, so each is read from the cache; `typed` after a
//! search for the text without its last letter found nothing either.

use std::hint::black_box;

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use tuity::geometry::Size;
use tuity::style::Theme;
use tuity::ui::WidgetId;
use tuity::widgets::{MarkdownLog, Transcript};

// ========================================================================
// Constants
// ========================================================================

/// The transcript lengths searched.
const REPLIES: [usize; 3] = [100, 1_000, 10_000];

/// The terminal size the transcript is laid out for.
const SIZE: Size = Size::new(120, 40);

/// The searches timed at each length: few, since the longest is slow.
const SAMPLES: usize = 10;

/// A text no reply holds, though its first letters are common.
const MISSING: &str = "the readiness";

/// The missing text before its last letter is typed.
const MISSING_START: &str = "the readines";

/// The start of another text, to end the search with.
const OTHER: &str = "z";

/// One reply: prose with inline markup, a list, and a code block.
const REPLY: &str = "The parser reads **each token** as it arrives and keeps `state` between \
calls.\n\n- read the input\n- update the state\n\n```rust\nfn main() {}\n```\n";

// ========================================================================
// Functions
// ========================================================================

/// Searches logs of each length, built in part and in full.
fn transcript_search(criterion: &mut Criterion) {
    let theme = Theme::dark();
    let mut group = criterion.benchmark_group("transcript_search");
    group.sample_size(SAMPLES);
    for replies in REPLIES {
        let mut log = MarkdownLog::new();
        for _ in 0..replies {
            log.push_reply();
            log.append(REPLY);
        }
        for (name, rows) in [("cold", 0), ("warm", usize::MAX)] {
            let mut transcript = Transcript::new(WidgetId::new("search"));
            transcript.scroll_from_bottom(&log, rows, SIZE, &theme);
            group.bench_with_input(BenchmarkId::new(name, replies), &log, |bench, log| {
                bench.iter(|| {
                    transcript.set_query(OTHER);
                    transcript.set_query(MISSING);
                    let found = transcript.find_next(log);
                    assert!(black_box(found).is_none());
                });
            });
        }
        let mut transcript = Transcript::new(WidgetId::new("search"));
        transcript.scroll_from_bottom(&log, 0, SIZE, &theme);
        transcript.set_query(MISSING_START);
        transcript.find_next(&log);
        group.bench_with_input(BenchmarkId::new("typed", replies), &log, |bench, log| {
            bench.iter(|| {
                transcript.set_query(MISSING);
                let found = transcript.find_next(log);
                assert!(black_box(found).is_none());
            });
        });
    }
    group.finish();
}

criterion_group!(benches, transcript_search);
criterion_main!(benches);
