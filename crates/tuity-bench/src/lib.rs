//! Transcript replay benchmark: a deterministic generated transcript drawn
//! frame by frame by several render paths, so their frame costs can be compared
//! as the transcript grows.
//!
//! - [`RebuildBaseline`] does what an app that caches nothing does per
//!   frame: it rebuilds every item's lines, wraps every line at the current
//!   width with tuity's own wrapping, draws the visible rows, and repaints
//!   every cell of the screen.
//! - [`RatatuiPath`] draws a ratatui `Paragraph` per item, measuring either
//!   every item or only those from the bottom up to the top of the view.
//! - [`TuityPath`] lends the items to a `Transcript` widget, which caches
//!   each item's wrapped layout by id and version, builds only the items in
//!   view, and draws into a `Screen` that writes only the changed cells.

mod baseline;
mod ratatui_path;
mod tuity_path;

pub use baseline::RebuildBaseline;
pub use ratatui_path::{Measured, RatatuiPath};
use tuity::geometry::Size;
pub use tuity_path::TuityPath;

// ========================================================================
// Constants
// ========================================================================

/// Words prose is made of, a few of them wide.
const WORDS: [&str; 24] = [
    "the",
    "transcript",
    "renders",
    "every",
    "frame",
    "while",
    "streaming",
    "tokens",
    "from",
    "model",
    "into",
    "a",
    "terminal",
    "buffer",
    "with",
    "wrapped",
    "rows",
    "and",
    "styles",
    "漢字",
    "テスト",
    "表示",
    "🙂",
    "résumé",
];

/// Lines of code a fence is made of.
const CODE: [&str; 6] = [
    "fn main() {",
    "    let rows = layout.row_count();",
    "    for row in 0..rows {",
    "        draw(row);",
    "    }",
    "}",
];

/// The number of item kinds the generator rotates through.
const ITEM_KINDS: u64 = 4;

/// The seed every scenario's fixture is generated from.
pub const SEED: u64 = 0x5EED;

/// The tokens a stream appends to the last item before it starts over, so
/// the streamed reply stays the size of a real one however long a run is.
const MAX_STREAM_TOKENS: usize = 200;

/// The token a streaming append adds to the last item.
pub const TOKEN: &str = " token";

// ========================================================================
// Data Structures
// ========================================================================

/// A generated transcript and each item's content version.
#[derive(Clone, Debug)]
pub struct Fixture {
    /// The items, oldest first.
    pub items: Vec<Item>,
    /// The tokens appended to the last item since it last started over.
    streamed: usize,
    /// Each item's content version, bumped whenever it changes.
    pub versions: Vec<u64>,
}

/// One transcript item.
#[derive(Clone, Debug)]
pub enum Item {
    /// A markdown reply, with code fences.
    Assistant(String),
    /// A unified diff.
    Diff(String),
    /// A tool's output, wide characters included.
    ToolOutput(String),
    /// A user turn.
    User(String),
}

/// A small deterministic generator (xorshift64).
struct Rng(u64);

/// What kind of row a line of an item is, which decides its style.
#[derive(Clone, Copy)]
pub(crate) enum RowKind {
    /// An added line of a diff.
    Added,
    /// A line of a code fence.
    Code,
    /// Tool output, drawn dim.
    Dim,
    /// Prose or plain output.
    Plain,
    /// A user turn.
    Prompt,
    /// A removed line of a diff.
    Removed,
}

// ========================================================================
// Traits
// ========================================================================

/// One way of drawing a frame of the transcript.
pub trait RenderPath {
    /// Draws the frame of `fixture` at `size`, scrolled `scroll` rows up
    /// from the bottom.
    fn frame(&mut self, fixture: &Fixture, size: Size, scroll: usize);
}

// ========================================================================
// Fixture Implementations
// ========================================================================

impl Fixture {
    /// Appends `token` to the last item, as a streamed reply grows; after
    /// `MAX_STREAM_TOKENS` tokens the item drops its streamed text and starts over.
    pub fn append_token(&mut self, token: &str) {
        let Some(last) = self.items.last_mut() else {
            return;
        };
        let restart = self.streamed == MAX_STREAM_TOKENS;
        let streamed_bytes = self.streamed * token.len();
        self.streamed = if restart { 0 } else { self.streamed + 1 };
        match last {
            Item::Assistant(text)
            | Item::Diff(text)
            | Item::ToolOutput(text)
            | Item::User(text) => match restart {
                true => text.truncate(text.len() - streamed_bytes),
                false => text.push_str(token),
            },
        }
        if let Some(version) = self.versions.last_mut() {
            *version += 1;
        }
    }
}

// ========================================================================
// Rng Implementations
// ========================================================================

impl Rng {
    /// The next number.
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// A number below `bound`.
    fn below(&mut self, bound: u64) -> usize {
        (self.next() % bound) as usize
    }

    /// A sentence of `least` words and up to `spread` more.
    fn sentence(&mut self, least: usize, spread: u64) -> String {
        let words = least + self.below(spread);
        let picked: Vec<&str> = (0..words)
            .map(|_| WORDS[self.below(WORDS.len() as u64)])
            .collect();
        picked.join(" ")
    }
}

// ========================================================================
// Functions
// ========================================================================

/// A transcript of `items` items generated from `seed`; the same arguments
/// always give the same transcript.
pub fn generate(seed: u64, items: usize) -> Fixture {
    let mut rng = Rng(seed.max(1));
    let items: Vec<Item> = (0..items as u64)
        .map(|index| generate_item(&mut rng, index))
        .collect();
    let versions = vec![0; items.len()];
    Fixture {
        items,
        streamed: 0,
        versions,
    }
}

/// Item `index` of a transcript, its kind rotating through the four.
fn generate_item(rng: &mut Rng, index: u64) -> Item {
    match index % ITEM_KINDS {
        0 => Item::User(rng.sentence(6, 10)),
        1 => {
            let mut text = String::new();
            for _ in 0..1 + rng.below(3) {
                text.push_str(&rng.sentence(20, 40));
                text.push_str("\n\n");
            }
            text.push_str("```rust\n");
            text.push_str(&CODE.join("\n"));
            text.push_str("\n```\n");
            text.push_str(&rng.sentence(10, 20));
            Item::Assistant(text)
        }
        2 => {
            let lines: Vec<String> = (0..3 + rng.below(6))
                .map(|line| {
                    let sign = ["+", "-", " "][line % 3];
                    format!("{sign}{}", rng.sentence(4, 6))
                })
                .collect();
            Item::Diff(format!("@@ -1,4 +1,4 @@\n{}", lines.join("\n")))
        }
        _ => {
            let lines: Vec<String> = (0..2 + rng.below(8)).map(|_| rng.sentence(3, 8)).collect();
            Item::ToolOutput(lines.join("\n"))
        }
    }
}

/// The rows of `item`, each with the kind that styles it.
pub(crate) fn item_rows(item: &Item) -> impl Iterator<Item = (RowKind, &str)> {
    let (text, base) = match item {
        Item::Assistant(text) => (text, RowKind::Plain),
        Item::Diff(text) => (text, RowKind::Plain),
        Item::ToolOutput(text) => (text, RowKind::Dim),
        Item::User(text) => (text, RowKind::Prompt),
    };
    let is_diff = matches!(item, Item::Diff(_));
    let mut in_fence = false;
    text.split('\n').map(move |line| {
        if line.starts_with("```") {
            in_fence = !in_fence;
            return (RowKind::Code, line);
        }
        let kind = match (in_fence, is_diff, line.chars().next()) {
            (true, _, _) => RowKind::Code,
            (false, true, Some('+')) => RowKind::Added,
            (false, true, Some('-')) => RowKind::Removed,
            _ => base,
        };
        (kind, line)
    })
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use tuity::backend::Surface;

    use super::*;

    const SIZE: Size = Size::new(60, 20);

    #[test]
    fn test_a_stream_starts_over_after_its_token_limit() {
        let mut fixture = generate(SEED, 4);
        let original = format!("{:?}", fixture.items);
        for _ in 0..=MAX_STREAM_TOKENS {
            fixture.append_token(TOKEN);
        }
        assert_eq!(format!("{:?}", fixture.items), original);
        assert_eq!(
            fixture.versions[3],
            MAX_STREAM_TOKENS as u64 + 1,
            "each change bumps"
        );
    }

    #[test]
    fn test_generation_is_deterministic() {
        let a = generate(SEED, 50);
        let b = generate(SEED, 50);
        assert_eq!(format!("{:?}", a.items), format!("{:?}", b.items));
        assert!(format!("{:?}", a.items).contains("```"));
    }

    #[test]
    fn test_both_paths_show_the_same_rows() {
        let fixture = generate(SEED, 40);
        for scroll in [0, 7, 25] {
            let mut baseline = RebuildBaseline::new(SIZE);
            baseline.frame(&fixture, SIZE, scroll);
            let mut tuity = TuityPath::new(SIZE);
            tuity.frame(&fixture, SIZE, scroll);
            let baseline_rows: Vec<String> = (0..SIZE.height)
                .map(|y| baseline.screen.last_frame().row_text(y))
                .collect();
            let tuity_rows: Vec<String> = (0..SIZE.height)
                .map(|y| tuity.screen.last_frame().row_text(y))
                .collect();
            let trim = |rows: &[String]| -> Vec<String> {
                rows.iter().map(|row| row.trim_end().to_owned()).collect()
            };
            assert_eq!(trim(&tuity_rows), trim(&baseline_rows), "scroll {scroll}");
        }
    }

    #[test]
    fn test_ratatui_shows_the_same_rows_however_much_it_measures() {
        let fixture = generate(SEED, 40);
        for scroll in [0, 7, 25] {
            let mut tuity = TuityPath::new(SIZE);
            tuity.frame(&fixture, SIZE, scroll);
            let expected: Vec<String> = (0..SIZE.height)
                .map(|y| {
                    let row = tuity.screen.last_frame().row_text(y);
                    row.trim_end().to_owned()
                })
                .collect();
            for measured in [Measured::All, Measured::InView] {
                let mut ratatui = RatatuiPath::new(SIZE, measured);
                let rows = ratatui.draw_rows(&fixture, SIZE, scroll);
                assert_eq!(rows, expected, "{measured:?}, scroll {scroll}");
            }
        }
    }

    #[test]
    fn test_a_frame_builds_only_the_tail_and_an_idle_frame_builds_nothing() {
        let fixture = generate(SEED, 100);
        let mut tuity = TuityPath::new(SIZE);
        tuity.frame(&fixture, SIZE, 0);
        let built = tuity.builds.get();
        assert!(built < 20, "only the tail is built, not {built} items");
        tuity.frame(&fixture, SIZE, 0);
        assert_eq!(tuity.builds.get(), built);
    }
}
