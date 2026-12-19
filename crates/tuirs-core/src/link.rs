//! Hyperlinks on cells: a [`LinkId`] in a style names a URL held in the
//! frame's [`LinkTable`]. The id is a hash of the URL, so two frames give
//! one URL the same id and a cell diff stays sound across frames.

use std::collections::HashMap;

// ========================================================================
// Constants
// ========================================================================

/// The FNV-1a 64-bit offset basis.
const FNV_OFFSET: u64 = 0xCBF2_9CE4_8422_2325;

/// The FNV-1a 64-bit prime.
const FNV_PRIME: u64 = 0x0100_0000_01B3;

// ========================================================================
// Data Structures
// ========================================================================

/// The id of a hyperlink, derived from its URL.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct LinkId(u64);

/// The URLs of the links drawn in one frame, by id.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LinkTable {
    /// Each link's URL.
    urls: HashMap<LinkId, String>,
}

// ========================================================================
// LinkId Implementations
// ========================================================================

impl LinkId {
    /// The id of `url`.
    pub const fn new(url: &str) -> Self {
        let bytes = url.as_bytes();
        let mut hash = FNV_OFFSET;
        let mut index = 0;
        while index < bytes.len() {
            hash ^= bytes[index] as u64;
            hash = hash.wrapping_mul(FNV_PRIME);
            index += 1;
        }
        Self(hash)
    }
}

// ========================================================================
// LinkTable Implementations
// ========================================================================

impl LinkTable {
    /// An empty table.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `url` and returns its id; adding it again returns the same id.
    pub fn insert(&mut self, url: &str) -> LinkId {
        let id = LinkId::new(url);
        self.urls.entry(id).or_insert_with(|| url.to_owned());
        id
    }

    /// The URL of `id`, if it was added.
    pub fn url(&self, id: LinkId) -> Option<&str> {
        self.urls.get(&id).map(String::as_str)
    }

    /// Drops every link.
    pub fn clear(&mut self) {
        self.urls.clear();
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_one_url_gets_one_id_across_tables_and_others_differ() {
        let mut first = LinkTable::new();
        let mut second = LinkTable::new();
        second.insert("https://b.example");
        let a = first.insert("https://a.example");
        assert_eq!(second.insert("https://a.example"), a);
        assert_ne!(first.insert("https://b.example"), a);
        assert_eq!(second.url(a), Some("https://a.example"));
        first.clear();
        assert_eq!(first.url(a), None);
    }
}
