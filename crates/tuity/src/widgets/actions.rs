//! The actions a stock widget's keys run, one enum per family of widgets,
//! bound to keys by a [`Keymap`](crate::key::Keymap): [`EditAction`] for
//! the editors, [`ListAction`] for the widgets choosing from a list,
//! [`ScrollAction`] for the transcript, and [`ActivateAction`] for the
//! widgets a key presses.

// ========================================================================
// Data Structures
// ========================================================================

/// What a key does in a [`TextField`](super::TextField) or a
/// [`TextArea`](super::TextArea). Motions extend the selection while the
/// region set by [`EditAction::SetMark`] is active; an action an editor has
/// no use for (a row move in a field) leaves the key unused.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum EditAction {
    /// Capitalizes from the caret to the end of the word.
    CapitalizeWord,
    /// Copies the selection to the kill ring and the clipboard.
    CopyRegion,
    /// Deletes the selection or the cluster before the caret.
    DeleteBackward,
    /// Deletes the selection or the cluster after the caret.
    DeleteForward,
    /// Leaves the region set by [`EditAction::SetMark`].
    DropRegion,
    /// Swaps the caret and the other end of the selection.
    ExchangeMark,
    /// Kills from the caret to the end of the line.
    KillToEnd,
    /// Kills from the start of the line to the caret.
    KillToStart,
    /// Kills the word before the caret.
    KillWordBackward,
    /// Kills the word after the caret.
    KillWordForward,
    /// Moves to the end of the line.
    LineEnd,
    /// Moves to the start of the line.
    LineStart,
    /// Lowercases from the caret to the end of the word.
    LowercaseWord,
    /// Moves one visual row down, in a text area.
    MoveDown,
    /// Moves one cluster left.
    MoveLeft,
    /// Moves one cluster right.
    MoveRight,
    /// Moves one visual row up, in a text area.
    MoveUp,
    /// Moves to the start of the word before the caret.
    MoveWordLeft,
    /// Moves to the end of the word after the caret.
    MoveWordRight,
    /// Breaks the line at the caret, in a text area.
    Newline,
    /// Makes again the last change undone.
    Redo,
    /// Selects the whole text.
    SelectAll,
    /// Extends the selection one visual row down, in a text area.
    SelectDown,
    /// Extends the selection one cluster left.
    SelectLeft,
    /// Extends the selection to the end of the line.
    SelectLineEnd,
    /// Extends the selection to the start of the line.
    SelectLineStart,
    /// Extends the selection one cluster right.
    SelectRight,
    /// Extends the selection one visual row up, in a text area.
    SelectUp,
    /// Extends the selection to the start of the word before the caret.
    SelectWordLeft,
    /// Extends the selection to the end of the word after the caret.
    SelectWordRight,
    /// Sets the mark at the caret, so motions select until an edit.
    SetMark,
    /// Reports the text as submitted.
    Submit,
    /// Swaps the characters around the caret.
    TransposeChars,
    /// Swaps the words around the caret.
    TransposeWords,
    /// Takes the text back to before the last change.
    Undo,
    /// Uppercases from the caret to the end of the word.
    UppercaseWord,
    /// Inserts the last kill.
    Yank,
    /// Replaces what was just yanked with the kill before it.
    YankPop,
}

/// What a key does in a widget choosing from a list: a
/// [`Picker`](super::Picker), a [`List`](super::List), a
/// [`Table`](super::Table), an open [`Select`](super::Select), or a
/// [`ContextMenu`](super::ContextMenu).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum ListAction {
    /// Gives up the choice: the picker cancels, the select closes, the
    /// menu is dismissed.
    Cancel,
    /// Chooses the item under the cursor.
    Choose,
    /// Moves the cursor one item down.
    Down,
    /// Moves the cursor to the last item.
    End,
    /// Moves the cursor to the first item.
    Home,
    /// Moves the cursor one page down.
    PageDown,
    /// Moves the cursor one page up.
    PageUp,
    /// Moves the cursor one item up.
    Up,
}

/// What a key does in a [`Transcript`](super::Transcript) with the
/// keyboard.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum ScrollAction {
    /// Scrolls to the bottom, sticking there as blocks arrive.
    Bottom,
    /// Drops the selection; the key is left unused when there is none.
    ClearSelection,
    /// Copies the selection to the clipboard; the key is left unused when
    /// there is none.
    Copy,
    /// Shows the next match of the search; the key is left unused when
    /// nothing is searched for.
    FindNext,
    /// Shows the match before; the key is left unused when nothing is
    /// searched for.
    FindPrevious,
    /// Scrolls one row down.
    LineDown,
    /// Scrolls one row up.
    LineUp,
    /// Scrolls one page down.
    PageDown,
    /// Scrolls one page up.
    PageUp,
    /// Unfolds the folded blocks in view, or folds them all when none is;
    /// the key is left unused when no block in view folds.
    ToggleFolds,
    /// Scrolls to the top.
    Top,
}

/// What a key does in a widget pressed as a whole: a
/// [`Button`](super::Button), a [`Checkbox`](super::Checkbox), or a closed
/// [`Select`](super::Select).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum ActivateAction {
    /// Presses the button, toggles the checkbox, or opens the select.
    Activate,
}
