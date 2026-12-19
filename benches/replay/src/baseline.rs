//! The baseline render path: what summer-code does per frame today, on
//! ratatui 0.30.

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Paragraph, Wrap};
use tuirs_core::geometry::Size;

use super::{Fixture, RenderPath, RowKind, item_rows};

// ========================================================================
// Data Structures
// ========================================================================

/// The baseline: summer-code's per-frame work on ratatui 0.30.
pub struct RatatuiBaseline {
    /// The terminal drawn into.
    pub(crate) terminal: Terminal<TestBackend>,
}

// ========================================================================
// RatatuiBaseline Implementations
// ========================================================================

impl RatatuiBaseline {
    /// A baseline drawing into a test terminal of `size`.
    pub fn new(size: Size) -> Self {
        let backend = TestBackend::new(size.width, size.height);
        Self {
            terminal: Terminal::new(backend).expect("a test terminal"),
        }
    }
}

impl RenderPath for RatatuiBaseline {
    fn frame(&mut self, fixture: &Fixture, size: Size, scroll: usize) {
        let backend = self.terminal.backend();
        if backend.buffer().area.width != size.width || backend.buffer().area.height != size.height
        {
            self.terminal.backend_mut().resize(size.width, size.height);
            self.terminal
                .resize(Rect::new(0, 0, size.width, size.height))
                .ok();
        }
        let mut lines: Vec<Line<'static>> = Vec::new();
        for item in &fixture.items {
            lines.extend(item_rows(item).map(|(kind, text)| {
                Line::from(Span::styled(text.to_owned(), ratatui_style(kind)))
            }));
            lines.push(Line::default());
        }
        let wrap = Wrap { trim: false };
        let wanted = usize::from(size.height) + scroll;
        let mut rows = 0;
        let mut start = lines.len();
        while start > 0 && rows < wanted {
            start -= 1;
            let line = lines[start].clone();
            rows += Paragraph::new(line)
                .wrap(wrap)
                .line_count(size.width)
                .max(1);
        }
        let visible = Text::from(lines.split_off(start));
        let offset = rows.saturating_sub(wanted);
        let offset = u16::try_from(offset).unwrap_or(u16::MAX);
        self.terminal
            .draw(|frame| {
                let paragraph = Paragraph::new(visible).wrap(wrap).scroll((offset, 0));
                frame.render_widget(paragraph, frame.area());
            })
            .expect("a frame");
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The ratatui style of a row of `kind`, matching [`tuirs_style`].
fn ratatui_style(kind: RowKind) -> Style {
    match kind {
        RowKind::Added => Style::new().fg(Color::Indexed(2)),
        RowKind::Code => Style::new().fg(Color::Indexed(6)).bg(Color::Indexed(236)),
        RowKind::Dim => Style::new().add_modifier(Modifier::DIM),
        RowKind::Plain => Style::new(),
        RowKind::Prompt => Style::new()
            .fg(Color::Indexed(4))
            .add_modifier(Modifier::BOLD),
        RowKind::Removed => Style::new().fg(Color::Indexed(1)),
    }
}
