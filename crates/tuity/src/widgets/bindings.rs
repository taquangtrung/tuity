//! [`Bindings`]: the keymap a stock widget runs, the app's or its own, and
//! the sequence of keys begun on it.

use std::sync::Arc;

use crate::key::{Key, KeyPress, Keymap, PendingKeys};

// ========================================================================
// Data Structures
// ========================================================================

/// A widget's keymap and the keys of a sequence pressed on it so far.
#[derive(Clone, Debug)]
pub(super) struct Bindings<A> {
    /// The app's keymap, or `None` for the widget's default.
    keymap: Option<Arc<Keymap<A>>>,
    /// The keys of a sequence begun and not yet finished.
    pending: PendingKeys,
}

// ========================================================================
// Bindings Implementations
// ========================================================================

impl<A: Copy + Eq> Bindings<A> {
    /// The widget's default keymap, nothing pending.
    pub(super) fn new() -> Self {
        Self {
            keymap: None,
            pending: PendingKeys::new(),
        }
    }

    /// Runs `keymap` from now on, or the widget's default when `None`; a
    /// keymap binding differently than before forgets the sequence begun.
    /// A keymap built afresh with the same bindings, as by a view rebuilt
    /// before every key, keeps it, at the cost of comparing the two; the
    /// same `Arc` is told apart by its pointer alone.
    pub(super) fn set(&mut self, keymap: Option<Arc<Keymap<A>>>) {
        let same = match (&self.keymap, &keymap) {
            (Some(before), Some(after)) => Arc::ptr_eq(before, after) || before == after,
            (None, None) => true,
            (Some(_), None) | (None, Some(_)) => false,
        };
        if !same {
            self.pending.clear();
        }
        self.keymap = keymap;
    }

    /// Forgets the sequence begun when the widget loses the keyboard, so a
    /// key pressed on its return does not finish a sequence begun before.
    pub(super) fn set_focused(&mut self, focused: bool) {
        if !focused {
            self.pending.clear();
        }
    }

    /// Forgets the sequence begun.
    pub(super) fn clear(&mut self) {
        self.pending.clear();
    }

    /// Ends the sequence begun, handing back its keys, first pressed first,
    /// for the widget to treat as keys bound to nothing.
    pub(super) fn take_pending(&mut self) -> Vec<Key> {
        let keys = self.pending.keys().to_vec();
        self.pending.clear();
        keys
    }

    /// The app's keymap, or `default` when there is none.
    pub(super) fn keymap<'a>(&'a self, default: &'a Keymap<A>) -> &'a Keymap<A> {
        self.keymap.as_deref().unwrap_or(default)
    }

    /// Feeds `key` through the app's keymap, or `default` when there is
    /// none, after the keys pending, as [`PendingKeys::press`] does.
    pub(super) fn press(&mut self, default: &Keymap<A>, key: Key) -> KeyPress<A> {
        let keymap = self.keymap.as_deref().unwrap_or(default);
        self.pending.press(keymap, key)
    }
}
