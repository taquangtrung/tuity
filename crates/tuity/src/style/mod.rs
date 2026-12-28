//! How a cell is drawn: its [`Color`]s, its on-or-off [`Attributes`], its
//! [`UnderlineStyle`], and its hyperlink, together a [`Style`].
//!
//! A [`Style`] leaves any field unset that it does not care about, so
//! [`Style::patch`] can lay one style over another: the span's style over
//! its line's, a selection over a span. A hyperlink is a [`LinkId`] naming
//! a URL in the frame's link table.
//!
//! A [`Theme`] names one style per semantic [`Role`], so widgets ask for a
//! role, never a colour.

pub(crate) mod link;
mod theme;
mod theme_file;

use std::ops::{BitAnd, BitOr, BitOrAssign};

pub use self::link::LinkId;
pub use self::theme::{Role, RoleStyles, Theme};
pub use self::theme_file::{ThemeError, ThemeProblem};

// ========================================================================
// Constants
// ========================================================================

/// The first index of the 6x6x6 colour cube in the 256-colour palette.
const CUBE_START: u8 = 16;

/// The first index of the grey ramp in the 256-colour palette.
const GREY_START: u8 = 232;

/// The number of steps along each axis of the colour cube.
const CUBE_STEPS: u8 = 6;

/// The channel values of the cube's steps, as xterm draws them.
const CUBE_LEVELS: [u8; CUBE_STEPS as usize] = [0, 95, 135, 175, 215, 255];

/// The channel value of the darkest grey on the ramp.
const GREY_BASE: u8 = 8;

/// How far apart the greys on the ramp are.
const GREY_STEP: u8 = 10;

/// The number of greys on the ramp.
const GREY_COUNT: u8 = 24;

/// How much of a colour's brightness its red, green, and blue carry, in
/// thousandths (ITU-R BT.601).
const BRIGHTNESS_WEIGHTS: [u32; 3] = [299, 587, 114];

/// The brightness halfway from black to white, by [`BRIGHTNESS_WEIGHTS`].
const MIDDLE_BRIGHTNESS: u32 = 127_500;

/// The brightness of white, by [`BRIGHTNESS_WEIGHTS`].
pub(crate) const MOST_BRIGHTNESS: u32 = 255_000;

/// The 16 named ANSI colours, as xterm draws them.
const ANSI_16: [Rgb; 16] = [
    Rgb::new(0, 0, 0),
    Rgb::new(205, 0, 0),
    Rgb::new(0, 205, 0),
    Rgb::new(205, 205, 0),
    Rgb::new(0, 0, 238),
    Rgb::new(205, 0, 205),
    Rgb::new(0, 205, 205),
    Rgb::new(229, 229, 229),
    Rgb::new(127, 127, 127),
    Rgb::new(255, 0, 0),
    Rgb::new(0, 255, 0),
    Rgb::new(255, 255, 0),
    Rgb::new(92, 92, 255),
    Rgb::new(255, 0, 255),
    Rgb::new(0, 255, 255),
    Rgb::new(255, 255, 255),
];

// ========================================================================
// Data Structures
// ========================================================================

/// A cell's colours, attributes, and underline. `None` fields are unset:
/// they take whatever the style is patched over, or the terminal's default.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub struct Style {
    /// The on-or-off attributes; patching adds to them.
    pub attributes: Attributes,
    /// The colour behind the glyph.
    pub bg: Option<Color>,
    /// The glyph's colour.
    pub fg: Option<Color>,
    /// The hyperlink the cell is part of.
    pub link: Option<LinkId>,
    /// Whether and how the cell is underlined.
    pub underline: Option<UnderlineStyle>,
}

/// The on-or-off attributes of a [`Style`], as a set of flags.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct Attributes(u8);

/// A terminal colour.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum Color {
    /// The terminal's own foreground or background, whichever it is used as.
    #[default]
    Default,
    /// An entry of the 256-colour palette: 0 to 15 are the named ANSI
    /// colours, 16 to 231 a 6x6x6 cube, 232 to 255 a grey ramp.
    Indexed(u8),
    /// An exact 24-bit colour.
    Rgb(Rgb),
}

/// How many colours a terminal can show.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[non_exhaustive]
pub enum ColorDepth {
    /// No colour: only attributes and underlines tell parts apart.
    Monochrome,
    /// The 16 named ANSI colours.
    Ansi16,
    /// The 256-colour palette.
    Indexed256,
    /// Any 24-bit colour.
    TrueColor,
}

/// A 24-bit colour.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct Rgb {
    /// The blue channel.
    pub b: u8,
    /// The green channel.
    pub g: u8,
    /// The red channel.
    pub r: u8,
}

/// How a cell is underlined.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum UnderlineStyle {
    /// A wavy line.
    Curly,
    /// A dashed line.
    Dashed,
    /// A dotted line.
    Dotted,
    /// Two parallel lines.
    Double,
    /// Not underlined; set to turn off an underline the base style has.
    #[default]
    None,
    /// One line.
    Single,
}

// ========================================================================
// Attributes Implementations
// ========================================================================

impl Attributes {
    /// A heavier glyph weight.
    pub const BOLD: Self = Self(1 << 0);
    /// The glyph blended toward its background.
    pub const DIM: Self = Self(1 << 1);
    /// A glyph kept in the cell but not drawn.
    pub const HIDDEN: Self = Self(1 << 5);
    /// A slanted glyph.
    pub const ITALIC: Self = Self(1 << 2);
    /// No attribute.
    pub const NONE: Self = Self(0);
    /// Foreground and background swapped.
    pub const REVERSED: Self = Self(1 << 3);
    /// A line through the middle of the glyph.
    pub const STRIKE: Self = Self(1 << 4);

    /// Whether every attribute in `other` is in this set.
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Whether the set holds no attribute.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The attributes in either set.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// This set with the attributes in `other` taken out.
    #[must_use]
    pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }
}

impl BitOr for Attributes {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        self.union(rhs)
    }
}

impl BitAnd for Attributes {
    type Output = Self;

    fn bitand(self, rhs: Self) -> Self {
        Self(self.0 & rhs.0)
    }
}

impl BitOrAssign for Attributes {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

// ========================================================================
// Color Implementations
// ========================================================================

impl Color {
    /// The colour as xterm draws it; `None` for the terminal's own.
    pub fn to_rgb(self) -> Option<Rgb> {
        match self {
            Self::Default => None,
            Self::Indexed(index) => Some(indexed_rgb(index)),
            Self::Rgb(rgb) => Some(rgb),
        }
    }

    /// The nearest colour a terminal of `depth` can show: an RGB colour
    /// becomes the nearest palette entry, a palette entry past 15 the
    /// nearest named colour, and without colours all are the terminal's own.
    /// Colours the depth can show are kept.
    #[must_use]
    pub fn downgrade(self, depth: ColorDepth) -> Self {
        match (self, depth) {
            (Self::Default, _) | (_, ColorDepth::TrueColor) => self,
            (_, ColorDepth::Monochrome) => Self::Default,
            (Self::Indexed(_), ColorDepth::Indexed256) => self,
            (Self::Indexed(index), ColorDepth::Ansi16) if index < CUBE_START => self,
            (Self::Indexed(index), ColorDepth::Ansi16) => {
                Self::Indexed(nearest_ansi16(indexed_rgb(index)))
            }
            (Self::Rgb(rgb), ColorDepth::Indexed256) => Self::Indexed(nearest_indexed(rgb)),
            (Self::Rgb(rgb), ColorDepth::Ansi16) => Self::Indexed(nearest_ansi16(rgb)),
        }
    }
}

// ========================================================================
// Rgb Implementations
// ========================================================================

impl Rgb {
    /// The colour with the given channels.
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { b, g, r }
    }

    /// Whether dark text reads better on this colour than light text does,
    /// by how bright the eye sees each channel.
    pub fn is_light(self) -> bool {
        self.brightness() > MIDDLE_BRIGHTNESS
    }

    /// How bright the eye sees the colour, from 0 to [`MOST_BRIGHTNESS`].
    pub(crate) fn brightness(self) -> u32 {
        [self.r, self.g, self.b]
            .iter()
            .zip(BRIGHTNESS_WEIGHTS)
            .map(|(channel, weight)| u32::from(*channel) * weight)
            .sum()
    }

    /// The squared distance to `other`, for nearest-colour searches.
    fn distance(self, other: Self) -> u32 {
        let channel = |a: u8, b: u8| (i32::from(a) - i32::from(b)).unsigned_abs().pow(2);
        channel(self.r, other.r) + channel(self.g, other.g) + channel(self.b, other.b)
    }
}

// ========================================================================
// Style Implementations
// ========================================================================

impl Style {
    /// A style with every field unset.
    pub const fn new() -> Self {
        Self {
            attributes: Attributes::NONE,
            bg: None,
            fg: None,
            link: None,
            underline: None,
        }
    }

    /// This style with the glyph drawn in `color`.
    #[must_use]
    pub const fn fg(mut self, color: Color) -> Self {
        self.fg = Some(color);
        self
    }

    /// This style with `color` behind the glyph.
    #[must_use]
    pub const fn bg(mut self, color: Color) -> Self {
        self.bg = Some(color);
        self
    }

    /// This style with `attributes` added.
    #[must_use]
    pub const fn with(mut self, attributes: Attributes) -> Self {
        self.attributes = self.attributes.union(attributes);
        self
    }

    /// This style as part of the hyperlink `link`.
    #[must_use]
    pub const fn link(mut self, link: LinkId) -> Self {
        self.link = Some(link);
        self
    }

    /// This style with no colour of its own.
    #[must_use]
    pub const fn without_color(mut self) -> Self {
        self.bg = None;
        self.fg = None;
        self
    }

    /// This style underlined as `underline`.
    #[must_use]
    pub const fn underlined(mut self, underline: UnderlineStyle) -> Self {
        self.underline = Some(underline);
        self
    }

    /// `other` laid over this style: each field `other` sets wins, each it
    /// leaves unset keeps this style's value, and attributes add up.
    #[must_use]
    pub const fn patch(self, other: Self) -> Self {
        Self {
            attributes: self.attributes.union(other.attributes),
            bg: match other.bg {
                Some(bg) => Some(bg),
                None => self.bg,
            },
            fg: match other.fg {
                Some(fg) => Some(fg),
                None => self.fg,
            },
            link: match other.link {
                Some(link) => Some(link),
                None => self.link,
            },
            underline: match other.underline {
                Some(underline) => Some(underline),
                None => self.underline,
            },
        }
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The RGB value xterm draws palette entry `index` with.
fn indexed_rgb(index: u8) -> Rgb {
    if index < CUBE_START {
        return ANSI_16[usize::from(index)];
    }
    if index >= GREY_START {
        let level = GREY_BASE + (index - GREY_START) * GREY_STEP;
        return Rgb::new(level, level, level);
    }
    let cube = index - CUBE_START;
    let steps = CUBE_STEPS;
    let level = |step: u8| CUBE_LEVELS[usize::from(step)];
    Rgb::new(
        level(cube / (steps * steps)),
        level(cube / steps % steps),
        level(cube % steps),
    )
}

/// The palette entry from 16 up nearest `rgb`: the nearest cube colour or
/// the nearest grey, whichever is closer.
fn nearest_indexed(rgb: Rgb) -> u8 {
    let step = |channel: u8| {
        let nearest = CUBE_LEVELS
            .iter()
            .enumerate()
            .min_by_key(|(_, level)| (i32::from(**level) - i32::from(channel)).unsigned_abs());
        nearest.map_or(0, |(step, _)| step as u8)
    };
    let cube =
        CUBE_START + step(rgb.r) * CUBE_STEPS * CUBE_STEPS + step(rgb.g) * CUBE_STEPS + step(rgb.b);
    let average = (u16::from(rgb.r) + u16::from(rgb.g) + u16::from(rgb.b)) / 3;
    let grey_step = (average.saturating_sub(u16::from(GREY_BASE)) + u16::from(GREY_STEP) / 2)
        / u16::from(GREY_STEP);
    let grey = GREY_START + grey_step.min(u16::from(GREY_COUNT - 1)) as u8;
    match indexed_rgb(grey).distance(rgb) < indexed_rgb(cube).distance(rgb) {
        true => grey,
        false => cube,
    }
}

/// The named ANSI colour nearest `rgb`.
fn nearest_ansi16(rgb: Rgb) -> u8 {
    let nearest = ANSI_16
        .iter()
        .enumerate()
        .min_by_key(|(_, named)| named.distance(rgb));
    nearest.map_or(0, |(index, _)| index as u8)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_patch_keeps_unset_fields_of_the_base() {
        let red = Color::Indexed(1);
        let blue = Color::Indexed(4);
        let base = Style::new().fg(red).with(Attributes::BOLD);
        let patched = base.patch(Style::new().bg(blue).with(Attributes::ITALIC));
        assert_eq!(patched.fg, Some(red));
        assert_eq!(patched.bg, Some(blue));
        assert!(
            patched
                .attributes
                .contains(Attributes::BOLD | Attributes::ITALIC)
        );
    }

    #[test]
    fn test_patch_overrides_fields_the_patch_sets() {
        let base = Style::new()
            .fg(Color::Indexed(1))
            .underlined(UnderlineStyle::Single);
        let patched = base.patch(
            Style::new()
                .fg(Color::Indexed(2))
                .underlined(UnderlineStyle::None),
        );
        assert_eq!(patched.fg, Some(Color::Indexed(2)));
        assert_eq!(patched.underline, Some(UnderlineStyle::None));
    }

    #[test]
    fn test_rgb_downgrades_to_nearest_indexed_colour() {
        let orange = Color::Rgb(Rgb::new(255, 135, 0));
        assert_eq!(
            orange.downgrade(ColorDepth::Indexed256),
            Color::Indexed(208)
        );
        let grey = Color::Rgb(Rgb::new(100, 100, 100));
        assert_eq!(grey.downgrade(ColorDepth::Indexed256), Color::Indexed(241));
        assert_eq!(orange.downgrade(ColorDepth::TrueColor), orange);
    }

    #[test]
    fn test_rgb_and_high_palette_entries_downgrade_to_named_colours() {
        let pure_red = Color::Rgb(Rgb::new(250, 10, 10));
        assert_eq!(pure_red.downgrade(ColorDepth::Ansi16), Color::Indexed(9));
        assert_eq!(
            Color::Indexed(196).downgrade(ColorDepth::Ansi16),
            Color::Indexed(9)
        );
        assert_eq!(
            Color::Indexed(3).downgrade(ColorDepth::Ansi16),
            Color::Indexed(3)
        );
    }

    #[test]
    fn test_indexed_rgb_follows_the_xterm_cube_and_ramp() {
        assert_eq!(indexed_rgb(208), Rgb::new(255, 135, 0));
        assert_eq!(indexed_rgb(16), Rgb::new(0, 0, 0));
        assert_eq!(indexed_rgb(232), Rgb::new(8, 8, 8));
        assert_eq!(indexed_rgb(255), Rgb::new(238, 238, 238));
    }
}
