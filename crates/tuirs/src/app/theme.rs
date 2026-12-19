//! [`Theme`]: one [`Style`] per semantic [`Role`], and the spinner's
//! frames, with dark and light presets. Widgets ask for a role, never for
//! a colour, so a theme change restyles every widget at once.

use tuirs_core::style::{Attributes, Color, Style};

// ========================================================================
// Constants
// ========================================================================

/// The braille spinner both presets use.
const BRAILLE_SPINNER: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

/// The named ANSI colours the presets use.
const RED: Color = Color::Indexed(1);
const YELLOW: Color = Color::Indexed(3);
const BLUE: Color = Color::Indexed(4);
const CYAN: Color = Color::Indexed(6);
const GREY: Color = Color::Indexed(8);
const DARK_SELECTION: Color = Color::Indexed(238);
const LIGHT_SELECTION: Color = Color::Indexed(252);

// ========================================================================
// Data Structures
// ========================================================================

/// The styles and spinner frames every widget draws with.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Theme {
    /// The frames a spinner cycles through.
    pub spinner: &'static [&'static str],
    /// The style of each role.
    pub styles: RoleStyles,
}

/// One [`Style`] per [`Role`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RoleStyles {
    /// [`Role::Accent`].
    pub accent: Style,
    /// [`Role::Border`].
    pub border: Style,
    /// [`Role::Dim`].
    pub dim: Style,
    /// [`Role::Error`].
    pub error: Style,
    /// [`Role::Selection`].
    pub selection: Style,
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
    /// Borders and rules.
    Border,
    /// De-emphasized text.
    Dim,
    /// Errors.
    Error,
    /// Selected text and rows, laid over their own style.
    Selection,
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
            spinner: BRAILLE_SPINNER,
            styles: RoleStyles {
                accent: Style::new().fg(CYAN).with(Attributes::BOLD),
                border: Style::new().fg(GREY),
                dim: Style::new().with(Attributes::DIM),
                error: Style::new().fg(RED),
                selection: Style::new().bg(DARK_SELECTION),
                text: Style::new(),
                title: Style::new().with(Attributes::BOLD),
                warning: Style::new().fg(YELLOW),
            },
        }
    }

    /// The preset for a light terminal background.
    pub const fn light() -> Self {
        Self {
            spinner: BRAILLE_SPINNER,
            styles: RoleStyles {
                accent: Style::new().fg(BLUE).with(Attributes::BOLD),
                border: Style::new().fg(GREY),
                dim: Style::new().with(Attributes::DIM),
                error: Style::new().fg(RED),
                selection: Style::new().bg(LIGHT_SELECTION),
                text: Style::new(),
                title: Style::new().with(Attributes::BOLD),
                warning: Style::new().fg(YELLOW),
            },
        }
    }

    /// The style of `role`.
    pub const fn style(&self, role: Role) -> Style {
        match role {
            Role::Accent => self.styles.accent,
            Role::Border => self.styles.border,
            Role::Dim => self.styles.dim,
            Role::Error => self.styles.error,
            Role::Selection => self.styles.selection,
            Role::Text => self.styles.text,
            Role::Title => self.styles.title,
            Role::Warning => self.styles.warning,
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::dark()
    }
}
