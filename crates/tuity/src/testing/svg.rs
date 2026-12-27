//! [`render_svg`]: a frame as an SVG picture, for documents.
//!
//! Lines and blocks are drawn as shapes, since the fonts of a browser seldom
//! join them, and every other character is pinned to its cell.

use std::fmt::{self, Write};
use std::ops::Range;

use crate::cell::{Cell, CellBuffer, CellWidth};
use crate::style::{Attributes, Color, Rgb, Style, UnderlineStyle};

// ========================================================================
// Constants
// ========================================================================

/// The size of a cell in the picture's units.
const CELL_WIDTH: usize = 9;
const CELL_HEIGHT: usize = 19;

/// The size of the font, whose characters are as wide as a cell, and how far
/// below the top of a cell they stand.
const FONT_SIZE: usize = 15;
const BASELINE: usize = 14;

/// The fonts asked for, the first the reader has being used.
const FONTS: &str = "ui-monospace,SFMono-Regular,Menlo,Consolas,'DejaVu Sans Mono',monospace";

/// The room around the cells, and how round the corners of the picture are.
const MARGIN: usize = 10;
const RADIUS: usize = 8;

/// A blank that is drawn wherever it stands.
const NO_BREAK_BLANK: &str = "&#160;";

/// How strongly dim text is drawn.
const DIM_OPACITY: &str = "0.65";

/// The parts blocks are measured in.
const EIGHTHS: usize = 8;

/// The blocks filling a cell from the left, one eighth more each.
const LEFT_BLOCKS: [char; EIGHTHS] = ['▏', '▎', '▍', '▌', '▋', '▊', '▉', '█'];

/// The blocks filling a cell from the bottom, one eighth more each.
const BOTTOM_BLOCKS: [char; EIGHTHS] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

/// The block filling the upper half of a cell.
const UPPER_HALF: char = '▀';

/// The lines, and whether each reaches the left, right, upper, and lower
/// edge of its cell from the middle.
const LINES: [(char, [bool; 4]); 15] = [
    ('─', [true, true, false, false]),
    ('│', [false, false, true, true]),
    ('┌', [false, true, false, true]),
    ('╭', [false, true, false, true]),
    ('┐', [true, false, false, true]),
    ('╮', [true, false, false, true]),
    ('└', [false, true, true, false]),
    ('╰', [false, true, true, false]),
    ('┘', [true, false, true, false]),
    ('╯', [true, false, true, false]),
    ('├', [false, true, true, true]),
    ('┤', [true, false, true, true]),
    ('┬', [true, true, false, true]),
    ('┴', [true, true, true, false]),
    ('┼', [true, true, true, true]),
];

// ========================================================================
// Data Structures
// ========================================================================

/// Writes one picture.
struct Picture {
    /// The colour of cells with no background.
    background: Rgb,
    /// What is written so far.
    out: String,
    /// The colour of cells with no text colour.
    text: Rgb,
}

// ========================================================================
// Picture Implementations
// ========================================================================

impl Picture {
    /// The text and background colours `style` draws in.
    fn colors(&self, style: Style) -> (Rgb, Rgb) {
        let resolve = |color: Option<Color>, default: Rgb| match color {
            Some(color) => color.to_rgb().unwrap_or(default),
            None => default,
        };
        let colors = (
            resolve(style.fg, self.text),
            resolve(style.bg, self.background),
        );
        match style.attributes.contains(Attributes::REVERSED) {
            true => (colors.1, colors.0),
            false => colors,
        }
    }

    /// Writes the rectangle from `x`, `y`.
    fn rect(&mut self, x: usize, y: usize, width: usize, height: usize, fill: Rgb) -> fmt::Result {
        let fill = hex(fill);
        writeln!(
            self.out,
            r#"<rect x="{x}" y="{y}" width="{width}" height="{height}" fill="{fill}"/>"#
        )
    }

    /// Writes the thin rectangle from `x`, `y`, smoothed so it is not lost
    /// when the picture is shown smaller.
    fn line(&mut self, x: usize, y: usize, width: usize, height: usize, fill: Rgb) -> fmt::Result {
        let fill = hex(fill);
        writeln!(
            self.out,
            r#"<rect x="{x}" y="{y}" width="{width}" height="{height}" fill="{fill}" shape-rendering="auto"/>"#
        )
    }

    /// Writes the backgrounds of `row`, at `y`, one rectangle for each run
    /// of a colour.
    fn backgrounds(&mut self, row: &[Cell], y: usize) -> fmt::Result {
        for run in runs(row, |a, b| self.colors(a.style).1 == self.colors(b.style).1) {
            let (_, fill) = self.colors(row[run.start].style);
            if fill != self.background {
                self.rect(
                    run.start * CELL_WIDTH,
                    y,
                    run.len() * CELL_WIDTH,
                    CELL_HEIGHT,
                    fill,
                )?;
            }
        }
        Ok(())
    }

    /// Writes the characters of `row`, at `y`: plain ones of one style
    /// together, each other one alone.
    fn characters(&mut self, row: &[Cell], y: usize) -> fmt::Result {
        let is_plain =
            |cell: &Cell| cell.symbol.to_string().is_ascii() && cell.width == CellWidth::Single;
        for run in runs(row, |a, b| a.style == b.style && is_plain(a) && is_plain(b)) {
            let first = &row[run.start];
            if first.width == CellWidth::Continuation {
                continue;
            }
            let text: String = row[run.clone()]
                .iter()
                .map(|cell| cell.symbol.to_string())
                .collect();
            let (fill, _) = self.colors(first.style);
            let x = run.start * CELL_WIDTH;
            let mut characters = text.chars();
            let drawn = match (characters.next(), characters.next()) {
                (Some(only), None) => self.shape(only, x, y, fill)?,
                _ => false,
            };
            let is_blank = text.trim().is_empty() && !is_lined(first.style);
            if !drawn && !is_blank {
                self.text(&text, run, first, y, fill)?;
            }
        }
        Ok(())
    }

    /// Writes `text`, that of the cells `run` styled as `first` is.
    fn text(
        &mut self,
        text: &str,
        run: Range<usize>,
        first: &Cell,
        y: usize,
        fill: Rgb,
    ) -> fmt::Result {
        let columns = match first.width {
            CellWidth::Wide => 2,
            CellWidth::Continuation | CellWidth::Single => run.len(),
        };
        let (x, y) = (run.start * CELL_WIDTH, y + BASELINE);
        let (length, fill) = (columns * CELL_WIDTH, hex(fill));
        write!(
            self.out,
            r#"<text x="{x}" y="{y}" textLength="{length}" fill="{fill}""#
        )?;
        let attributes = first.style.attributes;
        if attributes.contains(Attributes::BOLD) {
            self.out.push_str(r#" font-weight="bold""#);
        }
        if attributes.contains(Attributes::ITALIC) {
            self.out.push_str(r#" font-style="italic""#);
        }
        if attributes.contains(Attributes::DIM) {
            write!(self.out, r#" opacity="{DIM_OPACITY}""#)?;
        }
        let is_struck = attributes.contains(Attributes::STRIKE);
        match (is_underlined(first.style), is_struck) {
            (true, true) => self
                .out
                .push_str(r#" text-decoration="underline line-through""#),
            (true, false) => self.out.push_str(r#" text-decoration="underline""#),
            (false, true) => self.out.push_str(r#" text-decoration="line-through""#),
            (false, false) => {}
        }
        writeln!(self.out, ">{}</text>", escape(text))
    }

    /// Writes `character` as a shape in the cell at `x`, `y` when it is a
    /// line or a block. Returns whether it is.
    fn shape(
        &mut self,
        character: char,
        x: usize,
        y: usize,
        fill: Rgb,
    ) -> Result<bool, fmt::Error> {
        let eighths = |blocks: [char; EIGHTHS]| {
            let found = blocks.iter().position(|block| *block == character);
            found.map(|index| index + 1)
        };
        if let Some(parts) = eighths(LEFT_BLOCKS) {
            let width = (parts * CELL_WIDTH).div_ceil(EIGHTHS);
            self.rect(x, y, width, CELL_HEIGHT, fill)?;
        } else if let Some(parts) = eighths(BOTTOM_BLOCKS) {
            let height = (parts * CELL_HEIGHT).div_ceil(EIGHTHS);
            self.rect(x, y + CELL_HEIGHT - height, CELL_WIDTH, height, fill)?;
        } else if character == UPPER_HALF {
            self.rect(
                x,
                y,
                CELL_WIDTH,
                CELL_HEIGHT - CELL_HEIGHT.div_ceil(2),
                fill,
            )?;
        } else if let Some((_, reach)) = LINES.iter().find(|(line, _)| *line == character) {
            let (middle_x, middle_y) = (x + CELL_WIDTH / 2, y + CELL_HEIGHT / 2);
            let [left, right, up, down] = *reach;
            if left || right {
                let start = if left { x } else { middle_x };
                let end = if right { x + CELL_WIDTH } else { middle_x + 1 };
                self.line(start, middle_y, end - start, 1, fill)?;
            }
            if up || down {
                let start = if up { y } else { middle_y };
                let end = if down { y + CELL_HEIGHT } else { middle_y + 1 };
                self.line(middle_x, start, 1, end - start, fill)?;
            }
        } else {
            return Ok(false);
        }
        Ok(true)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// `frame` as an SVG picture, cells with no colours of their own drawn in
/// `text` on `background`. Its text can be selected, and it needs no font
/// beyond the reader's own.
pub fn render_svg(frame: &CellBuffer, text: Rgb, background: Rgb) -> String {
    let mut picture = Picture {
        background,
        out: String::new(),
        text,
    };
    write_frame(&mut picture, frame).expect("writing to a string does not fail");
    picture.out
}

/// Writes the whole of `frame`.
fn write_frame(picture: &mut Picture, frame: &CellBuffer) -> fmt::Result {
    let size = frame.size();
    let width = usize::from(size.width) * CELL_WIDTH + 2 * MARGIN;
    let height = usize::from(size.height) * CELL_HEIGHT + 2 * MARGIN;
    writeln!(
        picture.out,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" height="{height}">"#
    )?;
    let fill = hex(picture.background);
    writeln!(
        picture.out,
        r#"<rect width="{width}" height="{height}" rx="{RADIUS}" fill="{fill}"/>"#
    )?;
    writeln!(
        picture.out,
        r#"<g transform="translate({MARGIN} {MARGIN})" font-family="{FONTS}" font-size="{FONT_SIZE}" shape-rendering="crispEdges">"#
    )?;
    for row in 0..size.height {
        let y = usize::from(row) * CELL_HEIGHT;
        picture.backgrounds(frame.row(row), y)?;
        picture.characters(frame.row(row), y)?;
    }
    picture.out.push_str("</g>\n</svg>\n");
    Ok(())
}

/// The runs of `row` in which each cell is `alike` the one before it.
fn runs(row: &[Cell], alike: impl Fn(&Cell, &Cell) -> bool) -> Vec<Range<usize>> {
    let mut start = 0;
    let runs = row.chunk_by(alike).map(|run| {
        let range = start..start + run.len();
        start = range.end;
        range
    });
    runs.collect()
}

/// Whether `style` draws a line even where there is no character.
fn is_lined(style: Style) -> bool {
    is_underlined(style) || style.attributes.contains(Attributes::STRIKE)
}

/// Whether `style` underlines.
fn is_underlined(style: Style) -> bool {
    style
        .underline
        .is_some_and(|underline| underline != UnderlineStyle::None)
}

/// `color` as SVG writes it.
fn hex(color: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b)
}

/// `text` with the characters that mean something to XML written out, and
/// blanks as ones browsers never drop, which would stretch the rest.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace(' ', NO_BREAK_BLANK)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::geometry::{Rect, Size};

    use super::*;

    const WHITE: Rgb = Rgb::new(255, 255, 255);
    const BLACK: Rgb = Rgb::new(0, 0, 0);

    /// The elements drawn for `text` in `style`, the picture's own left out.
    fn draw(text: &str, style: Style) -> Vec<String> {
        let mut frame = CellBuffer::new(Size::new(12, 1));
        frame.set_str(Rect::new(0, 0, 12, 1), text, style);
        let svg = render_svg(&frame, WHITE, BLACK);
        let lines: Vec<String> = svg.lines().map(str::to_owned).collect();
        lines[3..lines.len() - 2].to_vec()
    }

    #[test]
    fn test_text_is_written_in_runs_with_marks_and_blanks_escaped() {
        let drawn = draw("a < b & c", Style::new());
        assert_eq!(drawn.len(), 1, "{drawn:?}");
        assert!(
            drawn[0].contains(">a&#160;&lt;&#160;b&#160;&amp;&#160;c"),
            "{drawn:?}"
        );
    }

    #[test]
    fn test_reversed_text_swaps_the_colours() {
        let red = Color::Rgb(Rgb::new(255, 0, 0));
        let style = Style::new().fg(red).with(Attributes::REVERSED);
        let drawn = draw("ab", style);
        let back = r##"<rect x="0" y="0" width="18" height="19" fill="#ff0000"/>"##;
        assert_eq!(drawn[0], back);
        assert!(drawn[1].contains(r##"fill="#000000""##));
    }

    #[test]
    fn test_wide_characters_keep_their_two_cells() {
        let drawn = draw("漢a", Style::new());
        assert!(drawn[0].contains(r#"x="0" y="14" textLength="18""#));
        assert!(drawn[1].contains(r#"x="18""#), "{drawn:?}");
    }

    #[test]
    fn test_lines_meet_at_the_edges_of_their_cells() {
        let drawn = draw("─┐", Style::new());
        let spans: Vec<&str> = drawn
            .iter()
            .filter_map(|rect| rect.strip_prefix("<rect ")?.split(" fill").next())
            .collect();
        assert_eq!(
            spans,
            [
                r#"x="0" y="9" width="9" height="1""#,
                r#"x="9" y="9" width="5" height="1""#,
                r#"x="13" y="9" width="1" height="10""#,
            ]
        );
    }
}
