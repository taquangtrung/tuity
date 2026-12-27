//! What the parts of rendered Markdown share: roles, the rule character, and
//! helpers for runs of spans.

use crate::style::{Role, Style, Theme};
use crate::text::Span;

// ========================================================================
// Constants
// ========================================================================

/// The character a thematic break and a table's header rule are drawn in.
pub(super) const RULE: char = '─';

/// The role of code, inline and in blocks.
pub(super) const CODE_ROLE: Role = Role::Info;

/// The role of headings and table headers.
pub(super) const HEADING_ROLE: Role = Role::Title;

/// The role of quote bars, code frames, thematic breaks, and table rules.
pub(super) const RULE_ROLE: Role = Role::Border;

/// The custom role a theme sets code frames apart from other rules with.
pub(super) const FRAME_PART: &str = "markdown.code_frame";

// ========================================================================
// Functions
// ========================================================================

/// The style of the custom role `part` in `theme`, or of `fallback` when the
/// theme leaves it unset.
pub(super) fn part_style(theme: &Theme, part: &str, fallback: Role) -> Style {
    theme
        .custom_style(part)
        .unwrap_or_else(|| theme.style(fallback))
}

/// The columns `spans` take side by side.
pub(super) fn spans_width(spans: &[Span]) -> usize {
    spans.iter().map(Span::width).sum()
}

/// Drops the whitespace at the end of `spans`, and spans left empty.
pub(super) fn trim_end(spans: &mut Vec<Span>) {
    while let Some(last) = spans.last_mut() {
        let trimmed = last.content.trim_end().len();
        if trimmed > 0 {
            last.content = last.content[..trimmed].to_owned().into();
            return;
        }
        spans.pop();
    }
}
