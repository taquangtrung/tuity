//! TeX math shown in plain characters, as far as they go.

// ========================================================================
// Constants
// ========================================================================

/// The digits raised, in order from 0.
const RAISED_DIGITS: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];

// ========================================================================
// Functions
// ========================================================================

/// `c` raised, if it has such a form.
pub(super) fn superscript(c: char) -> Option<char> {
    let digit = c.to_digit(10)?;
    RAISED_DIGITS.get(digit as usize).copied()
}
