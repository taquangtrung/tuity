//! [`Keymap`]: which [`Key`], or sequence of keys such as `g g` or
//! `C-x C-s`, runs which action of a widget. Each stock widget names its
//! actions in an enum of its own and ships a keymap that binds today's
//! keys; an app rebinds, unbinds, or adds keys on a copy and hands it to the
//! widget.
//!
//! A widget feeds each key it is given through its [`PendingKeys`], which
//! remembers the start of a sequence until the sequence completes or fails.

use std::collections::HashMap;
use std::mem;

use super::{Key, KeyCode, KeySequence, Mods, NotationError, parse_sequence};

// ========================================================================
// Data Structures
// ========================================================================

/// The keys and sequences of keys bound to actions of type `A`, one action
/// per binding. A key bound to nothing is not the widget's: it reports the
/// key unused, so the app can take it.
///
/// A key is either a binding of its own or the first key of sequences,
/// never both: binding `g g` unbinds `g`, and binding `g` unbinds `g g`
/// and every other sequence starting with `g`. So a key is never left
/// waiting to tell a binding from a longer one, and no timer is needed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Keymap<A> {
    /// What each key runs, or the sequences it starts.
    bindings: HashMap<Key, Binding<A>>,
}

/// What a key bound in a [`Keymap`] does.
#[derive(Clone, Debug, Eq, PartialEq)]
enum Binding<A> {
    /// Runs an action.
    Action(A),
    /// Starts sequences: the keys after it, as a keymap of their own.
    Prefix(Keymap<A>),
}

/// What a key comes to after the keys pending before it, as
/// [`Keymap::resolve`] answers.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Resolution<A> {
    /// Escape, bound to nothing after the pending keys, gave the sequence
    /// up; the key is spent.
    Cancelled,
    /// The keys complete a binding to this action.
    Matched(A),
    /// The keys are bound to nothing and begin no binding.
    NoMatch,
    /// The keys begin a sequence; the next key decides it.
    Pending,
}

/// The keys of a sequence begun and not yet finished: the state a widget
/// holds between keys to run a [`Keymap`] of sequences.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq)]
pub struct PendingKeys {
    /// The keys pressed so far, first pressed first.
    keys: Vec<Key>,
}

/// What [`PendingKeys::press`] made of a key.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub struct KeyPress<A> {
    /// The pending keys the key did not continue, first pressed first, for
    /// the widget to treat as keys bound to nothing (an editor types them);
    /// empty unless a sequence failed.
    pub abandoned: Vec<Key>,
    /// What the key comes to: after the pending keys, or on its own when it
    /// abandoned them.
    pub resolution: Resolution<A>,
}

// ========================================================================
// Keymap Implementations
// ========================================================================

impl<A: Copy + Eq> Keymap<A> {
    /// A keymap binding no key.
    pub fn new() -> Self {
        Self {
            bindings: HashMap::new(),
        }
    }

    /// The action `key` runs on its own, or `None` when it is bound to
    /// nothing or begins sequences.
    pub fn action(&self, key: Key) -> Option<A> {
        match self.bindings.get(&key) {
            Some(Binding::Action(action)) => Some(*action),
            Some(Binding::Prefix(_)) | None => None,
        }
    }

    /// The single keys bound to `action`, in no particular order; the
    /// sequences bound to it are left out, as [`Keymap::sequences`] lists
    /// them.
    pub fn keys(&self, action: A) -> impl Iterator<Item = Key> + '_ {
        self.bindings
            .iter()
            .filter(move |(_, bound)| **bound == Binding::Action(action))
            .map(|(key, _)| *key)
    }

    /// Every key and sequence of keys bound to `action`, a single key as a
    /// sequence of one, in no particular order.
    pub fn sequences(&self, action: A) -> impl Iterator<Item = KeySequence> + use<A> {
        let mut found = Vec::new();
        self.collect_sequences(action, &mut Vec::new(), &mut found);
        found.into_iter()
    }

    /// What `key` comes to when pressed after `pending`, the keys of a
    /// sequence begun before it: a match, the start of a longer sequence,
    /// nothing, or, for an Escape bound to nothing after a non-empty
    /// `pending`, the sequence given up.
    pub fn resolve(&self, pending: &[Key], key: Key) -> Resolution<A> {
        let mut node = self;
        for earlier in pending {
            match node.bindings.get(earlier) {
                Some(Binding::Prefix(inner)) => node = inner,
                Some(Binding::Action(_)) | None => return Resolution::NoMatch,
            }
        }
        match node.bindings.get(&key) {
            Some(Binding::Action(action)) => Resolution::Matched(*action),
            Some(Binding::Prefix(_)) => Resolution::Pending,
            None if !pending.is_empty() && key == cancel_key() => Resolution::Cancelled,
            None => Resolution::NoMatch,
        }
    }

    /// Binds `key` to `action`, alongside any other key bound to it, and
    /// unbinds the sequences `key` began; the action `key` ran before, if
    /// any.
    pub fn bind(&mut self, key: Key, action: A) -> Option<A> {
        match self.bindings.insert(key, Binding::Action(action)) {
            Some(Binding::Action(before)) => Some(before),
            Some(Binding::Prefix(_)) | None => None,
        }
    }

    /// Binds the keys of `sequence`, pressed in order, to `action`. Any
    /// binding of a key the sequence starts with is unbound, and so are the
    /// longer sequences starting with all of it; the action of the sequence,
    /// or of the key it starts with that it unbound, if any. An empty
    /// sequence binds nothing.
    pub fn bind_sequence(&mut self, sequence: &KeySequence, action: A) -> Option<A> {
        self.bind_keys(sequence.keys(), action)
    }

    /// Binds the key or sequence written `notation` (`C-k`, `<c-k>`,
    /// `S-<tab>`, `g g`, `C-x C-s`) to `action`, as [`Keymap::bind_sequence`]
    /// does; an error when the notation does not read as keys.
    pub fn bind_notation(&mut self, notation: &str, action: A) -> Result<Option<A>, NotationError> {
        Ok(self.bind_sequence(&parse_sequence(notation)?, action))
    }

    /// Binds `key` to `action` and unbinds every other key and sequence
    /// bound to it, so the action moves to `key`.
    pub fn rebind(&mut self, key: Key, action: A) {
        self.unbind_action(action);
        self.bind(key, action);
    }

    /// Moves `action` to the key or sequence written `notation`, as
    /// [`Keymap::rebind`] does; an error when the notation does not read as
    /// keys.
    pub fn rebind_notation(&mut self, notation: &str, action: A) -> Result<(), NotationError> {
        let sequence = parse_sequence(notation)?;
        self.unbind_action(action);
        self.bind_sequence(&sequence, action);
        Ok(())
    }

    /// Unbinds `key`, so the widget leaves it unused, along with every
    /// sequence it began; the action it ran, if any.
    pub fn unbind(&mut self, key: Key) -> Option<A> {
        match self.bindings.remove(&key) {
            Some(Binding::Action(action)) => Some(action),
            Some(Binding::Prefix(_)) | None => None,
        }
    }

    /// Unbinds the key or sequence written `notation`, as
    /// [`Keymap::unbind`] does for a key; an error when the notation does
    /// not read as keys.
    pub fn unbind_notation(&mut self, notation: &str) -> Result<Option<A>, NotationError> {
        Ok(self.unbind_keys(parse_sequence(notation)?.keys()))
    }

    /// Binds `keys` to `action`, displacing what conflicts with it, as
    /// [`Keymap::bind_sequence`] describes.
    fn bind_keys(&mut self, keys: &[Key], action: A) -> Option<A> {
        let [first, rest @ ..] = keys else {
            return None;
        };
        if rest.is_empty() {
            return self.bind(*first, action);
        }
        let (displaced, mut inner) = match self.bindings.remove(first) {
            Some(Binding::Action(before)) => (Some(before), Self::new()),
            Some(Binding::Prefix(inner)) => (None, inner),
            None => (None, Self::new()),
        };
        let replaced = inner.bind_keys(rest, action);
        self.bindings.insert(*first, Binding::Prefix(inner));
        displaced.or(replaced)
    }

    /// Unbinds the sequence `keys` and every longer one starting with it,
    /// dropping the prefixes left starting nothing; the action `keys` ran,
    /// if any.
    fn unbind_keys(&mut self, keys: &[Key]) -> Option<A> {
        let [first, rest @ ..] = keys else {
            return None;
        };
        if rest.is_empty() {
            return self.unbind(*first);
        }
        let Some(Binding::Prefix(inner)) = self.bindings.get_mut(first) else {
            return None;
        };
        let unbound = inner.unbind_keys(rest);
        if inner.bindings.is_empty() {
            self.bindings.remove(first);
        }
        unbound
    }

    /// Pushes onto `found` each sequence bound to `action` in this keymap,
    /// after `prefix`, the keys leading to it.
    fn collect_sequences(&self, action: A, prefix: &mut Vec<Key>, found: &mut Vec<KeySequence>) {
        for (key, bound) in &self.bindings {
            prefix.push(*key);
            match bound {
                Binding::Action(bound) if *bound == action => {
                    found.push(KeySequence::new(prefix.clone()));
                }
                Binding::Action(_) => {}
                Binding::Prefix(inner) => inner.collect_sequences(action, prefix, found),
            }
            prefix.pop();
        }
    }

    /// Unbinds every key and sequence bound to `action`, dropping the
    /// prefixes left starting nothing.
    fn unbind_action(&mut self, action: A) {
        self.bindings.retain(|_, bound| match bound {
            Binding::Action(bound) => *bound != action,
            Binding::Prefix(inner) => {
                inner.unbind_action(action);
                !inner.bindings.is_empty()
            }
        });
    }
}

impl<A: Copy + Eq> Default for Keymap<A> {
    fn default() -> Self {
        Self::new()
    }
}

impl<A: Copy + Eq> FromIterator<(Key, A)> for Keymap<A> {
    fn from_iter<I: IntoIterator<Item = (Key, A)>>(bindings: I) -> Self {
        Self {
            bindings: bindings
                .into_iter()
                .map(|(key, action)| (key, Binding::Action(action)))
                .collect(),
        }
    }
}

// ========================================================================
// PendingKeys Implementations
// ========================================================================

impl PendingKeys {
    /// No keys pending.
    pub fn new() -> Self {
        Self::default()
    }

    /// The keys of the sequence begun, first pressed first.
    pub fn keys(&self) -> &[Key] {
        &self.keys
    }

    /// Whether no sequence is begun.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// Forgets the sequence begun, as when the keymap changes.
    pub fn clear(&mut self) {
        self.keys.clear();
    }

    /// Feeds `key` to `keymap` after the pending keys. A key beginning or
    /// continuing a sequence is kept pending; a match or a cancel ends the
    /// sequence. A key bound to nothing after the pending keys abandons
    /// them and is resolved again on its own.
    pub fn press<A: Copy + Eq>(&mut self, keymap: &Keymap<A>, key: Key) -> KeyPress<A> {
        let mut abandoned = Vec::new();
        let mut resolution = keymap.resolve(&self.keys, key);
        if resolution == Resolution::NoMatch && !self.keys.is_empty() {
            abandoned = mem::take(&mut self.keys);
            resolution = keymap.resolve(&[], key);
        }
        match resolution {
            Resolution::Pending => self.keys.push(key),
            Resolution::Cancelled | Resolution::Matched(_) => self.keys.clear(),
            Resolution::NoMatch => {}
        }
        KeyPress {
            abandoned,
            resolution,
        }
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The key that gives up a pending sequence when bound to nothing after
/// it: Escape.
fn cancel_key() -> Key {
    Key::new(KeyCode::Escape, Mods::NONE)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::key::{NotationReason, parse_key};

    use super::*;

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    enum Action {
        Kill,
        Save,
        Top,
        Yank,
    }

    fn key(notation: &str) -> Key {
        parse_key(notation).unwrap()
    }

    fn keys(notation: &str) -> Vec<Key> {
        parse_sequence(notation).unwrap().keys().to_vec()
    }

    #[test]
    fn test_both_notations_bind_the_same_key() {
        let mut keymap = Keymap::new();
        keymap.bind_notation("<c-k>", Action::Kill).unwrap();
        assert_eq!(
            keymap.action(Key::new(KeyCode::Char('k'), Mods::CTRL)),
            Some(Action::Kill)
        );
    }

    #[test]
    fn test_rebind_moves_the_action_off_its_other_keys() {
        let mut keymap: Keymap<Action> = [
            (key("C-k"), Action::Kill),
            (key("<del>"), Action::Kill),
            (key("C-y"), Action::Yank),
        ]
        .into_iter()
        .collect();
        keymap.bind_notation("C-x k", Action::Kill).unwrap();
        keymap.rebind_notation("M-k", Action::Kill).unwrap();
        assert_eq!(keymap.keys(Action::Kill).collect::<Vec<_>>(), [key("M-k")]);
        assert_eq!(keymap.action(key("C-k")), None);
        assert_eq!(keymap.action(key("C-y")), Some(Action::Yank));
        assert_eq!(keymap.resolve(&[], key("C-x")), Resolution::NoMatch);
    }

    #[test]
    fn test_sequences_lists_the_keys_and_sequences_of_an_action() {
        let mut keymap = Keymap::new();
        keymap.bind_notation("<home>", Action::Top).unwrap();
        keymap.bind_notation("g g", Action::Top).unwrap();
        keymap.bind_notation("g y", Action::Yank).unwrap();
        keymap.bind_notation("C-x C-t t", Action::Top).unwrap();
        let mut found: Vec<String> = keymap
            .sequences(Action::Top)
            .map(|sequence| sequence.to_string())
            .collect();
        found.sort();
        let mut expected = ["<home>", "g g", "C-x C-t t"]
            .map(|notation| parse_sequence(notation).unwrap().to_string());
        expected.sort();
        assert_eq!(found, expected);
        assert_eq!(
            keymap.keys(Action::Top).collect::<Vec<_>>(),
            [key("<home>")]
        );
    }

    #[test]
    fn test_unbind_frees_the_key_and_returns_its_action() {
        let mut keymap = Keymap::new();
        keymap.bind(key("C-k"), Action::Kill);
        assert_eq!(keymap.unbind_notation("C-k"), Ok(Some(Action::Kill)));
        assert_eq!(keymap.action(key("C-k")), None);
    }

    #[test]
    fn test_bad_notation_is_an_error_and_binds_nothing() {
        let mut keymap = Keymap::new();
        let error = keymap.bind_notation("C-", Action::Kill).unwrap_err();
        assert_eq!(error.reason, NotationReason::MissingKey);
        let error = keymap.bind_notation("g <nope>", Action::Kill).unwrap_err();
        assert_eq!(error.reason, NotationReason::UnknownName);
        assert_eq!(keymap, Keymap::new());
    }

    #[test]
    fn test_resolve_walks_a_sequence_to_its_action() {
        let mut keymap = Keymap::new();
        keymap.bind_notation("C-x C-s", Action::Save).unwrap();
        keymap.bind_notation("C-y", Action::Yank).unwrap();
        assert_eq!(keymap.resolve(&[], key("C-x")), Resolution::Pending);
        assert_eq!(
            keymap.resolve(&keys("C-x"), key("C-s")),
            Resolution::Matched(Action::Save)
        );
        assert_eq!(
            keymap.resolve(&keys("C-x"), key("C-y")),
            Resolution::NoMatch
        );
        assert_eq!(
            keymap.resolve(&keys("C-x"), key("<esc>")),
            Resolution::Cancelled
        );
        assert_eq!(keymap.resolve(&[], key("<esc>")), Resolution::NoMatch);
        assert_eq!(keymap.action(key("C-x")), None);
    }

    #[test]
    fn test_a_bound_escape_after_a_prefix_runs_its_sequence() {
        let mut keymap = Keymap::new();
        keymap.bind_notation("g <esc>", Action::Top).unwrap();
        assert_eq!(
            keymap.resolve(&keys("g"), key("<esc>")),
            Resolution::Matched(Action::Top)
        );
    }

    #[test]
    fn test_a_sequence_displaces_its_bound_prefix_and_back() {
        let mut keymap = Keymap::new();
        keymap.bind_notation("g", Action::Kill).unwrap();
        assert_eq!(
            keymap.bind_notation("g g", Action::Top),
            Ok(Some(Action::Kill))
        );
        assert_eq!(keymap.action(key("g")), None);
        keymap.bind_notation("g y", Action::Yank).unwrap();
        assert_eq!(keymap.bind_notation("g", Action::Save), Ok(None));
        assert_eq!(
            keymap.resolve(&[], key("g")),
            Resolution::Matched(Action::Save)
        );
        assert_eq!(keymap.resolve(&keys("g"), key("y")), Resolution::NoMatch);
    }

    #[test]
    fn test_unbinding_the_last_sequence_frees_its_prefix() {
        let mut keymap = Keymap::new();
        keymap.bind_notation("g g", Action::Top).unwrap();
        assert_eq!(keymap.unbind_notation("g g"), Ok(Some(Action::Top)));
        assert_eq!(keymap, Keymap::new());
    }

    #[test]
    fn test_press_keeps_a_prefix_until_the_sequence_ends() {
        let mut keymap = Keymap::new();
        keymap.bind_notation("g g", Action::Top).unwrap();
        let mut pending = PendingKeys::new();
        assert_eq!(
            pending.press(&keymap, key("g")).resolution,
            Resolution::Pending
        );
        assert_eq!(pending.keys(), keys("g"));
        let press = pending.press(&keymap, key("g"));
        assert_eq!(press.resolution, Resolution::Matched(Action::Top));
        assert!(press.abandoned.is_empty());
        assert!(pending.is_empty());
    }

    #[test]
    fn test_press_abandons_a_failed_prefix_and_resolves_the_key_alone() {
        let mut keymap = Keymap::new();
        keymap.bind_notation("g g", Action::Top).unwrap();
        keymap.bind_notation("y", Action::Yank).unwrap();
        let mut pending = PendingKeys::new();
        pending.press(&keymap, key("g"));
        let press = pending.press(&keymap, key("y"));
        assert_eq!(press.abandoned, keys("g"));
        assert_eq!(press.resolution, Resolution::Matched(Action::Yank));
        pending.press(&keymap, key("g"));
        let press = pending.press(&keymap, key("g"));
        assert_eq!(press.resolution, Resolution::Matched(Action::Top));
    }

    #[test]
    fn test_a_failed_prefix_can_begin_a_new_sequence() {
        let mut keymap = Keymap::new();
        keymap.bind_notation("g g", Action::Top).unwrap();
        keymap.bind_notation("z y", Action::Yank).unwrap();
        let mut pending = PendingKeys::new();
        pending.press(&keymap, key("g"));
        let press = pending.press(&keymap, key("z"));
        assert_eq!(press.abandoned, keys("g"));
        assert_eq!(press.resolution, Resolution::Pending);
        assert_eq!(pending.keys(), keys("z"));
    }

    #[test]
    fn test_escape_cancels_a_pending_prefix() {
        let mut keymap = Keymap::new();
        keymap.bind_notation("g g", Action::Top).unwrap();
        keymap.bind_notation("<esc>", Action::Kill).unwrap();
        let mut pending = PendingKeys::new();
        pending.press(&keymap, key("g"));
        let press = pending.press(&keymap, key("<esc>"));
        assert_eq!(press.resolution, Resolution::Cancelled);
        assert!(press.abandoned.is_empty());
        assert!(pending.is_empty());
        let press = pending.press(&keymap, key("<esc>"));
        assert_eq!(press.resolution, Resolution::Matched(Action::Kill));
    }
}
