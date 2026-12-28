//! [`Theme`]: one [`Style`] per semantic [`Role`], and the spinner's
//! frames, with dark and light presets. Widgets ask for a role, never for
//! a colour, so a theme change restyles every widget at once.

use std::borrow::Cow;
use std::collections::BTreeMap;

use super::{Attributes, Color, Rgb, Style, UnderlineStyle};

// ========================================================================
// Constants
// ========================================================================

/// The braille spinner both presets use.
const BRAILLE_SPINNER: &[Cow<'static, str>] = &[
    Cow::Borrowed("⠋"),
    Cow::Borrowed("⠙"),
    Cow::Borrowed("⠹"),
    Cow::Borrowed("⠸"),
    Cow::Borrowed("⠼"),
    Cow::Borrowed("⠴"),
    Cow::Borrowed("⠦"),
    Cow::Borrowed("⠧"),
    Cow::Borrowed("⠇"),
    Cow::Borrowed("⠏"),
];

/// The named ANSI colours the presets use.
const RED: Color = Color::Indexed(1);
const GREEN: Color = Color::Indexed(2);
const YELLOW: Color = Color::Indexed(3);
const BLUE: Color = Color::Indexed(4);
const MAGENTA: Color = Color::Indexed(5);
const CYAN: Color = Color::Indexed(6);
const GREY: Color = Color::Indexed(8);

/// The text colours of the presets no ANSI colour is fit for: those of a
/// terminal are its own choice, and its yellow and green seldom read on a
/// light background.
const DARK_FUNCTION: Color = Color::Indexed(111);
const DARK_PROPERTY: Color = Color::Indexed(152);
const LIGHT_CONSTANT: Color = Color::Indexed(125);
const LIGHT_FUNCTION: Color = Color::Indexed(91);
const LIGHT_PROPERTY: Color = Color::Indexed(24);
const LIGHT_SUCCESS: Color = Color::Indexed(28);
const LIGHT_WARNING: Color = Color::Indexed(94);

/// The backgrounds of selected text.
const DARK_SELECTION: Color = Color::Indexed(238);
const LIGHT_SELECTION: Color = Color::Indexed(252);

/// The backgrounds of changed lines, changed words, and code, chosen so the
/// terminal's own text colour reads on each.
const DARK_ADDED: Color = Color::Indexed(22);
const DARK_ADDED_WORD: Color = Color::Indexed(28);
const DARK_CODE: Color = Color::Indexed(235);
const DARK_REMOVED: Color = Color::Indexed(52);
const DARK_REMOVED_WORD: Color = Color::Indexed(88);
const LIGHT_ADDED: Color = Color::Indexed(194);
const LIGHT_ADDED_WORD: Color = Color::Indexed(157);
const LIGHT_CODE: Color = Color::Indexed(255);
const LIGHT_REMOVED: Color = Color::Indexed(224);
const LIGHT_REMOVED_WORD: Color = Color::Indexed(217);

/// The styles of highlight names no role tells apart from their neighbours.
const DARK_SYNTAX: &[(&str, Style)] = &[
    ("attribute", Style::new().fg(DARK_PROPERTY)),
    ("constant", Style::new().fg(MAGENTA)),
    ("function", Style::new().fg(DARK_FUNCTION)),
    ("property", Style::new().fg(DARK_PROPERTY)),
];
const LIGHT_SYNTAX: &[(&str, Style)] = &[
    ("attribute", Style::new().fg(LIGHT_PROPERTY)),
    ("constant", Style::new().fg(LIGHT_CONSTANT)),
    ("function", Style::new().fg(LIGHT_FUNCTION)),
    ("property", Style::new().fg(LIGHT_PROPERTY)),
];

/// What each role gains in a theme without colours, where only a colour told
/// it apart. A diff's lines keep their signs instead.
const COLORLESS_MARKS: &[(Role, Style)] = &[
    (Role::Accent, Style::new().with(Attributes::BOLD)),
    (
        Role::AddedWord,
        Style::new().underlined(UnderlineStyle::Single),
    ),
    (Role::Disabled, Style::new().with(Attributes::DIM)),
    (Role::Error, Style::new().with(Attributes::BOLD)),
    (Role::Link, Style::new().underlined(UnderlineStyle::Single)),
    (Role::Placeholder, Style::new().with(Attributes::DIM)),
    (
        Role::RemovedWord,
        Style::new().underlined(UnderlineStyle::Single),
    ),
    (Role::Selection, Style::new().with(Attributes::REVERSED)),
    (Role::Warning, Style::new().with(Attributes::BOLD)),
];

// ========================================================================
// Data Structures
// ========================================================================

/// The styles and spinner frames every widget draws with. Start from a
/// preset and change it with [`Theme::with_style`] and
/// [`Theme::with_spinner`], or read one from a file with [`Theme::parse`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Theme {
    /// The style of each [`Role::Custom`] the app has set.
    custom: BTreeMap<Cow<'static, str>, Style>,
    /// The frames a spinner cycles through.
    spinner: SpinnerFrames,
    /// The style of each role.
    styles: RoleStyles,
    /// The preset's style of some highlight names, under the app's own.
    syntax: &'static [(&'static str, Style)],
}

/// The frames of a spinner, borrowed from a preset or owned.
type SpinnerFrames = Cow<'static, [Cow<'static, str>]>;

/// One [`Style`] per built-in [`Role`]; a [`Role::Custom`] lives in the
/// [`Theme`] instead.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct RoleStyles {
    /// [`Role::Accent`].
    pub accent: Style,
    /// [`Role::Added`].
    pub added: Style,
    /// [`Role::AddedWord`].
    pub added_word: Style,
    /// [`Role::Border`].
    pub border: Style,
    /// [`Role::CodeBlock`].
    pub code_block: Style,
    /// [`Role::Dim`].
    pub dim: Style,
    /// [`Role::Disabled`].
    pub disabled: Style,
    /// [`Role::Error`].
    pub error: Style,
    /// [`Role::Info`].
    pub info: Style,
    /// [`Role::Link`].
    pub link: Style,
    /// [`Role::Placeholder`].
    pub placeholder: Style,
    /// [`Role::Removed`].
    pub removed: Style,
    /// [`Role::RemovedWord`].
    pub removed_word: Style,
    /// [`Role::Selection`].
    pub selection: Style,
    /// [`Role::Success`].
    pub success: Style,
    /// [`Role::Text`].
    pub text: Style,
    /// [`Role::Title`].
    pub title: Style,
    /// [`Role::Warning`].
    pub warning: Style,
}

/// What a piece of a widget is, for choosing its style.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum Role {
    /// What draws the eye: a match, the cursor row, a key hint.
    Accent,
    /// Lines a diff adds, laid under their text.
    Added,
    /// The words changed in a line a diff adds.
    AddedWord,
    /// Borders and rules.
    Border,
    /// What framed code sits on, laid under its own styles.
    CodeBlock,
    /// A part the app names itself, as `Role::Custom("chat.prompt")`, set
    /// with [`Theme::with_style`]; drawn as [`Role::Text`] until set.
    Custom(&'static str),
    /// De-emphasized text.
    Dim,
    /// Controls that cannot be used now: a disabled button or menu item.
    Disabled,
    /// Errors.
    Error,
    /// Neutral notices, neither good nor bad news.
    Info,
    /// Hyperlinks.
    Link,
    /// Hint text standing in for an empty field's value.
    Placeholder,
    /// Lines a diff removes, laid under their text.
    Removed,
    /// The words changed in a line a diff removes.
    RemovedWord,
    /// Selected text and rows, laid over their own style.
    Selection,
    /// Good news: a passed check, a finished task.
    Success,
    /// Body text.
    Text,
    /// Titles.
    Title,
    /// Warnings.
    Warning,
}

// ========================================================================
// Theme Implementations
// ========================================================================

impl Theme {
    /// The preset for a dark terminal background.
    pub const fn dark() -> Self {
        Self {
            custom: BTreeMap::new(),
            spinner: Cow::Borrowed(BRAILLE_SPINNER),
            styles: RoleStyles {
                accent: Style::new().fg(CYAN).with(Attributes::BOLD),
                added: Style::new().bg(DARK_ADDED),
                added_word: Style::new().bg(DARK_ADDED_WORD).with(Attributes::BOLD),
                border: Style::new().fg(GREY),
                code_block: Style::new().bg(DARK_CODE),
                dim: Style::new().with(Attributes::DIM),
                disabled: Style::new().fg(GREY),
                error: Style::new().fg(RED),
                info: Style::new().fg(CYAN),
                link: Style::new().fg(CYAN).underlined(UnderlineStyle::Single),
                placeholder: Style::new().fg(GREY).with(Attributes::ITALIC),
                removed: Style::new().bg(DARK_REMOVED),
                removed_word: Style::new().bg(DARK_REMOVED_WORD).with(Attributes::BOLD),
                selection: Style::new().bg(DARK_SELECTION),
                success: Style::new().fg(GREEN),
                text: Style::new(),
                title: Style::new().with(Attributes::BOLD),
                warning: Style::new().fg(YELLOW),
            },
            syntax: DARK_SYNTAX,
        }
    }

    /// The preset for a light terminal background.
    pub const fn light() -> Self {
        Self {
            custom: BTreeMap::new(),
            spinner: Cow::Borrowed(BRAILLE_SPINNER),
            styles: RoleStyles {
                accent: Style::new().fg(BLUE).with(Attributes::BOLD),
                added: Style::new().bg(LIGHT_ADDED),
                added_word: Style::new().bg(LIGHT_ADDED_WORD).with(Attributes::BOLD),
                border: Style::new().fg(GREY),
                code_block: Style::new().bg(LIGHT_CODE),
                dim: Style::new().with(Attributes::DIM),
                disabled: Style::new().fg(GREY),
                error: Style::new().fg(RED),
                info: Style::new().fg(BLUE),
                link: Style::new().fg(BLUE).underlined(UnderlineStyle::Single),
                placeholder: Style::new().fg(GREY).with(Attributes::ITALIC),
                removed: Style::new().bg(LIGHT_REMOVED),
                removed_word: Style::new().bg(LIGHT_REMOVED_WORD).with(Attributes::BOLD),
                selection: Style::new().bg(LIGHT_SELECTION),
                success: Style::new().fg(LIGHT_SUCCESS),
                text: Style::new(),
                title: Style::new().with(Attributes::BOLD),
                warning: Style::new().fg(LIGHT_WARNING),
            },
            syntax: LIGHT_SYNTAX,
        }
    }

    /// The preset that reads on `background`: [`Theme::light`] on a light
    /// one, else [`Theme::dark`], an unknown one included.
    pub fn for_background(background: Option<Rgb>) -> Self {
        match background.is_some_and(Rgb::is_light) {
            true => Self::light(),
            false => Self::dark(),
        }
    }

    /// The frames a spinner cycles through.
    pub fn spinner(&self) -> &[Cow<'static, str>] {
        &self.spinner
    }

    /// The style of every role.
    pub const fn styles(&self) -> &RoleStyles {
        &self.styles
    }

    /// This theme with `frames` for its spinner.
    #[must_use]
    pub fn with_spinner<F>(mut self, frames: impl IntoIterator<Item = F>) -> Self
    where
        F: Into<Cow<'static, str>>,
    {
        self.spinner = frames.into_iter().map(Into::into).collect();
        self
    }

    /// This theme drawing `role` in `style`, custom roles included.
    #[must_use]
    pub fn with_style(mut self, role: Role, style: Style) -> Self {
        match (role, self.styles.get_mut(role)) {
            (_, Some(slot)) => *slot = style,
            (Role::Custom(name), None) => {
                self.custom.insert(Cow::Borrowed(name), style);
            }
            (_, None) => {}
        }
        self
    }

    /// This theme drawing the custom role `name` in `style`, for a name only
    /// known at runtime.
    #[must_use]
    pub(super) fn with_custom_style(mut self, name: Cow<'static, str>, style: Style) -> Self {
        self.custom.insert(name, style);
        self
    }

    /// This theme with `styles` for every role. Highlighted code then draws
    /// in these roles alone, without the preset's own colours.
    #[must_use]
    pub fn with_styles(mut self, styles: RoleStyles) -> Self {
        self.styles = styles;
        self.syntax = &[];
        self
    }

    /// This theme without colours, its roles told apart by attributes and
    /// underlines: selected text is reversed, errors are bold. The runtime
    /// draws in it when the terminal shows no colours.
    #[must_use]
    pub fn without_color(mut self) -> Self {
        self.syntax = &[];
        for style in self.custom.values_mut() {
            *style = style.without_color();
        }
        self.styles = self.styles.without_color();
        for (role, mark) in COLORLESS_MARKS {
            if let Some(style) = self.styles.get_mut(*role) {
                *style = style.patch(*mark);
            }
        }
        self
    }

    /// The style of `role`; an unset [`Role::Custom`] answers
    /// [`Role::Text`].
    pub fn style(&self, role: Role) -> Style {
        let style = match role {
            Role::Custom(name) => self.custom.get(name),
            _ => self.styles.get(role),
        };
        style.copied().unwrap_or(self.styles.text)
    }

    /// The style set for the custom role `name`, or `None` when it is unset,
    /// for a part that falls back to a style of its own choosing.
    pub fn custom_style(&self, name: &str) -> Option<Style> {
        self.custom.get(name).copied()
    }

    /// The custom roles set whose names start with `prefix`, without it.
    #[cfg(feature = "syntax-core")]
    pub(crate) fn custom_styles_under(
        &self,
        prefix: &'static str,
    ) -> impl Iterator<Item = (&str, Style)> {
        let roles = self.custom.iter();
        roles.filter_map(move |(name, style)| Some((name.strip_prefix(prefix)?, *style)))
    }

    /// The preset's style of the highlight `name`, if it has one.
    #[cfg(feature = "syntax-core")]
    pub(crate) fn preset_syntax_style(&self, name: &str) -> Option<Style> {
        let (_, style) = self.syntax.iter().find(|(known, _)| *known == name)?;
        Some(*style)
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::dark()
    }
}

// ========================================================================
// RoleStyles Implementations
// ========================================================================

impl RoleStyles {
    /// These styles with no colours.
    const fn without_color(self) -> Self {
        Self {
            accent: self.accent.without_color(),
            added: self.added.without_color(),
            added_word: self.added_word.without_color(),
            border: self.border.without_color(),
            code_block: self.code_block.without_color(),
            dim: self.dim.without_color(),
            disabled: self.disabled.without_color(),
            error: self.error.without_color(),
            info: self.info.without_color(),
            link: self.link.without_color(),
            placeholder: self.placeholder.without_color(),
            removed: self.removed.without_color(),
            removed_word: self.removed_word.without_color(),
            selection: self.selection.without_color(),
            success: self.success.without_color(),
            text: self.text.without_color(),
            title: self.title.without_color(),
            warning: self.warning.without_color(),
        }
    }

    /// The style of `role`, or `None` for a [`Role::Custom`], which the
    /// [`Theme`] holds.
    pub const fn get(&self, role: Role) -> Option<&Style> {
        let style = match role {
            Role::Accent => &self.accent,
            Role::Added => &self.added,
            Role::AddedWord => &self.added_word,
            Role::Border => &self.border,
            Role::CodeBlock => &self.code_block,
            Role::Dim => &self.dim,
            Role::Disabled => &self.disabled,
            Role::Error => &self.error,
            Role::Info => &self.info,
            Role::Link => &self.link,
            Role::Placeholder => &self.placeholder,
            Role::Removed => &self.removed,
            Role::RemovedWord => &self.removed_word,
            Role::Selection => &self.selection,
            Role::Success => &self.success,
            Role::Text => &self.text,
            Role::Title => &self.title,
            Role::Warning => &self.warning,
            Role::Custom(_) => return None,
        };
        Some(style)
    }

    /// The style of `role`, to change, or `None` for a [`Role::Custom`],
    /// which the [`Theme`] holds.
    pub const fn get_mut(&mut self, role: Role) -> Option<&mut Style> {
        let style = match role {
            Role::Accent => &mut self.accent,
            Role::Added => &mut self.added,
            Role::AddedWord => &mut self.added_word,
            Role::Border => &mut self.border,
            Role::CodeBlock => &mut self.code_block,
            Role::Dim => &mut self.dim,
            Role::Disabled => &mut self.disabled,
            Role::Error => &mut self.error,
            Role::Info => &mut self.info,
            Role::Link => &mut self.link,
            Role::Placeholder => &mut self.placeholder,
            Role::Removed => &mut self.removed,
            Role::RemovedWord => &mut self.removed_word,
            Role::Selection => &mut self.selection,
            Role::Success => &mut self.success,
            Role::Text => &mut self.text,
            Role::Title => &mut self.title,
            Role::Warning => &mut self.warning,
            Role::Custom(_) => return None,
        };
        Some(style)
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_with_style_changes_only_its_role() {
        let warm = Style::new().fg(RED);
        let theme = Theme::dark().with_style(Role::Accent, warm);
        assert_eq!(theme.style(Role::Accent), warm);
        assert_eq!(theme.style(Role::Error), Theme::dark().style(Role::Error));
    }

    #[test]
    fn test_theme_without_color_still_shows_the_selection_and_custom_attributes() {
        let prompt = Style::new().fg(RED).bg(BLUE).with(Attributes::ITALIC);
        let theme = Theme::named("nord")
            .unwrap()
            .with_style(Role::Custom("chat.prompt"), prompt)
            .without_color();
        let reversed = Style::new().with(Attributes::REVERSED);
        assert_eq!(theme.style(Role::Selection), reversed);
        assert_eq!(theme.style(Role::Text), Style::new());
        let italic = Style::new().with(Attributes::ITALIC);
        assert_eq!(theme.style(Role::Custom("chat.prompt")), italic);
    }

    #[test]
    fn test_spinner_frames_built_at_runtime_replace_the_preset() {
        let frames = vec![String::from("-"), String::from("+")];
        let theme = Theme::light().with_spinner(frames);
        assert_eq!(theme.spinner(), ["-", "+"]);
    }

    #[test]
    fn test_new_roles_return_their_preset_styles() {
        let dark = Theme::dark();
        assert_eq!(dark.style(Role::Success), Style::new().fg(GREEN));
        assert_eq!(dark.style(Role::Info), Style::new().fg(CYAN));
        assert_eq!(dark.style(Role::Disabled), Style::new().fg(GREY));
        let light = Theme::light();
        let link = Style::new().fg(BLUE).underlined(UnderlineStyle::Single);
        assert_eq!(light.style(Role::Link), link);
        let hint = Style::new().fg(GREY).with(Attributes::ITALIC);
        assert_eq!(light.style(Role::Placeholder), hint);
    }

    #[test]
    fn test_custom_role_takes_its_style_and_falls_back_to_text_unset() {
        let added = Style::new().fg(GREEN);
        let text = Style::new().with(Attributes::ITALIC);
        let theme = Theme::dark()
            .with_style(Role::Text, text)
            .with_style(Role::Custom("diff.added"), added);
        assert_eq!(theme.style(Role::Custom("diff.added")), added);
        assert_eq!(theme.style(Role::Custom("diff.removed")), text);
        assert_eq!(
            theme.styles(),
            Theme::dark().with_style(Role::Text, text).styles()
        );
    }
}
