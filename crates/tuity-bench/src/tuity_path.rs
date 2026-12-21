//! The tuity render path: the fixture lent to a [`Transcript`] widget each
//! frame, drawn into a damage-tracked screen.

use std::cell::Cell;
use std::time::Instant;

use tuity::backend::{Screen, Surface};
use tuity::geometry::Size;
use tuity::style::{Attributes, Color, ColorDepth, Style, Theme};
use tuity::text::{BlockId, Line, Span, Text, Version};
use tuity::ui::{FocusTree, Frame, Overlay, Widget, WidgetId};
use tuity::widgets::{Transcript, TranscriptSource};

use super::{Fixture, Item, RenderPath, RowKind, item_rows};

// ========================================================================
// Data Structures
// ========================================================================

/// The tuity path: a transcript widget and a damage-tracked screen.
#[derive(Debug)]
pub struct TuityPath {
    /// The blocks built so far.
    pub(crate) builds: Cell<usize>,
    /// The focus tree frames register with.
    focus: FocusTree,
    /// The overlay frames composite.
    overlay: Overlay,
    /// The screen drawn into.
    pub(crate) screen: Screen<Vec<u8>>,
    /// The theme drawn with.
    theme: Theme,
    /// The transcript widget.
    transcript: Transcript,
}

/// The fixture as a transcript source, counting builds.
struct Blocks<'a> {
    /// The build counter.
    builds: &'a Cell<usize>,
    /// The items.
    fixture: &'a Fixture,
}

// ========================================================================
// Blocks Implementations
// ========================================================================

impl TranscriptSource for Blocks<'_> {
    fn len(&self) -> usize {
        self.fixture.items.len()
    }

    fn id(&self, index: usize) -> BlockId {
        BlockId(index as u64)
    }

    fn version(&self, index: usize) -> Version {
        Version(self.fixture.versions[index])
    }

    fn build(&self, index: usize, _width: u16, _theme: &Theme) -> Text {
        self.builds.set(self.builds.get() + 1);
        item_text(&self.fixture.items[index])
    }
}

// ========================================================================
// TuityPath Implementations
// ========================================================================

impl TuityPath {
    /// A tuity path drawing into an in-memory screen of `size`.
    pub fn new(size: Size) -> Self {
        Self {
            builds: Cell::new(0),
            focus: FocusTree::new(),
            overlay: Overlay::new(),
            screen: Screen::new(Vec::new(), size, ColorDepth::TrueColor),
            theme: Theme::dark(),
            transcript: Transcript::new(WidgetId::new("transcript")),
        }
    }

    /// Draws the transcript once into the screen's back buffer.
    fn draw(&mut self, source: &Blocks<'_>) {
        let buffer = self.screen.begin_frame(0);
        self.focus.begin_frame();
        let mut frame = Frame::new(buffer, &mut self.overlay, &mut self.focus, Instant::now());
        let area = frame.area();
        self.transcript
            .lend(source)
            .draw(&mut frame, area, &self.theme);
        frame.finish();
        self.focus.end_frame();
    }
}

impl RenderPath for TuityPath {
    fn frame(&mut self, fixture: &Fixture, size: Size, scroll: usize) {
        if self.screen.size() != size {
            self.screen.resize(size);
        }
        let builds = Cell::new(self.builds.get());
        let source = Blocks {
            builds: &builds,
            fixture,
        };
        self.transcript
            .scroll_from_bottom(&source, scroll, size, &self.theme);
        self.draw(&source);
        self.builds.set(builds.get());
        self.screen.present().expect("an in-memory write");
        self.screen.writer_mut().clear();
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The tuity text of `item`, with a blank line after it.
pub(crate) fn item_text(item: &Item) -> Text {
    let mut lines: Vec<Line> = item_rows(item)
        .map(|(kind, text)| Line::new(vec![Span::styled(text.to_owned(), tuity_style(kind))]))
        .collect();
    lines.push(Line::default());
    Text::new(lines)
}

/// The tuity style of a row of `kind`.
fn tuity_style(kind: RowKind) -> Style {
    match kind {
        RowKind::Added => Style::new().fg(Color::Indexed(2)),
        RowKind::Code => Style::new().fg(Color::Indexed(6)).bg(Color::Indexed(236)),
        RowKind::Dim => Style::new().with(Attributes::DIM),
        RowKind::Plain => Style::new(),
        RowKind::Prompt => Style::new().fg(Color::Indexed(4)).with(Attributes::BOLD),
        RowKind::Removed => Style::new().fg(Color::Indexed(1)),
    }
}
