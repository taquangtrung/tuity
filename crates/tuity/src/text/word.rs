//! What a word is made of, for every part that selects, moves, or compares by
//! word, so they agree on where one ends.

/// Whether `c` is part of an identifier-like word: a letter, a digit, or an
/// underscore.
pub(crate) fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}
