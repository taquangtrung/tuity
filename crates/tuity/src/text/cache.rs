//! A cache of wrapped blocks: one [`Text`] and its [`TextLayout`] per
//! [`BlockId`], rebuilt only when the block's [`Version`] or the width
//! changes. This is what keeps a long transcript's frame cost tied to the
//! blocks that changed instead of to its length.

use std::collections::HashMap;

use super::styled::Text;
use super::wrap::{TextLayout, WrapMode, wrap};

// ========================================================================
// Data Structures
// ========================================================================

/// The cached text and layouts of many blocks.
#[derive(Debug, Default)]
pub struct LayoutCache {
    /// Each block's entry.
    entries: HashMap<BlockId, Entry>,
    /// How blocks are wrapped.
    mode: WrapMode,
}

/// One block's built text and layout, with what it was built for.
#[derive(Debug)]
struct Entry {
    /// The text and layout.
    block: CachedBlock,
    /// The version it was built from.
    version: Version,
    /// The width it was wrapped to.
    width: u16,
}

/// A block's text and its layout at the cached width.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CachedBlock {
    /// The layout of `text`.
    pub layout: TextLayout,
    /// The text, as the builder returned it.
    pub text: Text,
}

/// A stable identifier of a block, unique within one cache.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct BlockId(pub u64);

/// A block's content version: bump it whenever the content changes.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Version(pub u64);

// ========================================================================
// LayoutCache Implementations
// ========================================================================

impl LayoutCache {
    /// An empty cache that wraps by word.
    pub fn new() -> Self {
        Self::default()
    }

    /// An empty cache that wraps by `mode`.
    pub fn with_mode(mode: WrapMode) -> Self {
        Self {
            entries: HashMap::new(),
            mode,
        }
    }

    /// Block `id` at `version`, wrapped to `width`: from the cache when it
    /// was built for both, otherwise built by calling `build` with the
    /// width, wrapped, and stored.
    pub fn get_or_build(
        &mut self,
        id: BlockId,
        version: Version,
        width: u16,
        build: impl FnOnce(u16) -> Text,
    ) -> &CachedBlock {
        let is_stale = self
            .entries
            .get(&id)
            .is_none_or(|entry| entry.version != version || entry.width != width);
        if is_stale {
            let text = build(width);
            let block = CachedBlock {
                layout: wrap(&text, width, self.mode),
                text,
            };
            self.entries.insert(
                id,
                Entry {
                    block,
                    version,
                    width,
                },
            );
        }
        &self.entries[&id].block
    }

    /// Block `id` as last built, whatever its version and width.
    pub fn get(&self, id: BlockId) -> Option<&CachedBlock> {
        self.entries.get(&id).map(|entry| &entry.block)
    }

    /// Block `id` only when it was last built at `version` and `width`.
    pub fn get_current(&self, id: BlockId, version: Version, width: u16) -> Option<&CachedBlock> {
        self.entries
            .get(&id)
            .filter(|entry| entry.version == version && entry.width == width)
            .map(|entry| &entry.block)
    }

    /// Drops every block `keep` says no to.
    pub fn retain(&mut self, keep: impl Fn(BlockId) -> bool) {
        self.entries.retain(|id, _| keep(*id));
    }

    /// The number of blocks held.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no block is held.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    fn counting<'a>(
        calls: &'a Cell<usize>,
        content: &'static str,
    ) -> impl FnOnce(u16) -> Text + 'a {
        move |_| {
            calls.set(calls.get() + 1);
            Text::raw(content)
        }
    }

    #[test]
    fn test_same_version_and_width_does_not_call_the_builder_again() {
        let calls = Cell::new(0);
        let mut cache = LayoutCache::new();
        for _ in 0..3 {
            cache.get_or_build(BlockId(1), Version(1), 10, counting(&calls, "hello"));
        }
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn test_new_version_or_width_rebuilds_only_that_block() {
        let calls = Cell::new(0);
        let mut cache = LayoutCache::new();
        cache.get_or_build(BlockId(1), Version(1), 10, counting(&calls, "a"));
        cache.get_or_build(BlockId(2), Version(1), 10, counting(&calls, "b"));
        assert_eq!(calls.get(), 2);
        let bumped = cache.get_or_build(BlockId(1), Version(2), 10, counting(&calls, "a b"));
        assert_eq!(bumped.text.plain(), "a b");
        cache.get_or_build(BlockId(2), Version(1), 10, counting(&calls, "b"));
        assert_eq!(calls.get(), 3, "block 2 is reused");
        let narrow = cache.get_or_build(BlockId(2), Version(1), 0, counting(&calls, "b"));
        assert_eq!(narrow.layout.row_count(), 0);
        assert_eq!(calls.get(), 4, "a width change rebuilds");
    }

    #[test]
    fn test_the_first_build_happens_at_any_version_and_width() {
        let calls = Cell::new(0);
        let mut cache = LayoutCache::new();
        let block = cache.get_or_build(BlockId(7), Version::default(), 0, counting(&calls, "x"));
        assert_eq!(block.text.plain(), "x");
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn test_retain_drops_blocks_that_no_longer_exist() {
        let calls = Cell::new(0);
        let mut cache = LayoutCache::new();
        for id in 0..4 {
            cache.get_or_build(BlockId(id), Version(0), 8, counting(&calls, "x"));
        }
        cache.retain(|id| id.0 % 2 == 0);
        assert_eq!(cache.len(), 2);
        assert!(cache.get(BlockId(1)).is_none());
        assert!(cache.get(BlockId(2)).is_some());
    }
}
