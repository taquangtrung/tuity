//! The cost of one streamed token on a Markdown reply of 2, 8, and 32 KiB,
//! rendered at the transcript's width and wrapped as the transcript lays
//! it out. `whole` shows the reply as one transcript block, so each token
//! renders and wraps all of it; `blocks` splits it with `MarkdownBlocks`,
//! so each token renders and wraps only the blocks that may have changed.
//! `code_block` times one token on a reply that is a single fenced Rust
//! block, the worst case for a split reply: `plain` as code, `highlighted`
//! through a `SyntaxHighlighter`, the reply growing and shrinking by a token
//! each time so its last line is tokenized again, and `highlighter_new` the
//! one-time cost of reading every grammar.
//! `log_lookup` asks a `MarkdownLog` of 100 and 10,000 replies for the id
//! and version of a screen of blocks at its end, as each frame does.

use std::hint::black_box;

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use tuity::style::Theme;
use tuity::text::{
    MarkdownBlocks, SyntaxHighlighter, TextLayout, WrapMode, render_markdown,
    render_markdown_highlighted, wrap,
};
use tuity::widgets::{MarkdownLog, TranscriptSource};

// ========================================================================
// Constants
// ========================================================================

/// The width the reply is rendered at.
const WIDTH: u16 = 120;

/// The reply sizes, in bytes.
const REPLY_BYTES: [usize; 3] = [2 * 1024, 8 * 1024, 32 * 1024];

/// The bytes of the token the reply grows by.
const TOKEN_BYTES: usize = 4;

/// The blocks at the end of the reply a token may change.
const CHANGED_BLOCKS: usize = 2;

/// The reply counts of the logs looked up in.
const LOG_REPLIES: [usize; 2] = [100, 10_000];

/// The blocks a screen shows, each looked up once per frame.
const SCREEN_BLOCKS: usize = 40;

/// One function of a streamed Rust code block.
const RUST_FUNCTION: &str = "/// Counts the lines of `source`.\nfn render(source: &str) -> usize {\n    \
let lines = source.lines().filter(|line| !line.is_empty());\n    lines.count() + 42\n}\n\n";

/// One section of a reply as a model writes it: a heading, prose with
/// inline markup, a list, a quote, and a code block.
const SECTION: &str = "## Step\n\nThe parser reads **each token** as it arrives and keeps `state` \
between calls, so a [partial reply](https://a.example) renders as far as it goes.\n\n\
- read the input\n- update the state, then wrap the rows under their marker\n  - nested detail\n\n\
> A quoted note that runs long enough to wrap inside its bar at the width.\n\n\
```rust\nfn render(source: &str) -> usize {\n    source.lines().count()\n}\n```\n\n";

// ========================================================================
// Functions
// ========================================================================

/// A reply of `bytes` bytes, cut mid-section as a stream would be.
fn reply(bytes: usize) -> String {
    let mut text = SECTION.repeat(bytes / SECTION.len() + 1);
    text.truncate(bytes);
    text
}

/// Renders and wraps `source` as one transcript block would.
fn layout(source: &str, theme: &Theme) -> TextLayout {
    wrap(
        &render_markdown(source, WIDTH, theme),
        WIDTH,
        WrapMode::Word,
    )
}

/// A reply of `bytes` bytes that is one fenced Rust block still streaming.
fn code_reply(bytes: usize) -> String {
    let mut text = format!(
        "```rust\n{}",
        RUST_FUNCTION.repeat(bytes / RUST_FUNCTION.len() + 1)
    );
    text.truncate(bytes);
    text
}

fn markdown_stream(criterion: &mut Criterion) {
    let mut group = criterion.benchmark_group("markdown_stream");
    let theme = Theme::dark();
    for bytes in REPLY_BYTES {
        let source = reply(bytes);
        group.bench_with_input(
            BenchmarkId::new("whole", bytes),
            &source,
            |bench, source| {
                bench.iter(|| black_box(layout(source, &theme)));
            },
        );

        let mut before = MarkdownBlocks::new();
        before.update(&source[..bytes - TOKEN_BYTES]);
        group.bench_with_input(
            BenchmarkId::new("blocks", bytes),
            &source,
            |bench, source| {
                bench.iter(|| {
                    let mut blocks = before.clone();
                    blocks.update(source);
                    let changed = blocks.len().saturating_sub(CHANGED_BLOCKS)..blocks.len();
                    let layouts: Vec<TextLayout> = changed
                        .map(|index| layout(&source[blocks.range(index)], &theme))
                        .collect();
                    black_box(layouts)
                });
            },
        );
    }
    group.finish();
}

fn code_block(criterion: &mut Criterion) {
    let mut group = criterion.benchmark_group("code_block");
    let theme = Theme::dark();
    group.sample_size(10);
    group.bench_function("highlighter_new", |bench| {
        bench.iter(SyntaxHighlighter::new)
    });
    group.sample_size(100);
    let highlighter = SyntaxHighlighter::new();
    for bytes in REPLY_BYTES {
        let source = code_reply(bytes);
        group.bench_with_input(
            BenchmarkId::new("plain", bytes),
            &source,
            |bench, source| {
                bench.iter(|| black_box(layout(source, &theme)));
            },
        );
        group.bench_with_input(
            BenchmarkId::new("highlighted", bytes),
            &source,
            |bench, source| {
                let shorter = &source[..bytes - TOKEN_BYTES];
                let mut grown = false;
                bench.iter(|| {
                    grown = !grown;
                    let current = if grown { source.as_str() } else { shorter };
                    let text = render_markdown_highlighted(current, WIDTH, &theme, &highlighter);
                    black_box(wrap(&text, WIDTH, WrapMode::Word))
                });
            },
        );
    }
    group.finish();
}

fn log_lookup(criterion: &mut Criterion) {
    let mut group = criterion.benchmark_group("log_lookup");
    for replies in LOG_REPLIES {
        let mut log = MarkdownLog::new();
        for _ in 0..replies {
            log.push_reply();
            log.append(SECTION);
        }
        let screen = log.len() - SCREEN_BLOCKS..log.len();
        group.bench_with_input(BenchmarkId::from_parameter(replies), &log, |bench, log| {
            bench.iter(|| {
                for index in screen.clone() {
                    black_box((log.id(index), log.version(index)));
                }
            });
        });
    }
    group.finish();
}

criterion_group!(benches, markdown_stream, code_block, log_lookup);
criterion_main!(benches);
