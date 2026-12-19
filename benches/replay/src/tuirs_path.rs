//! The tuirs render path: cached layouts walked up from the bottom only as
//! far as the viewport reaches, drawn into a damage-tracked screen.

use tuirs::backend::Screen;
use tuirs_core::cell::CellBuffer;
use tuirs_core::geometry::{Rect, Size};
use tuirs_core::style::{Attributes, Color, ColorDepth, Style};
use tuirs_core::text::{BlockId, LayoutCache, Line, Span, Text, TextLayout, Version};

use super::{Fixture, Item, RenderPath, RowKind, item_rows};

// ========================================================================
// Data Structures
// ========================================================================

/// The tuirs path: cached layouts and a damage-tracked screen.
pub struct TuirsPath {
    /// The wrapped items.
    pub(crate) cache: LayoutCache,
    /// The screen drawn into.
    pub(crate) screen: Screen<Vec<u8>>,
}

// ========================================================================
// TuirsPath Implementations
// ========================================================================

impl TuirsPath {
    /// A tuirs path drawing into an in-memory screen of `size`.
    pub fn new(size: Size) -> Self {
        Self {
            cache: LayoutCache::new(),
            screen: Screen::new(Vec::new(), size, ColorDepth::TrueColor),
        }
    }
}

impl RenderPath for TuirsPath {
    fn frame(&mut self, fixture: &Fixture, size: Size, scroll: usize) {
        if self.screen.size() != size {
            self.screen.resize(size);
        }
        let width = size.width;
        let wanted = usize::from(size.height) + scroll;
        let mut visible = Vec::new();
        let mut rows = 0;
        for (index, item) in fixture.items.iter().enumerate().rev() {
            if rows >= wanted {
                break;
            }
            let id = BlockId(index as u64);
            let version = Version(fixture.versions[index]);
            let block = self
                .cache
                .get_or_build(id, version, width, |_| item_text(item));
            rows += block.layout.row_count();
            visible.push(id);
        }
        let mut skip = rows.saturating_sub(wanted);
        let buffer = self.screen.begin_frame();
        let mut y: u16 = 0;
        for id in visible.into_iter().rev() {
            let Some(block) = self.cache.get(id) else {
                continue;
            };
            for row in 0..block.layout.row_count() {
                if skip > 0 {
                    skip -= 1;
                    continue;
                }
                if y >= size.height {
                    break;
                }
                draw_row(buffer, &block.text, &block.layout, row, y);
                y += 1;
            }
        }
        self.screen.present().expect("an in-memory write");
        self.screen.writer_mut().clear();
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The tuirs text of `item`, with a blank line after it.
fn item_text(item: &Item) -> Text {
    let mut lines: Vec<Line> = item_rows(item)
        .map(|(kind, text)| Line::new(vec![Span::styled(text.to_owned(), tuirs_style(kind))]))
        .collect();
    lines.push(Line::default());
    Text::new(lines)
}

/// The tuirs style of a row of `kind`.
fn tuirs_style(kind: RowKind) -> Style {
    match kind {
        RowKind::Added => Style::new().fg(Color::Indexed(2)),
        RowKind::Code => Style::new().fg(Color::Indexed(6)).bg(Color::Indexed(236)),
        RowKind::Dim => Style::new().with(Attributes::DIM),
        RowKind::Plain => Style::new(),
        RowKind::Prompt => Style::new().fg(Color::Indexed(4)).with(Attributes::BOLD),
        RowKind::Removed => Style::new().fg(Color::Indexed(1)),
    }
}

/// Draws visual row `row` of `layout` of `text` at screen row `y`.
fn draw_row(buffer: &mut CellBuffer, text: &Text, layout: &TextLayout, row: usize, y: u16) {
    let layout_row = &layout.rows()[row];
    let line = &text.lines[layout_row.line];
    let mut x = 0;
    let mut start = 0;
    for span in &line.spans {
        let end = start + span.content.len();
        let from = start.max(layout_row.range.start);
        let to = end.min(layout_row.range.end);
        if from < to {
            let piece = &span.content[from - start..to - start];
            let area = Rect::new(x, y, layout.width().saturating_sub(x), 1);
            x += buffer.set_str(area, piece, line.style.patch(span.style));
        }
        start = end;
    }
}
