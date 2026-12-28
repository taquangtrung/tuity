//! [`Image`]: a picture's pixels, shared by every copy, and `Placement`,
//! where a frame shows one.
//!
//! A frame always draws a picture as cells too, two pixels in each, so it
//! shows in any terminal and is cut, scrolled, and covered as text is. The
//! screen draws the parts still uncovered with the terminal's own graphics
//! when it has some.

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use thiserror::Error;

use crate::cell::Cell;
use crate::geometry::{Point, Rect, Size};
use crate::style::{Color, MOST_BRIGHTNESS, Rgb, Style};

// ========================================================================
// Constants
// ========================================================================

/// The bytes of a pixel: red, green, blue, and how opaque it is.
pub(crate) const PIXEL_BYTES: usize = 4;

/// The pixels each side of a square looked at, at most, to colour one spot.
const SAMPLES: u32 = 4;

/// How opaque a spot must be to be drawn as a cell.
const OPAQUE: u8 = 128;

/// How many times taller than wide a cell is, about.
const CELL_ASPECT: u32 = 2;

/// The upper and lower half of a cell.
const UPPER_HALF: char = '▀';
const LOWER_HALF: char = '▄';

/// The characters a picture is drawn in without colours, darkest first, for
/// light text on a dark background.
const SHADES: [char; 10] = [' ', '.', ':', '-', '=', '+', '*', '#', '%', '@'];

/// The id the next image gets.
static NEXT_ID: AtomicU32 = AtomicU32::new(1);

// ========================================================================
// Data Structures
// ========================================================================

/// A picture. Cloning it shares the pixels, and two are equal when one is a
/// clone of the other, so keep the image rather than make it anew each frame.
#[derive(Clone, Debug)]
pub struct Image(Arc<Pixels>);

/// The pixels of an [`Image`].
#[derive(Debug)]
struct Pixels {
    /// The pixels, row after row, [`PIXEL_BYTES`] each.
    bytes: Vec<u8>,
    /// The rows.
    height: u32,
    /// A number no other image of the process has.
    id: u32,
    /// The pixels in a row.
    width: u32,
}

/// Why bytes make no [`Image`].
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
#[non_exhaustive]
pub enum ImageError {
    /// The width or the height is zero.
    #[error("an image needs at least one pixel")]
    Empty,
    /// The bytes do not hold four for each pixel.
    #[error("the image needs {expected} bytes of pixels, not {found}")]
    WrongLength {
        /// The bytes its size asks for.
        expected: usize,
        /// The bytes given.
        found: usize,
    },
}

/// Where a frame shows an [`Image`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Placement {
    /// The cells of the screen it shows in, cut to what is in sight.
    pub(crate) area: Rect,
    /// What was drawn in those cells, row after row, to tell which are still
    /// uncovered.
    pub(crate) cells: Vec<Cell>,
    /// The picture.
    pub(crate) image: Image,
    /// The cell of the whole picture `area` starts at.
    pub(crate) offset: Point,
    /// The cells the whole picture would take.
    pub(crate) whole: Size,
}

/// A part of an image, in pixels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Crop {
    /// The rows.
    pub(crate) height: u32,
    /// The pixels in a row.
    pub(crate) width: u32,
    /// The first column.
    pub(crate) x: u32,
    /// The first row.
    pub(crate) y: u32,
}

// ========================================================================
// Image Implementations
// ========================================================================

impl Image {
    /// The image of `width` by `height` pixels held in `rgba`: row after row,
    /// four bytes each, red, green, blue, and how opaque it is. Tuity reads
    /// no image files: a crate such as `image` decodes one into this.
    ///
    /// # Errors
    ///
    /// When there is no pixel, or not four bytes for each.
    pub fn from_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Result<Self, ImageError> {
        if width == 0 || height == 0 {
            return Err(ImageError::Empty);
        }
        let pixels = (width as usize).saturating_mul(height as usize);
        let expected = pixels.saturating_mul(PIXEL_BYTES);
        if rgba.len() != expected {
            return Err(ImageError::WrongLength {
                expected,
                found: rgba.len(),
            });
        }
        Ok(Self(Arc::new(Pixels {
            bytes: rgba,
            height,
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            width,
        })))
    }

    /// The pixels in a row.
    pub fn width(&self) -> u32 {
        self.0.width
    }

    /// The rows of pixels.
    pub fn height(&self) -> u32 {
        self.0.height
    }

    /// The most cells inside `room` that keep the image's shape, at least
    /// one each way when `room` has any.
    pub fn fit(&self, room: Size) -> Size {
        if room.width == 0 || room.height == 0 {
            return Size::new(0, 0);
        }
        // How the width and height compare, in cells.
        let across = u64::from(self.width()) * u64::from(CELL_ASPECT);
        let down = u64::from(self.height());
        let (cols, rows) = (u64::from(room.width), u64::from(room.height));
        let rows_at_full_width = (cols * down).div_ceil(across);
        let (cols, rows) = match rows_at_full_width <= rows {
            true => (cols, rows_at_full_width),
            false => (rows * across / down, rows),
        };
        let cells = |count: u64| u16::try_from(count.max(1)).unwrap_or(u16::MAX);
        Size::new(cells(cols), cells(rows))
    }

    /// The number no other image of the process has.
    pub(crate) fn id(&self) -> u32 {
        self.0.id
    }

    /// The part `cells`, of the cells `whole` the image is drawn in.
    pub(crate) fn crop(&self, whole: Size, cells: Rect) -> Crop {
        let span = |pixels: u32, all: u16, start: u16, count: u16| {
            let at = |cell: u16| {
                let scaled = u64::from(pixels) * u64::from(cell) / u64::from(all.max(1));
                u32::try_from(scaled).unwrap_or(u32::MAX)
            };
            let first = at(start).min(pixels - 1);
            let end = at(start.saturating_add(count)).clamp(first + 1, pixels);
            (first, end - first)
        };
        let (x, width) = span(self.width(), whole.width, cells.x, cells.width);
        let (y, height) = span(self.height(), whole.height, cells.y, cells.height);
        Crop {
            height,
            width,
            x,
            y,
        }
    }

    /// The whole image.
    pub(crate) fn whole(&self) -> Crop {
        Crop {
            height: self.height(),
            width: self.width(),
            x: 0,
            y: 0,
        }
    }

    /// The pixels of `crop` drawn `width` by `height`, row after row.
    pub(crate) fn resample(&self, crop: Crop, width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(width as usize * height as usize * PIXEL_BYTES);
        for y in 0..height {
            let rows = part(crop.y, crop.height, y, height);
            for x in 0..width {
                let cols = part(crop.x, crop.width, x, width);
                bytes.extend_from_slice(&self.average(cols, rows.clone()));
            }
        }
        bytes
    }

    /// The cells drawing the part `shown`, of the cells `whole` the image is
    /// drawn in, two pixels one above the other in each.
    pub(crate) fn half_blocks(&self, whole: Size, shown: Rect) -> Vec<Cell> {
        let (width, height) = (u32::from(whole.width), 2 * u32::from(whole.height));
        let color = |x: u16, half: u32| {
            let cols = part(0, self.width(), u32::from(x), width);
            let rows = part(0, self.height(), half, height);
            let [r, g, b, opacity] = self.average(cols, rows);
            (opacity >= OPAQUE).then_some(Color::Rgb(Rgb::new(r, g, b)))
        };
        let mut cells = Vec::with_capacity(shown.size().area());
        for y in shown.y..shown.bottom() {
            for x in shown.x..shown.right() {
                let upper = color(x, 2 * u32::from(y));
                let lower = color(x, 2 * u32::from(y) + 1);
                cells.push(match (upper, lower) {
                    (Some(upper), Some(lower)) => {
                        Cell::styled(UPPER_HALF, Style::new().fg(upper).bg(lower))
                    }
                    (Some(upper), None) => Cell::styled(UPPER_HALF, Style::new().fg(upper)),
                    (None, Some(lower)) => Cell::styled(LOWER_HALF, Style::new().fg(lower)),
                    (None, None) => Cell::default(),
                });
            }
        }
        cells
    }

    /// The cells drawing the part `shown`, of the cells `whole` the image is
    /// drawn in, by how much of a cell a character fills instead of colours.
    pub(crate) fn shaded(&self, whole: Size, shown: Rect) -> Vec<Cell> {
        let mut cells = Vec::with_capacity(shown.size().area());
        for y in shown.y..shown.bottom() {
            let rows = part(0, self.height(), u32::from(y), u32::from(whole.height));
            for x in shown.x..shown.right() {
                let cols = part(0, self.width(), u32::from(x), u32::from(whole.width));
                let [r, g, b, opacity] = self.average(cols, rows.clone());
                cells.push(match opacity >= OPAQUE {
                    true => Cell::new(shade(Rgb::new(r, g, b))),
                    false => Cell::default(),
                });
            }
        }
        cells
    }

    /// The mean of the pixels in `cols` and `rows`, or of some spread evenly
    /// over them, each counting as much as it is opaque.
    fn average(&self, cols: Range<u32>, rows: Range<u32>) -> [u8; PIXEL_BYTES] {
        let step = |range: &Range<u32>| range.len().div_ceil(SAMPLES as usize).max(1);
        let (across, down) = (step(&cols), step(&rows));
        let mut sums = [0u32; 3];
        let (mut opacity, mut count) = (0u32, 0u32);
        for y in rows.step_by(down) {
            for x in cols.clone().step_by(across) {
                let at = (y as usize * self.0.width as usize + x as usize) * PIXEL_BYTES;
                let pixel = &self.0.bytes[at..at + PIXEL_BYTES];
                let weight = u32::from(pixel[3]);
                for (sum, channel) in sums.iter_mut().zip(pixel) {
                    *sum += u32::from(*channel) * weight;
                }
                opacity += weight;
                count += 1;
            }
        }
        let mean = |sum: u32, of: u32| sum.checked_div(of).unwrap_or(0) as u8;
        [
            mean(sums[0], opacity),
            mean(sums[1], opacity),
            mean(sums[2], opacity),
            mean(opacity, count),
        ]
    }
}

impl Eq for Image {}

impl PartialEq for Image {
    fn eq(&self, other: &Self) -> bool {
        self.id() == other.id()
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The character that fills as much of a cell as `color` is bright.
fn shade(color: Rgb) -> char {
    let last = SHADES.len() - 1;
    let index = color.brightness() as usize * last / MOST_BRIGHTNESS as usize;
    SHADES[index.min(last)]
}

/// The pixels, of `length` from `start`, that spot `index` of `count` spread
/// evenly over them covers; at least one.
fn part(start: u32, length: u32, index: u32, count: u32) -> Range<u32> {
    let at = |index: u32| {
        let scaled = u64::from(length) * u64::from(index) / u64::from(count.max(1));
        u32::try_from(scaled).unwrap_or(u32::MAX)
    };
    let first = at(index).min(length - 1);
    let end = at(index + 1).clamp(first + 1, length);
    start + first..start + end
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    const CLEAR: [u8; 4] = [9, 9, 9, 0];

    fn image(width: u32, pixels: &[[u8; 4]]) -> Image {
        let height = pixels.len() as u32 / width;
        Image::from_rgba(width, height, pixels.concat()).unwrap()
    }

    #[test]
    fn test_bytes_that_do_not_match_the_size_are_refused() {
        let wrong = Image::from_rgba(2, 2, vec![0; 12]).unwrap_err();
        assert_eq!(
            wrong.to_string(),
            "the image needs 16 bytes of pixels, not 12"
        );
        assert_eq!(
            Image::from_rgba(0, 2, Vec::new()).unwrap_err(),
            ImageError::Empty
        );
        assert!(Image::from_rgba(u32::MAX, u32::MAX, Vec::new()).is_err());
    }

    #[test]
    fn test_fit_keeps_the_shape_in_cells_twice_as_tall_as_wide() {
        let square = image(2, &[RED; 4]);
        assert_eq!(square.fit(Size::new(20, 40)), Size::new(20, 10));
        assert_eq!(square.fit(Size::new(80, 10)), Size::new(20, 10));
        let line = image(100, &[RED; 100]);
        assert_eq!(line.fit(Size::new(10, 10)), Size::new(10, 1));
        assert_eq!(line.fit(Size::new(0, 10)), Size::new(0, 0));
    }

    #[test]
    fn test_a_cell_shows_the_pixel_above_the_one_below() {
        let image = image(2, &[RED, CLEAR, BLUE, BLUE]);
        let cells = image.half_blocks(Size::new(2, 1), Rect::new(0, 0, 2, 1));
        let color = |[r, g, b, _]: [u8; 4]| Color::Rgb(Rgb::new(r, g, b));
        let both = Style::new().fg(color(RED)).bg(color(BLUE));
        assert_eq!(cells[0], Cell::styled(UPPER_HALF, both));
        let lower = Style::new().fg(color(BLUE));
        assert_eq!(cells[1], Cell::styled(LOWER_HALF, lower));
    }

    #[test]
    fn test_shades_grow_with_brightness_and_clear_parts_stay_blank() {
        let grey = |level: u8| [level, level, level, 255];
        let image = image(4, &[CLEAR, grey(0), grey(128), grey(255)]);
        let cells = image.shaded(Size::new(4, 1), Rect::new(0, 0, 4, 1));
        assert_eq!(cells, [' ', ' ', '=', '@'].map(Cell::new));
    }

    #[test]
    fn test_a_part_shows_the_same_cells_as_in_the_whole() {
        let pixels: Vec<[u8; 4]> = (0..=255).map(|n| [n, 255 - n, n / 2, 255]).collect();
        let image = image(16, &pixels);
        let whole = Size::new(7, 5);
        let all = image.half_blocks(whole, Rect::from_size(whole));
        let some = image.half_blocks(whole, Rect::new(2, 1, 3, 2));
        assert_eq!(some[..3], all[9..12]);
        assert_eq!(some[3..], all[16..19]);
    }

    #[test]
    fn test_clear_pixels_do_not_darken_their_neighbours() {
        let image = image(2, &[RED, CLEAR]);
        let [r, g, b, opacity] = image.average(0..2, 0..1);
        assert_eq!(([r, g, b], opacity), ([255, 0, 0], 127));
    }

    #[test]
    fn test_crops_side_by_side_cover_every_pixel_once() {
        let image = image(10, &[RED; 70]);
        let whole = Size::new(3, 4);
        let widths: Vec<_> = (0..3)
            .map(|x| image.crop(whole, Rect::new(x, 0, 1, 4)))
            .map(|crop| (crop.x, crop.width))
            .collect();
        assert_eq!(widths, [(0, 3), (3, 3), (6, 4)]);
        let tiny = image.crop(Size::new(40, 4), Rect::new(39, 0, 1, 4));
        assert_eq!((tiny.x, tiny.width), (9, 1), "never empty");
    }
}
