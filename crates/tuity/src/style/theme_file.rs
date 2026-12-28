//! Themes written as text, so an app can be restyled without building it
//! again, and the built-in ones kept that way.
//!
//! Each line is `name = "value"`, blank, or a comment after `#`, which TOML
//! reads the same way. The names are `base`, `spinner`, `color.` and a name
//! to give a colour, a role, or a custom role, which has a dot in its name.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::LazyLock;

use thiserror::Error;

use super::theme::{Role, Theme};
use super::{Attributes, Color, Rgb, Style, UnderlineStyle};

// ========================================================================
// Constants
// ========================================================================

/// The names that are no role's.
const BASE: &str = "base";
const SPINNER: &str = "spinner";

/// What the name of a colour starts with.
const COLOR_PREFIX: &str = "color.";

/// What a custom role has in its name and no other role does.
const CUSTOM_MARK: char = '.';

/// The word before a background, and the one for no style at all.
const ON: &str = "on";
const PLAIN: &str = "none";

/// The word for the terminal's own colour.
const DEFAULT_COLOR: &str = "default";

/// What a colour given by its channels starts with.
const HEX_MARK: char = '#';

/// The hexadecimal digits of a colour, and of a short one, each of whose
/// digits counts twice.
const HEX_DIGITS: usize = 6;
const SHORT_HEX_DIGITS: usize = 3;

/// The base of hexadecimal numbers.
const HEX: u32 = 16;

/// The named ANSI colours, by index.
const ANSI_NAMES: [&str; 16] = [
    "black",
    "red",
    "green",
    "yellow",
    "blue",
    "magenta",
    "cyan",
    "white",
    "bright-black",
    "bright-red",
    "bright-green",
    "bright-yellow",
    "bright-blue",
    "bright-magenta",
    "bright-cyan",
    "bright-white",
];

/// The words for attributes.
const ATTRIBUTES: [(&str, Attributes); 6] = [
    ("bold", Attributes::BOLD),
    ("dim", Attributes::DIM),
    ("hidden", Attributes::HIDDEN),
    ("italic", Attributes::ITALIC),
    ("reversed", Attributes::REVERSED),
    ("strike", Attributes::STRIKE),
];

/// The words for underlines.
const UNDERLINES: [(&str, UnderlineStyle); 5] = [
    ("curly-underline", UnderlineStyle::Curly),
    ("dashed-underline", UnderlineStyle::Dashed),
    ("dotted-underline", UnderlineStyle::Dotted),
    ("double-underline", UnderlineStyle::Double),
    ("underline", UnderlineStyle::Single),
];

/// The names of the roles that are not custom.
const ROLES: [(&str, Role); 18] = [
    ("accent", Role::Accent),
    ("added", Role::Added),
    ("added_word", Role::AddedWord),
    ("border", Role::Border),
    ("code_block", Role::CodeBlock),
    ("dim", Role::Dim),
    ("disabled", Role::Disabled),
    ("error", Role::Error),
    ("info", Role::Info),
    ("link", Role::Link),
    ("placeholder", Role::Placeholder),
    ("removed", Role::Removed),
    ("removed_word", Role::RemovedWord),
    ("selection", Role::Selection),
    ("success", Role::Success),
    ("text", Role::Text),
    ("title", Role::Title),
    ("warning", Role::Warning),
];

/// The presets made for the terminal's own background.
const PRESETS: [Preset; 2] = [("dark", Theme::dark), ("light", Theme::light)];

/// The built-in themes with a background of their own, by name.
static FILES: LazyLock<Vec<(&str, Theme)>> = LazyLock::new(|| {
    let files = [
        ("catppuccin", include_str!("themes/catppuccin.theme")),
        ("dracula", include_str!("themes/dracula.theme")),
        ("gruvbox", include_str!("themes/gruvbox.theme")),
        ("nord", include_str!("themes/nord.theme")),
        (
            "solarized-light",
            include_str!("themes/solarized-light.theme"),
        ),
    ];
    let themes = files.into_iter().map(|(name, text)| {
        let theme = read(text, preset).expect("the built-in themes can be read");
        (name, theme)
    });
    themes.collect()
});

// ========================================================================
// Data Structures
// ========================================================================

/// Why a text is no [`Theme`], and where.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
#[error("line {line}: {problem}")]
#[non_exhaustive]
pub struct ThemeError {
    /// The line, the first being 1.
    pub line: usize,
    /// What is wrong with it.
    pub problem: ThemeProblem,
}

/// What is wrong with a line of a theme.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
#[non_exhaustive]
pub enum ThemeProblem {
    /// It is not `name = "value"`.
    #[error("expected name = \"value\"")]
    Malformed,
    /// Its value names no built-in theme.
    #[error("there is no built-in theme `{0}`")]
    UnknownBase(String),
    /// Its value has a word that is no colour or attribute.
    #[error("`{0}` is no colour or attribute")]
    UnknownWord(String),
    /// Its name is no role.
    #[error("there is no role `{0}`; a custom one has a dot in its name")]
    UnknownRole(String),
}

/// One line that sets something.
#[derive(Clone, Copy, Debug)]
struct Entry<'a> {
    /// The line it is on.
    line: usize,
    /// What it sets.
    name: &'a str,
    /// What to.
    value: &'a str,
}

/// A preset's name and what makes it.
type Preset = (&'static str, fn() -> Theme);

/// The colours a theme names, by name.
type Colors<'a> = HashMap<&'a str, Color>;

// ========================================================================
// Entry Implementations
// ========================================================================

impl<'a> Entry<'a> {
    /// What line `line`, reading `text`, sets; `None` when it is blank or a
    /// comment.
    fn read(line: usize, text: &'a str) -> Result<Option<Self>, ThemeError> {
        let text = text.trim();
        if text.is_empty() || text.starts_with('#') {
            return Ok(None);
        }
        let malformed = || ThemeError::new(line, ThemeProblem::Malformed);
        let (name, rest) = text.split_once('=').ok_or_else(malformed)?;
        let rest = rest.trim().strip_prefix('"').ok_or_else(malformed)?;
        let (value, after) = rest.split_once('"').ok_or_else(malformed)?;
        let after = after.trim();
        if !after.is_empty() && !after.starts_with('#') {
            return Err(malformed());
        }
        let name = name.trim();
        // TOML quotes a name whose dots are part of it.
        let quoted = name
            .strip_prefix('"')
            .and_then(|name| name.strip_suffix('"'));
        Ok(Some(Self {
            line,
            name: quoted.unwrap_or(name),
            value,
        }))
    }

    /// The error of `problem` in it.
    fn error(self, problem: ThemeProblem) -> ThemeError {
        ThemeError::new(self.line, problem)
    }

    /// The colour `word` stands for, one of `colors` before any other.
    fn color(self, word: &str, colors: &Colors<'_>) -> Result<Color, ThemeError> {
        let named = || ANSI_NAMES.iter().position(|name| *name == word);
        let color = match colors.get(word) {
            Some(color) => Some(*color),
            None if word == DEFAULT_COLOR => Some(Color::Default),
            None => match word.strip_prefix(HEX_MARK) {
                Some(digits) => parse_hex(digits),
                None => named()
                    .and_then(|index| u8::try_from(index).ok())
                    .or_else(|| word.parse().ok())
                    .map(Color::Indexed),
            },
        };
        color.ok_or_else(|| self.error(ThemeProblem::UnknownWord(word.into())))
    }

    /// The style its value stands for.
    fn style(self, colors: &Colors<'_>) -> Result<Style, ThemeError> {
        let mut style = Style::new();
        let mut words = self.value.split_whitespace();
        while let Some(word) = words.next() {
            let attribute = ATTRIBUTES.iter().find(|(name, _)| *name == word);
            let underline = UNDERLINES.iter().find(|(name, _)| *name == word);
            style = match (attribute, underline) {
                (Some((_, attribute)), _) => style.with(*attribute),
                (_, Some((_, underline))) => style.underlined(*underline),
                (None, None) if word == PLAIN => style,
                (None, None) if word == ON => {
                    style.bg(self.color(words.next().unwrap_or(ON), colors)?)
                }
                (None, None) => style.fg(self.color(word, colors)?),
            };
        }
        Ok(style)
    }
}

// ========================================================================
// Theme Implementations
// ========================================================================

impl Theme {
    /// The theme written in `text`, a line for each thing it changes from
    /// its `base`, a [built-in theme](Self::named), the dark preset unless
    /// it says:
    ///
    /// ```
    /// use tuity::style::{Color, Rgb, Role, Theme};
    ///
    /// let theme = Theme::parse(
    ///     r##"
    ///     base = "light"            # what the rest changes
    ///     color.sea = "#005f87"     # a colour to use by name
    ///     accent = "sea bold"
    ///     selection = "on 254"      # one of the 256 colours
    ///     error = "bright-red on default underline"
    ///     syntax.keyword = "sea"    # a custom role
    ///     spinner = ". o O"
    ///     "##,
    /// )?;
    /// let sea = Color::Rgb(Rgb::new(0, 95, 135));
    /// assert_eq!(theme.style(Role::Accent).fg, Some(sea));
    /// # Ok::<(), tuity::style::ThemeError>(())
    /// ```
    ///
    /// A line replaces the whole style of its role; `none` leaves it plain.
    /// A `text` with a background colours the whole screen of an app on the
    /// alternate screen.
    ///
    /// # Errors
    ///
    /// At the first line that sets nothing known, saying which and why.
    pub fn parse(text: &str) -> Result<Self, ThemeError> {
        read(text, Self::named)
    }

    /// The built-in theme called `name`, one of [`Theme::names`].
    pub fn named(name: &str) -> Option<Self> {
        let file = || FILES.iter().find(|(known, _)| *known == name);
        preset(name).or_else(|| file().map(|(_, theme)| theme.clone()))
    }

    /// The names of the built-in themes: `dark` and `light`, which keep the
    /// terminal's background and must match it, then those with their own.
    pub fn names() -> impl Iterator<Item = &'static str> {
        let presets = PRESETS.iter().map(|(name, _)| *name);
        presets.chain(FILES.iter().map(|(name, _)| *name))
    }
}

// ========================================================================
// ThemeError Implementations
// ========================================================================

impl ThemeError {
    /// `problem` on `line`.
    fn new(line: usize, problem: ThemeProblem) -> Self {
        Self { line, problem }
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The preset called `name`.
fn preset(name: &str) -> Option<Theme> {
    let (_, make) = PRESETS.iter().find(|(known, _)| *known == name)?;
    Some(make())
}

/// The theme written in `text`, its base found by `find`.
fn read(text: &str, find: impl Fn(&str) -> Option<Theme>) -> Result<Theme, ThemeError> {
    let mut entries = Vec::new();
    for (index, line) in text.lines().enumerate() {
        entries.extend(Entry::read(index + 1, line)?);
    }
    let mut theme = Theme::default();
    let mut colors = Colors::new();
    // A style may use colours and a base written below it.
    for entry in &entries {
        if entry.name == BASE {
            let unknown = || entry.error(ThemeProblem::UnknownBase(entry.value.into()));
            theme = find(entry.value).ok_or_else(unknown)?;
        } else if let Some(name) = entry.name.strip_prefix(COLOR_PREFIX) {
            colors.insert(name, entry.color(entry.value, &Colors::new())?);
        }
    }
    for entry in entries {
        if entry.name == BASE || entry.name.starts_with(COLOR_PREFIX) {
            continue;
        }
        if entry.name == SPINNER {
            theme = theme.with_spinner(entry.value.split_whitespace().map(str::to_owned));
            continue;
        }
        let style = entry.style(&colors)?;
        theme = match ROLES.iter().find(|(name, _)| *name == entry.name) {
            Some((_, role)) => theme.with_style(*role, style),
            None if entry.name.contains(CUSTOM_MARK) => {
                theme.with_custom_style(Cow::Owned(entry.name.to_owned()), style)
            }
            None => return Err(entry.error(ThemeProblem::UnknownRole(entry.name.into()))),
        };
    }
    Ok(theme)
}

/// The colour of three or six hexadecimal `digits`.
fn parse_hex(digits: &str) -> Option<Color> {
    // Checked first, since a sign parses as part of a number.
    if !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }
    let short = digits.len() == SHORT_HEX_DIGITS;
    let full = match short {
        true => digits.chars().flat_map(|digit| [digit, digit]).collect(),
        false => digits.to_owned(),
    };
    if full.len() != HEX_DIGITS {
        return None;
    }
    let channel = |at: usize| u8::from_str_radix(&full[at..at + 2], HEX).ok();
    Some(Color::Rgb(Rgb::new(channel(0)?, channel(2)?, channel(4)?)))
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn problem(text: &str) -> String {
        Theme::parse(text).unwrap_err().to_string()
    }

    #[test]
    fn test_a_line_replaces_the_style_and_the_rest_stays() {
        let theme = Theme::parse("accent = \"#f80 on 17 bold curly-underline\"").unwrap();
        let expected = Style::new()
            .fg(Color::Rgb(Rgb::new(255, 136, 0)))
            .bg(Color::Indexed(17))
            .with(Attributes::BOLD)
            .underlined(UnderlineStyle::Curly);
        assert_eq!(theme, Theme::dark().with_style(Role::Accent, expected));
        let plain = Theme::parse("base = \"light\"\naccent = \"none\"").unwrap();
        assert_eq!(plain, Theme::light().with_style(Role::Accent, Style::new()));
    }

    #[test]
    fn test_the_order_of_lines_does_not_matter() {
        let theme = Theme::parse("link = \"red\"\ncolor.red = \"9\"\nbase = \"nord\"").unwrap();
        let link = Style::new().fg(Color::Indexed(9));
        let nord = Theme::named("nord").unwrap();
        assert_eq!(theme, nord.with_style(Role::Link, link));
    }

    #[test]
    fn test_custom_roles_and_spinners_come_from_the_text() {
        let text = "\"chat.prompt\" = \"cyan\" # quoted, as TOML needs\nspinner = \"a  b\"";
        let theme = Theme::parse(text).unwrap();
        let cyan = Style::new().fg(Color::Indexed(6));
        assert_eq!(theme.style(Role::Custom("chat.prompt")), cyan);
        assert_eq!(theme.spinner(), ["a", "b"]);
    }

    #[test]
    fn test_errors_name_the_line_and_the_word() {
        let cases = [
            ("\n\naccnt = \"red\"", "line 3: there is no role `accnt`"),
            ("accent = \"redd\"", "line 1: `redd` is no colour"),
            ("accent = \"red on\"", "line 1: `on` is no colour"),
            ("accent = \"#12345\"", "line 1: `#12345` is no colour"),
            ("accent = \"#+1+2+3\"", "line 1: `#+1+2+3` is no colour"),
            ("accent = \"256\"", "line 1: `256` is no colour"),
            ("base = \"nrd\"", "line 1: there is no built-in theme `nrd`"),
            ("accent = red", "line 1: expected name"),
            ("accent = \"red\" bold", "line 1: expected name"),
            ("[colors]", "line 1: expected name"),
        ];
        for (text, expected) in cases {
            let found = problem(text);
            assert!(found.starts_with(expected), "{text:?}: {found}");
        }
    }

    /// How far apart two colours are to the eye, 1 to 21 (WCAG 2).
    fn contrast(a: Color, b: Color) -> f64 {
        let luminance = |color| {
            let Color::Rgb(rgb) = color else {
                panic!("built-in themes give exact colours");
            };
            let linear = |channel: u8| {
                let value = f64::from(channel) / 255.0;
                match value <= 0.04045 {
                    true => value / 12.92,
                    false => ((value + 0.055) / 1.055).powf(2.4),
                }
            };
            0.2126 * linear(rgb.r) + 0.7152 * linear(rgb.g) + 0.0722 * linear(rgb.b)
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn test_every_text_of_the_built_in_themes_can_be_read() {
        for (name, theme) in FILES.iter() {
            let text = theme.style(Role::Text);
            let (fg, bg) = (text.fg.unwrap(), text.bg.unwrap());
            for (role_name, role) in ROLES {
                let style = theme.style(role);
                let over = contrast(style.fg.unwrap_or(fg), style.bg.unwrap_or(bg));
                assert!(over >= 3.0, "{name} {role_name}: {over:.2}");
            }
            for part in [
                "comment", "constant", "function", "keyword", "string", "type",
            ] {
                let role = format!("syntax.{part}");
                let style = theme.custom_style(&role).unwrap();
                let code = theme.style(Role::CodeBlock).bg.unwrap();
                let over = contrast(style.fg.unwrap(), code);
                assert!(over >= 3.0, "{name} {role}: {over:.2}");
            }
        }
    }
}
