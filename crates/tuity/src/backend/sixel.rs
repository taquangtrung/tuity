//! Sixel: pictures as the pixels of up to 256 colours, chosen for each
//! picture and dithered.
//!
//! The pixels of a picture last as long as it is shown at one size, so one
//! that scrolls is only written anew, not worked out anew.

use std::collections::HashMap;

use crate::geometry::{Rect, Size};
use crate::image::{Image, PIXEL_BYTES};

// ========================================================================
// Constants
// ========================================================================

/// Starts and ends a picture whose unpainted pixels show what was there.
const START: &[u8] = b"\x1bP0;1;0q";
const END: &[u8] = b"\x1b\\";

/// The rows of pixels one line of characters paints.
const BAND_ROWS: usize = 6;

/// The character painting none of them; the six bits add to it.
const BASE: u8 = b'?';

/// The shortest run of one character worth writing as a count.
const LEAST_RUN: usize = 4;

/// The most a colour channel holds.
const FULL: usize = 100;

/// The colours every Sixel terminal has.
const MOST_COLORS: usize = 256;

/// The pixels each way of the small copy the colours are chosen from.
const SAMPLE_SIDE: u32 = 128;

/// The bits of a channel told apart when looking up the nearest colour.
const LOOKUP_BITS: u32 = 6;

/// How far each pixel of a 4 by 4 square is pushed before the nearest colour
/// is taken, in sixteenths (ordered dithering).
const DITHER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

/// The steps of [`DITHER`].
const DITHER_STEPS: f32 = 16.0;

/// How opaque a pixel must be to be painted.
const OPAQUE: u8 = 128;

/// The most pixels kept of one picture; of a larger one, only the part shown
/// is worked out, each time.
const MOST_KEPT_PIXELS: usize = 4_000_000;

/// The pictures kept, at most.
const MOST_KEPT: usize = 8;

/// The channels of a colour.
const CHANNELS: usize = 3;

// ========================================================================
// Data Structures
// ========================================================================

/// Writes pictures as Sixel, remembering the last ones.
#[derive(Debug, Default)]
pub(super) struct SixelWriter {
    /// The pictures remembered, longest unused first.
    kept: Vec<Pixels>,
}

/// A picture drawn at one size.
#[derive(Debug)]
struct Pixels {
    /// The size of a cell in pixels.
    cell: Size,
    /// The cells of the whole picture `colors` holds.
    cells: Rect,
    /// The palette colour of each pixel, row after row; none for a clear one.
    colors: Vec<Option<u8>>,
    /// The picture.
    image: Image,
    /// Its colours.
    palette: Vec<[u8; CHANNELS]>,
    /// The cells the whole picture takes.
    whole: Size,
    /// The part written last, and its bytes.
    written: Option<(Rect, Vec<u8>)>,
}

/// The colours chosen for a picture.
#[derive(Debug)]
struct Palette {
    /// The colours.
    colors: Vec<[u8; CHANNELS]>,
    /// The nearest colour to each, once it was looked for.
    nearest: Vec<Option<u8>>,
    /// How far apart the colours are, about.
    spacing: f32,
}

/// Some colours of a picture that one of its palette stands for.
#[derive(Debug)]
struct Group {
    /// The channel they differ in most.
    channel: usize,
    /// The colours, and the pixels of each.
    colors: Vec<([u8; CHANNELS], u32)>,
    /// How far they are from their mean, squared and summed, in `channel`.
    error: f32,
    /// Their mean.
    mean: [f32; CHANNELS],
    /// The same as `error`, over every channel.
    whole_error: f32,
}

// ========================================================================
// SixelWriter Implementations
// ========================================================================

impl SixelWriter {
    /// Writes the part `cells` of `image`, drawn `whole` large in cells of
    /// `cell` pixels.
    pub(super) fn write(
        &mut self,
        out: &mut Vec<u8>,
        image: &Image,
        whole: Size,
        cells: Rect,
        cell: Size,
    ) {
        let is_same =
            |pixels: &Pixels| (&pixels.image, pixels.whole, pixels.cell) == (image, whole, cell);
        let kept = self.kept.iter().position(is_same);
        let mut pixels = match kept {
            Some(at) => self.kept.remove(at),
            None if whole.area() * cell.area() <= MOST_KEPT_PIXELS => {
                Pixels::new(image, whole, Rect::from_size(whole), cell)
            }
            None => {
                Pixels::new(image, whole, cells, cell).write(out, cells);
                return;
            }
        };
        match &pixels.written {
            Some((part, bytes)) if *part == cells => out.extend_from_slice(bytes),
            Some(_) | None => {
                let mut bytes = Vec::new();
                pixels.write(&mut bytes, cells);
                out.extend_from_slice(&bytes);
                pixels.written = Some((cells, bytes));
            }
        }
        if self.kept.len() >= MOST_KEPT {
            self.kept.remove(0);
        }
        self.kept.push(pixels);
    }
}

// ========================================================================
// Group Implementations
// ========================================================================

impl Group {
    /// A group of `colors`.
    fn new(colors: Vec<([u8; CHANNELS], u32)>) -> Self {
        let count: f32 = colors.iter().map(|(_, count)| *count as f32).sum();
        let sum = |of: &dyn Fn(&[u8; CHANNELS]) -> f32| -> f32 {
            let weighed = colors
                .iter()
                .map(|(color, count)| of(color) * *count as f32);
            weighed.sum()
        };
        let mean = [0, 1, 2].map(|channel| sum(&|color| f32::from(color[channel])) / count);
        let errors = [0, 1, 2]
            .map(|channel| sum(&|color| (f32::from(color[channel]) - mean[channel]).powi(2)));
        let channel = (0..CHANNELS)
            .max_by(|a, b| errors[*a].total_cmp(&errors[*b]))
            .unwrap_or_default();
        Self {
            channel,
            colors,
            error: errors[channel],
            mean,
            whole_error: errors.iter().sum(),
        }
    }

    /// The colours under the mean and those above it.
    fn split(self) -> [Self; 2] {
        let (channel, mean) = (self.channel, self.mean[self.channel]);
        let is_under = |(color, _): &([u8; CHANNELS], u32)| f32::from(color[channel]) < mean;
        let (under, above) = self.colors.into_iter().partition(is_under);
        [Self::new(under), Self::new(above)]
    }
}

// ========================================================================
// Palette Implementations
// ========================================================================

impl Palette {
    /// The colours that draw `image` best.
    fn new(image: &Image) -> Self {
        let (width, height) = (
            image.width().min(SAMPLE_SIDE),
            image.height().min(SAMPLE_SIDE),
        );
        let mut counts: HashMap<[u8; CHANNELS], u32> = HashMap::new();
        for [r, g, b, opacity] in image.resample(image.whole(), width, height).as_chunks().0 {
            if *opacity >= OPAQUE {
                *counts.entry([*r, *g, *b]).or_default() += 1;
            }
        }
        let mut colors: Vec<_> = counts.into_iter().collect();
        // In one order, so a picture is drawn the same each time.
        colors.sort_unstable();
        let total: u32 = colors.iter().map(|(_, count)| count).sum();
        let mut groups = match colors.is_empty() {
            true => Vec::new(),
            false => vec![Group::new(colors)],
        };
        while groups.len() < MOST_COLORS {
            let worst = (0..groups.len())
                .filter(|index| groups[*index].colors.len() > 1)
                .max_by(|a, b| groups[*a].error.total_cmp(&groups[*b].error));
            let Some(worst) = worst else {
                break;
            };
            let parts = groups.swap_remove(worst).split();
            groups.extend(parts);
        }
        let error: f32 = groups.iter().map(|group| group.whole_error).sum();
        let mean_square = error / (total.max(1) as f32 * CHANNELS as f32);
        Self {
            colors: groups
                .iter()
                .map(|group| group.mean.map(|channel| channel.round() as u8))
                .collect(),
            nearest: vec![None; 1 << (LOOKUP_BITS * CHANNELS as u32)],
            // The error of colours evenly between two is their distance over
            // the root of 12.
            spacing: (12.0 * mean_square).sqrt(),
        }
    }

    /// The colour `pixel` is painted in at column `x`, row `y`; none for one
    /// more clear than opaque.
    fn pick(&mut self, pixel: &[u8; PIXEL_BYTES], x: usize, y: usize) -> Option<u8> {
        let [r, g, b, opacity] = *pixel;
        if opacity < OPAQUE {
            return None;
        }
        let step = f32::from(DITHER[y % DITHER.len()][x % DITHER.len()]) + 0.5;
        let push = (step / DITHER_STEPS - 0.5) * self.spacing;
        let color = [r, g, b].map(|channel| (f32::from(channel) + push).round() as u8);
        let dropped = u8::BITS - LOOKUP_BITS;
        let at = color.iter().fold(0, |at, channel| {
            at << LOOKUP_BITS | usize::from(channel >> dropped)
        });
        let nearest = match self.nearest[at] {
            Some(nearest) => nearest,
            None => {
                let middle =
                    color.map(|channel| channel >> dropped << dropped | 1 << (dropped - 1));
                let nearest = nearest_of(&self.colors, middle);
                self.nearest[at] = Some(nearest);
                nearest
            }
        };
        Some(nearest)
    }
}

// ========================================================================
// Pixels Implementations
// ========================================================================

impl Pixels {
    /// The part `cells` of `image` drawn `whole` large.
    fn new(image: &Image, whole: Size, cells: Rect, cell: Size) -> Self {
        let width = usize::from(cells.width) * usize::from(cell.width);
        let height = usize::from(cells.height) * usize::from(cell.height);
        let crop = image.crop(whole, cells);
        let pixels = image.resample(crop, width as u32, height as u32);
        // Counted from the whole picture's corner, so its parts meet unseen.
        let left = usize::from(cells.x) * usize::from(cell.width);
        let top = usize::from(cells.y) * usize::from(cell.height);
        let mut palette = Palette::new(image);
        let colors = pixels
            .as_chunks()
            .0
            .iter()
            .enumerate()
            .map(|(index, pixel)| palette.pick(pixel, left + index % width, top + index / width))
            .collect();
        Self {
            cell,
            cells,
            colors,
            image: image.clone(),
            palette: palette.colors,
            whole,
            written: None,
        }
    }

    /// Writes the part `cells` of the whole picture.
    fn write(&self, out: &mut Vec<u8>, cells: Rect) {
        let (cell_width, cell_height) =
            (usize::from(self.cell.width), usize::from(self.cell.height));
        let stride = usize::from(self.cells.width) * cell_width;
        let left = usize::from(cells.x - self.cells.x) * cell_width;
        let top = usize::from(cells.y - self.cells.y) * cell_height;
        let width = usize::from(cells.width) * cell_width;
        let height = usize::from(cells.height) * cell_height;
        let rows: Vec<&[Option<u8>]> = self
            .colors
            .chunks(stride)
            .skip(top)
            .take(height)
            .map(|row| &row[left..left + width])
            .collect();
        out.extend_from_slice(START);
        out.extend_from_slice(format!("\"1;1;{width};{height}").as_bytes());
        let mut used = [false; MOST_COLORS];
        for color in rows.iter().copied().flatten().flatten() {
            used[usize::from(*color)] = true;
        }
        for (index, color) in self.palette.iter().enumerate().filter(|(at, _)| used[*at]) {
            let half = usize::from(u8::MAX) / 2;
            let [r, g, b] =
                color.map(|channel| (usize::from(channel) * FULL + half) / usize::from(u8::MAX));
            out.extend_from_slice(format!("#{index};2;{r};{g};{b}").as_bytes());
        }
        let mut lines = vec![Vec::new(); self.palette.len()];
        for band in rows.chunks(BAND_ROWS) {
            write_band(out, band, &mut lines);
            out.push(b'-');
        }
        out.extend_from_slice(END);
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The one of `colors` nearest to `wanted`.
fn nearest_of(colors: &[[u8; CHANNELS]], wanted: [u8; CHANNELS]) -> u8 {
    let distance = |color: &[u8; CHANNELS]| -> u32 {
        let apart = color
            .iter()
            .zip(wanted)
            .map(|(a, b)| u32::from(a.abs_diff(b)));
        apart.map(|apart| apart * apart).sum()
    };
    let nearest = (0..colors.len()).min_by_key(|index| distance(&colors[*index]));
    nearest.unwrap_or_default() as u8
}

/// Writes up to six rows of pixels: a line of characters per colour in them,
/// each going back over the ones before. `lines` is room to work in, empty
/// before and after: for each colour, the columns with it and the rows of
/// each, as bits.
fn write_band(out: &mut Vec<u8>, band: &[&[Option<u8>]], lines: &mut [Vec<(usize, u8)>]) {
    let width = band.first().map_or(0, |row| row.len());
    for column in 0..width {
        for (bit, row) in band.iter().enumerate() {
            let Some(color) = row[column] else {
                continue;
            };
            let line = &mut lines[usize::from(color)];
            match line.last_mut() {
                Some((last, bits)) if *last == column => *bits |= 1 << bit,
                Some(_) | None => line.push((column, 1 << bit)),
            }
        }
    }
    for (color, line) in lines
        .iter_mut()
        .enumerate()
        .filter(|(_, line)| !line.is_empty())
    {
        out.extend_from_slice(format!("#{color}").as_bytes());
        let mut end = 0;
        for run in line.chunk_by(|a, b| a.1 == b.1 && a.0 + 1 == b.0) {
            let (start, bits) = run[0];
            write_run(out, start - end, 0);
            write_run(out, run.len(), bits);
            end = start + run.len();
        }
        out.push(b'$');
        line.clear();
    }
}

/// Writes `count` columns painting the rows `bits`.
fn write_run(out: &mut Vec<u8>, count: usize, bits: u8) {
    let character = BASE + bits;
    match count >= LEAST_RUN {
        true => {
            out.extend_from_slice(format!("!{count}").as_bytes());
            out.push(character);
        }
        false => out.extend(std::iter::repeat_n(character, count)),
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture of `side` pixels each way with a smooth sweep of colours.
    fn sweep(side: u32) -> Image {
        let at = |n: u32| (n * 255 / (side - 1)) as u8;
        let pixel = |n: u32| {
            let (x, y) = (at(n % side), at(n / side));
            [x, y, 255 - x / 2 - y / 2, 255]
        };
        Image::from_rgba(side, side, (0..side * side).flat_map(pixel).collect()).unwrap()
    }

    /// `image` drawn a pixel for a pixel, in cells of 4 by 4.
    fn drawn(image: &Image) -> Pixels {
        let side = image.width() as u16 / 4;
        let whole = Size::new(side, side);
        Pixels::new(image, whole, Rect::from_size(whole), Size::new(4, 4))
    }

    #[test]
    fn test_each_pixel_is_painted_in_its_colour() {
        let (red, clear) = ([255, 0, 0, 255], [0, 0, 0, 0]);
        let pixels = [red, clear, clear, red, red, red, red, red].concat();
        let image = Image::from_rgba(2, 4, pixels).unwrap();
        let mut out = Vec::new();
        let (whole, cell) = (Size::new(1, 1), Size::new(2, 4));
        SixelWriter::default().write(&mut out, &image, whole, Rect::from_size(whole), cell);
        // Rows 0, 2, 3 of the left column and 1, 2, 3 of the right.
        let expected = "\x1bP0;1;0q\"1;1;2;4#0;2;100;0;0#0LM$-\x1b\\";
        assert_eq!(String::from_utf8(out).unwrap(), expected);
    }

    #[test]
    fn test_a_picture_of_few_colours_keeps_them() {
        let pixel = |n: u32| [(n % 16 * 17) as u8, (n / 16 * 17) as u8, 90, 255];
        let image = Image::from_rgba(16, 16, (0..256).flat_map(pixel).collect()).unwrap();
        let pixels = drawn(&image);
        for (n, color) in (0..256).zip(&pixels.colors) {
            let color = pixels.palette[usize::from(color.unwrap())];
            assert_eq!(color, pixel(n)[..CHANNELS]);
        }
    }

    #[test]
    fn test_dithering_keeps_the_colour_of_each_small_square() {
        let image = sweep(64);
        let pixels = drawn(&image);
        let mut worst: f32 = 0.0;
        for square in 0..16 * 16 {
            let (left, top) = (square % 16 * 4, square / 16 * 4);
            let at = |n: usize| (top + n / 4) * 64 + left + n % 4;
            let source = image.resample(image.whole(), 64, 64);
            for channel in 0..CHANNELS {
                let wanted = (0..16).map(|n| f32::from(source[at(n) * PIXEL_BYTES + channel]));
                let painted = (0..16).map(|n| {
                    let color = pixels.colors[at(n)].unwrap();
                    f32::from(pixels.palette[usize::from(color)][channel])
                });
                worst = worst.max((wanted.sum::<f32>() - painted.sum::<f32>()).abs() / 16.0);
            }
        }
        assert!(worst < 12.0, "{worst}");
    }

    #[test]
    fn test_a_part_is_the_same_worked_out_alone_or_from_the_whole() {
        let image = sweep(64);
        let part = Rect::new(3, 5, 7, 6);
        let (mut from_whole, mut alone) = (Vec::new(), Vec::new());
        drawn(&image).write(&mut from_whole, part);
        Pixels::new(&image, Size::new(16, 16), part, Size::new(4, 4)).write(&mut alone, part);
        assert_eq!(from_whole, alone);
    }

    #[test]
    fn test_another_part_is_not_written_as_the_last_one() {
        let image = sweep(16);
        let (whole, cell) = (Size::new(4, 4), Size::new(4, 4));
        let write = |writer: &mut SixelWriter, part| {
            let mut out = Vec::new();
            writer.write(&mut out, &image, whole, part, cell);
            out
        };
        let mut writer = SixelWriter::default();
        let (all, some) = (Rect::from_size(whole), Rect::new(0, 1, 4, 3));
        for part in [all, some, all] {
            assert_eq!(
                write(&mut writer, part),
                write(&mut SixelWriter::default(), part)
            );
        }
    }

    #[test]
    fn test_only_the_last_pictures_are_kept() {
        let mut writer = SixelWriter::default();
        let images: Vec<Image> = (0..=MOST_KEPT).map(|_| sweep(4)).collect();
        let whole = Size::new(1, 1);
        for image in images.iter().chain(&images[1..2]) {
            writer.write(
                &mut Vec::new(),
                image,
                whole,
                Rect::from_size(whole),
                Size::new(4, 4),
            );
        }
        let kept: Vec<u32> = writer.kept.iter().map(|pixels| pixels.image.id()).collect();
        let mut expected: Vec<u32> = images[2..].iter().map(Image::id).collect();
        expected.push(images[1].id());
        assert_eq!(kept, expected);
    }
}
