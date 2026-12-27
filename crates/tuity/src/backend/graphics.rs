//! Drawing the pictures of a frame with the terminal's own graphics: the
//! kitty protocol, which keeps each picture and places parts of it, or
//! Sixel, which paints pixels into the cells.
//!
//! A [`Painter`] looks at the frame about to be written, finds the parts of
//! its pictures nothing was drawn over, blanks the cells under them, and
//! writes only what changed since the last frame. What is covered in part,
//! and any picture on a terminal without graphics, stays as cells.

use std::collections::VecDeque;

use crate::cell::{Cell, CellBuffer};
use crate::geometry::{Point, Rect, Size};
use crate::image::{Crop, Image, PIXEL_BYTES, Placement};

use super::osc::base64;
use super::output::write_move;

// ========================================================================
// Constants
// ========================================================================

/// The size of a cell when the terminal did not say, in pixels.
const USUAL_CELL: Size = Size {
    height: 20,
    width: 10,
};

/// Removes every picture shown, keeping its data.
const KITTY_HIDE_ALL: &[u8] = b"\x1b_Ga=d,d=a,q=2\x1b\\";

/// Removes every picture shown and its data.
const KITTY_FREE_ALL: &[u8] = b"\x1b_Ga=d,d=A,q=2\x1b\\";

/// The most base64 one kitty command carries.
const KITTY_CHUNK: usize = 4096;

/// The most pixels a picture is sent with each way; a larger one is made
/// smaller first.
const KITTY_MOST_PIXELS: u32 = 1600;

/// The pictures the terminal is left to keep, at most.
const KITTY_KEPT: usize = 16;

/// Starts and ends a Sixel picture whose unpainted pixels show what was
/// there.
const SIXEL_START: &[u8] = b"\x1bP0;1;0q";
const SIXEL_END: &[u8] = b"\x1b\\";

/// The rows of pixels one line of Sixel characters paints.
const SIXEL_ROWS: usize = 6;

/// The character painting none of them; the six bits add to it.
const SIXEL_BASE: u8 = b'?';

/// The shortest run of one character worth writing as a count.
const SIXEL_LEAST_RUN: usize = 4;

/// The levels each channel is drawn in, so the colours fit the 256 every
/// Sixel terminal has.
const LEVELS: usize = 6;

/// The colours of [`LEVELS`] a channel.
const COLORS: usize = LEVELS * LEVELS * LEVELS;

/// The most a Sixel colour channel holds.
const SIXEL_FULL: usize = 100;

/// How far each pixel of a 4 by 4 square is pushed up before it is held to
/// a level, in sixteenths of a step (ordered dithering).
const DITHER: [[usize; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

/// The steps of [`DITHER`].
const DITHER_STEPS: usize = 16;

/// How opaque a pixel must be to be painted.
const OPAQUE: u8 = 128;

/// A character no frame draws, so a cell holding it is written afresh.
const STALE: char = '\0';

// ========================================================================
// Data Structures
// ========================================================================

/// How a terminal draws pictures, as
/// [`TerminalTraits::probe`](super::TerminalTraits::probe) finds out.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub struct Graphics {
    /// The size of a cell in pixels.
    pub cell: Size,
    /// The way it draws them.
    pub protocol: GraphicsProtocol,
}

/// A way to draw pictures in a terminal.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum GraphicsProtocol {
    /// As cells holding two pixels each, which every terminal shows.
    #[default]
    HalfBlocks,
    /// The protocol of kitty, also in Ghostty, WezTerm, and others.
    Kitty,
    /// Sixel, in xterm, foot, iTerm2, WezTerm, Windows Terminal, and others.
    Sixel,
}

/// Draws the pictures of one screen, frame after frame.
#[derive(Debug)]
pub(super) struct Painter {
    /// How the terminal draws.
    graphics: Graphics,
    /// The ids of the pictures the terminal keeps, longest unused first.
    kept: VecDeque<u32>,
    /// The parts of pictures shown.
    shown: Vec<Piece>,
}

/// A part of a picture nothing is drawn over.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Piece {
    /// The cells of the screen it takes.
    area: Rect,
    /// The part of the whole picture's cells it is.
    cells: Rect,
    /// The picture.
    image: Image,
    /// The cells the whole picture would take.
    whole: Size,
}

// ========================================================================
// Graphics Implementations
// ========================================================================

impl Graphics {
    /// Drawing by `protocol` in cells of `cell` pixels; a size with nothing
    /// in it stands for the usual one.
    pub fn new(protocol: GraphicsProtocol, cell: Size) -> Self {
        let cell = match cell.area() {
            0 => USUAL_CELL,
            _ => cell,
        };
        Self { cell, protocol }
    }
}

impl Default for Graphics {
    fn default() -> Self {
        Self::new(GraphicsProtocol::default(), USUAL_CELL)
    }
}

// ========================================================================
// Painter Implementations
// ========================================================================

impl Painter {
    /// A painter that has drawn nothing, drawing as `graphics` says.
    pub(super) fn new(graphics: Graphics) -> Self {
        Self {
            graphics,
            kept: VecDeque::new(),
            shown: Vec::new(),
        }
    }

    /// Readies `back`, the frame about to be written over `front`, for the
    /// pictures in it: blanks the cells under the parts drawn as graphics,
    /// and marks in `front` those of Sixel pictures now gone, so they are
    /// written over. Returns the bytes drawing what is new, to write after
    /// the cells; all of it when `repaint`.
    pub(super) fn paint(
        &mut self,
        back: &mut CellBuffer,
        front: &mut CellBuffer,
        repaint: bool,
    ) -> Vec<u8> {
        let protocol = self.graphics.protocol;
        if protocol == GraphicsProtocol::HalfBlocks {
            return Vec::new();
        }
        let pieces = pieces_of(back, protocol);
        for piece in &pieces {
            back.fill(piece.area, Cell::default());
        }
        let mut out = Vec::new();
        if repaint || pieces != self.shown {
            match protocol {
                GraphicsProtocol::Kitty => self.place(&pieces, &mut out),
                GraphicsProtocol::Sixel => {
                    for gone in self.shown.iter().filter(|piece| !pieces.contains(piece)) {
                        front.fill(gone.area, Cell::new(STALE));
                    }
                    for piece in &pieces {
                        if repaint || !self.shown.contains(piece) {
                            write_move(&mut out, piece.area.x, piece.area.y);
                            write_sixel(&mut out, piece, self.graphics.cell);
                        }
                    }
                }
                GraphicsProtocol::HalfBlocks => {}
            }
        }
        self.shown = pieces;
        out
    }

    /// Forgets what the terminal keeps, after something else used it.
    pub(super) fn forget(&mut self) {
        self.kept.clear();
    }

    /// The bytes that take every picture off the terminal.
    pub(super) fn leave(&mut self) -> &'static [u8] {
        self.shown.clear();
        self.kept.clear();
        match self.graphics.protocol {
            GraphicsProtocol::Kitty => KITTY_FREE_ALL,
            GraphicsProtocol::HalfBlocks | GraphicsProtocol::Sixel => b"",
        }
    }

    /// Writes the kitty commands showing `pieces` and nothing else, sending
    /// the pictures the terminal does not keep yet.
    fn place(&mut self, pieces: &[Piece], out: &mut Vec<u8>) {
        out.extend_from_slice(KITTY_HIDE_ALL);
        for (index, piece) in pieces.iter().enumerate() {
            let id = piece.image.id();
            match self.kept.iter().position(|kept| *kept == id) {
                Some(at) => {
                    self.kept.remove(at);
                }
                None => send(out, &piece.image),
            }
            self.kept.push_back(id);
            let sent = sent_size(&piece.image);
            let crop = scaled(
                piece.image.crop(piece.whole, piece.cells),
                &piece.image,
                sent,
            );
            write_move(out, piece.area.x, piece.area.y);
            // Some terminals show an image once for each placement number.
            let number = index + 1;
            let command = format!(
                "\x1b_Ga=p,i={id},p={number},x={},y={},w={},h={},c={},r={},C=1,q=2\x1b\\",
                crop.x, crop.y, crop.width, crop.height, piece.area.width, piece.area.height,
            );
            out.extend_from_slice(command.as_bytes());
        }
        let in_use = |id: u32| pieces.iter().any(|piece| piece.image.id() == id);
        while self.kept.len() > KITTY_KEPT {
            let Some(id) = self.kept.pop_front().filter(|id| !in_use(*id)) else {
                break;
            };
            out.extend_from_slice(format!("\x1b_Ga=d,d=I,i={id},q=2\x1b\\").as_bytes());
        }
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The parts of the pictures of `frame` still as they were drawn, in
/// rectangles. A Sixel picture is kept off the last row, where drawing one
/// scrolls some terminals.
fn pieces_of(frame: &CellBuffer, protocol: GraphicsProtocol) -> Vec<Piece> {
    let bottom = match protocol {
        GraphicsProtocol::Sixel => frame.size().height.saturating_sub(1),
        GraphicsProtocol::HalfBlocks | GraphicsProtocol::Kitty => frame.size().height,
    };
    let mut pieces = Vec::new();
    for placement in frame.placements() {
        let first = pieces.len();
        for y in placement.area.y..placement.area.bottom().min(bottom) {
            for (x, width) in uncovered_runs(frame, placement, y) {
                let above = pieces[first..].iter_mut().find(|piece: &&mut Piece| {
                    (piece.area.x, piece.area.width, piece.area.bottom()) == (x, width, y)
                });
                if let Some(above) = above {
                    above.area.height += 1;
                    above.cells.height += 1;
                    continue;
                }
                let cells = Rect::new(
                    placement.offset.x + (x - placement.area.x),
                    placement.offset.y + (y - placement.area.y),
                    width,
                    1,
                );
                pieces.push(Piece {
                    area: Rect::new(x, y, width, 1),
                    cells,
                    image: placement.image.clone(),
                    whole: placement.whole,
                });
            }
        }
    }
    pieces
}

/// The runs of cells in row `y` of `frame` still holding what `placement`
/// drew there, each as its first column and its width.
fn uncovered_runs(frame: &CellBuffer, placement: &Placement, y: u16) -> Vec<(u16, u16)> {
    let area = placement.area;
    let row = usize::from(y - area.y) * usize::from(area.width);
    let mut runs: Vec<(u16, u16)> = Vec::new();
    for x in area.x..area.right() {
        let drawn = placement.cells.get(row + usize::from(x - area.x));
        if frame.get(Point::new(x, y)) != drawn {
            continue;
        }
        match runs.last_mut() {
            Some((start, width)) if *start + *width == x => *width += 1,
            Some(_) | None => runs.push((x, 1)),
        }
    }
    runs
}

/// The size `image` is sent to a kitty terminal at.
fn sent_size(image: &Image) -> (u32, u32) {
    let longest = image.width().max(image.height());
    if longest <= KITTY_MOST_PIXELS {
        return (image.width(), image.height());
    }
    let shrink = |side: u32| {
        let side = u64::from(side) * u64::from(KITTY_MOST_PIXELS) / u64::from(longest);
        u32::try_from(side.max(1)).unwrap_or(KITTY_MOST_PIXELS)
    };
    (shrink(image.width()), shrink(image.height()))
}

/// `crop` of `image` in the pixels of the image sent `sent` large.
fn scaled(crop: Crop, image: &Image, sent: (u32, u32)) -> Crop {
    let scale = |start: u32, length: u32, from: u32, to: u32| {
        let at = |pixel: u32| {
            let scaled = u64::from(pixel) * u64::from(to) / u64::from(from);
            u32::try_from(scaled).unwrap_or(to)
        };
        let first = at(start).min(to - 1);
        (first, at(start + length).max(first + 1) - first)
    };
    let (x, width) = scale(crop.x, crop.width, image.width(), sent.0);
    let (y, height) = scale(crop.y, crop.height, image.height(), sent.1);
    Crop {
        height,
        width,
        x,
        y,
    }
}

/// Writes the kitty commands sending `image` to be kept, not yet shown.
fn send(out: &mut Vec<u8>, image: &Image) {
    let (width, height) = sent_size(image);
    let data = base64(&image.resample(image.whole(), width, height));
    let chunks = data.as_bytes().chunks(KITTY_CHUNK);
    let last = chunks.len() - 1;
    for (index, chunk) in chunks.enumerate() {
        let more = u8::from(index < last);
        let keys = match index {
            0 => format!(
                "a=t,f=32,s={width},v={height},i={},q=2,m={more}",
                image.id()
            ),
            _ => format!("m={more},q=2"),
        };
        out.extend_from_slice(format!("\x1b_G{keys};").as_bytes());
        out.extend_from_slice(chunk);
        out.extend_from_slice(b"\x1b\\");
    }
}

/// Writes `piece` as a Sixel picture filling its cells of `cell` pixels.
fn write_sixel(out: &mut Vec<u8>, piece: &Piece, cell: Size) {
    let width = usize::from(piece.area.width) * usize::from(cell.width);
    let height = usize::from(piece.area.height) * usize::from(cell.height);
    let crop = piece.image.crop(piece.whole, piece.cells);
    let pixels = piece.image.resample(crop, width as u32, height as u32);
    // Counted from the whole picture's corner, so its parts meet unseen.
    let left = usize::from(piece.cells.x) * usize::from(cell.width);
    let top = usize::from(piece.cells.y) * usize::from(cell.height);
    let colors: Vec<Option<u8>> = pixels
        .as_chunks()
        .0
        .iter()
        .enumerate()
        .map(|(index, pixel)| palette_color(pixel, left + index % width, top + index / width))
        .collect();
    out.extend_from_slice(SIXEL_START);
    out.extend_from_slice(format!("\"1;1;{width};{height}").as_bytes());
    let mut used = [false; COLORS];
    for color in colors.iter().flatten() {
        used[usize::from(*color)] = true;
    }
    for color in (0..COLORS).filter(|color| used[*color]) {
        let channel = |level: usize| level * SIXEL_FULL / (LEVELS - 1);
        let r = channel(color / (LEVELS * LEVELS));
        let g = channel(color / LEVELS % LEVELS);
        let b = channel(color % LEVELS);
        out.extend_from_slice(format!("#{color};2;{r};{g};{b}").as_bytes());
    }
    for band in colors.chunks(width * SIXEL_ROWS) {
        write_band(out, band, width);
        out.push(b'-');
    }
    out.extend_from_slice(SIXEL_END);
}

/// Writes up to six rows of pixels, `width` in each: a line of characters
/// per colour in them, each going back over the ones before.
fn write_band(out: &mut Vec<u8>, band: &[Option<u8>], width: usize) {
    let mut lines: Vec<Option<Vec<u8>>> = vec![None; COLORS];
    for (index, color) in band.iter().enumerate() {
        if let Some(color) = color {
            let line = lines[usize::from(*color)].get_or_insert_with(|| vec![0; width]);
            line[index % width] |= 1 << (index / width);
        }
    }
    for (color, line) in lines.iter().enumerate() {
        let Some(line) = line else {
            continue;
        };
        out.extend_from_slice(format!("#{color}").as_bytes());
        for run in line.chunk_by(|a, b| a == b) {
            let character = SIXEL_BASE + run[0];
            match run.len() >= SIXEL_LEAST_RUN {
                true => {
                    out.extend_from_slice(format!("!{}", run.len()).as_bytes());
                    out.push(character);
                }
                false => out.extend(run.iter().map(|_| character)),
            }
        }
        out.push(b'$');
    }
}

/// The palette colour `pixel` is painted in at column `x`, row `y`; none for
/// one more clear than opaque.
fn palette_color(pixel: &[u8; PIXEL_BYTES], x: usize, y: usize) -> Option<u8> {
    let [r, g, b, opacity] = *pixel;
    let push = DITHER[y % DITHER.len()][x % DITHER.len()];
    let level = |channel: u8| {
        let full = usize::from(u8::MAX) * DITHER_STEPS;
        let scaled = usize::from(channel) * (LEVELS - 1) * DITHER_STEPS;
        // Half a step more than the push centres it, so a level is itself.
        ((scaled + usize::from(u8::MAX) * push + usize::from(u8::MAX) / 2) / full).min(LEVELS - 1)
    };
    let color = (level(r) * LEVELS + level(g)) * LEVELS + level(b);
    (opacity >= OPAQUE).then_some(color as u8)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::backend::{Screen, Surface};
    use crate::style::{ColorDepth, Style};

    use super::*;

    /// The cells of the screen tests draw on.
    const SCREEN: Size = Size {
        height: 6,
        width: 12,
    };

    /// A picture whose pixels all differ.
    fn picture(width: u32, height: u32) -> Image {
        let pixel = |n: u32| [(n * 7) as u8, (n * 13) as u8, (n * 29) as u8, 255];
        let bytes = (0..width * height).flat_map(pixel).collect();
        Image::from_rgba(width, height, bytes).unwrap()
    }

    fn screen(protocol: GraphicsProtocol) -> Screen<Vec<u8>> {
        let graphics = Graphics::new(protocol, Size::new(2, 4));
        Screen::new(Vec::new(), SCREEN, ColorDepth::TrueColor).with_graphics(graphics)
    }

    /// Presents a frame with `image` in `area` and what `over` draws after,
    /// and returns the bytes written.
    fn present(
        screen: &mut Screen<Vec<u8>>,
        shown: Option<(&Image, Rect)>,
        over: impl FnOnce(&mut CellBuffer),
    ) -> String {
        let frame = screen.begin_frame(0);
        if let Some((image, area)) = shown {
            frame.place(image, area.size(), area, Point::new(0, 0));
        }
        over(frame);
        screen.present().unwrap();
        String::from_utf8(std::mem::take(screen.writer_mut())).unwrap()
    }

    #[test]
    fn test_kitty_sends_a_picture_once_and_moves_it_by_placing() {
        let mut screen = screen(GraphicsProtocol::Kitty);
        let image = picture(8, 8);
        let at = |x| Some((&image, Rect::new(x, 1, 4, 2)));
        let first = present(&mut screen, at(1), |_| {});
        assert_eq!(first.matches("a=t,f=32,s=8,v=8").count(), 1);
        assert!(first.contains("\x1b[2;2H\x1b_Ga=p,"), "{first:?}");
        assert!(first.contains("x=0,y=0,w=8,h=8,c=4,r=2,C=1"));
        assert!(!first.contains('▀'), "the cells under it are blank");
        assert_eq!(
            present(&mut screen, at(1), |_| {})
                .matches("\x1b_G")
                .count(),
            0
        );
        let moved = present(&mut screen, at(3), |_| {});
        assert!(!moved.contains("a=t"), "{moved:?}");
        assert!(moved.contains("a=d,d=a") && moved.contains("\x1b[2;4H\x1b_Ga=p,"));
        let gone = present(&mut screen, None, |_| {});
        assert!(gone.contains("a=d,d=a") && !gone.contains("a=p"));
    }

    #[test]
    fn test_text_over_a_picture_leaves_the_parts_around_it() {
        let mut screen = screen(GraphicsProtocol::Kitty);
        let image = picture(8, 8);
        let written = present(
            &mut screen,
            Some((&image, Rect::new(0, 0, 4, 4))),
            |frame| {
                frame.set_str(Rect::new(1, 1, 2, 1), "ab", Style::new());
            },
        );
        let crops: Vec<&str> = written
            .split("a=p,")
            .skip(1)
            .filter_map(|command| command.split_once(",x=")?.1.split_once(",C=1"))
            .map(|(crop, _)| crop)
            .collect();
        assert_eq!(
            crops,
            [
                "0,y=0,w=8,h=2,c=4,r=1",
                "0,y=2,w=2,h=2,c=1,r=1",
                "6,y=2,w=2,h=2,c=1,r=1",
                "0,y=4,w=8,h=4,c=4,r=2",
            ]
        );
        assert!(written.contains("ab"));
        for number in 1..=4 {
            assert_eq!(written.matches(&format!(",p={number},")).count(), 1);
        }
    }

    #[test]
    fn test_sixel_is_painted_once_and_written_over_when_gone() {
        let mut screen = screen(GraphicsProtocol::Sixel);
        let image = picture(8, 8);
        let shown = Some((&image, Rect::new(1, 1, 4, 2)));
        let first = present(&mut screen, shown, |_| {});
        assert!(
            first.contains("\x1b[2;2H\x1bP0;1;0q\"1;1;8;8#"),
            "{first:?}"
        );
        let other = present(&mut screen, shown, |frame| {
            frame.set_str(Rect::new(0, 5, 2, 1), "hi", Style::new());
        });
        assert!(other.contains("hi") && !other.contains("\x1bP"));
        let gone = present(&mut screen, None, |_| {});
        for row in ["\x1b[2;2H\x1b[0m    ", "\x1b[3;2H    "] {
            assert!(gone.contains(row), "{gone:?}");
        }
    }

    #[test]
    fn test_sixel_leaves_the_last_row_to_cells() {
        let mut screen = screen(GraphicsProtocol::Sixel);
        let image = picture(8, 8);
        let written = present(&mut screen, Some((&image, Rect::new(0, 4, 2, 2))), |_| {});
        assert!(
            written.contains("\"1;1;4;4#"),
            "one row of cells: {written:?}"
        );
        assert_eq!(written.matches('▀').count(), 2);
    }

    #[test]
    fn test_sixel_paints_each_pixel_in_its_colour() {
        let (red, clear) = ([255, 0, 0, 255], [0, 0, 0, 0]);
        let pixels = [red, clear, clear, red, red, red, red, red].concat();
        let image = Image::from_rgba(2, 4, pixels).unwrap();
        let piece = Piece {
            area: Rect::new(0, 0, 1, 1),
            cells: Rect::new(0, 0, 1, 1),
            image,
            whole: Size::new(1, 1),
        };
        let mut out = Vec::new();
        write_sixel(&mut out, &piece, Size::new(2, 4));
        // Rows 0, 2, 3 of the left column and 1, 2, 3 of the right.
        let expected = "\x1bP0;1;0q\"1;1;2;4#180;2;100;0;0#180LM$-\x1b\\";
        assert_eq!(String::from_utf8(out).unwrap(), expected);
    }

    #[test]
    fn test_dithering_keeps_the_mean_and_exact_levels() {
        for (channel, expected) in [(0u8, 0.0), (51, 1.0), (128, 2.51), (255, 5.0)] {
            let levels = (0..16).map(|index| {
                let pixel = [0, 0, channel, 255];
                usize::from(palette_color(&pixel, index % 4, index / 4).unwrap())
            });
            let mean = levels.sum::<usize>() as f32 / 16.0;
            assert!((mean - expected).abs() < 0.07, "{channel}: {mean}");
        }
    }

    #[test]
    fn test_a_large_picture_is_sent_smaller_and_cropped_to_match() {
        let image = picture(3200, 10);
        assert_eq!(sent_size(&image), (1600, 5));
        let crop = image.crop(Size::new(4, 1), Rect::new(1, 0, 2, 1));
        let crop = scaled(crop, &image, sent_size(&image));
        assert_eq!((crop.x, crop.width, crop.height), (400, 800, 5));
    }

    #[test]
    fn test_kitty_frees_the_pictures_longest_unused() {
        let mut screen = screen(GraphicsProtocol::Kitty);
        let images: Vec<Image> = (0..=KITTY_KEPT).map(|_| picture(1, 1)).collect();
        let area = Rect::new(0, 0, 1, 1);
        let written: Vec<String> = images
            .iter()
            .map(|image| present(&mut screen, Some((image, area)), |_| {}))
            .collect();
        let freed = format!("a=d,d=I,i={},", images[0].id());
        assert!(written[KITTY_KEPT].contains(&freed));
        let again = present(&mut screen, Some((&images[0], area)), |_| {});
        assert!(again.contains("a=t"), "it is sent again");
    }
}
