//! Hyperlinks on cells: a [`LinkId`] in a style names a URL held in the
//! frame's [`LinkTable`]. The id is a hash of the URL, so two frames mostly
//! give one URL the same id; a URL whose hash another URL of the frame took
//! gets the next free id instead, so an id names one URL in a frame. Across
//! frames an id can name another URL, so a cell diff compares the URLs.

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

/// The id of a hyperlink, derived from its URL and unique in its frame.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct LinkId(u64);

/// The URLs of the links drawn in one frame, by id.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct LinkTable {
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
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Adds `url` and returns its id; adding it again returns the same id.
    /// A URL whose hash another URL took gets the next free id, so a crafted
    /// collision cannot make a cell open another URL than its own.
    pub(crate) fn insert(&mut self, url: &str) -> LinkId {
        self.insert_at(LinkId::new(url), url)
    }

    /// The URL of `id`, if it was added.
    pub(crate) fn url(&self, id: LinkId) -> Option<&str> {
        self.urls.get(&id).map(String::as_str)
    }

    /// Drops every link.
    pub(crate) fn clear(&mut self) {
        self.urls.clear();
    }

    /// Adds `url` under `hash`, its hash, or the first id after it that is
    /// free or already names `url`.
    pub(crate) fn insert_at(&mut self, hash: LinkId, url: &str) -> LinkId {
        let mut id = hash;
        loop {
            match self.urls.get(&id) {
                Some(taken) if taken != url => id = LinkId(id.0.wrapping_add(1)),
                Some(_) => return id,
                None => {
                    self.urls.insert(id, url.to_owned());
                    return id;
                }
            }
        }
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

    #[test]
    fn test_urls_whose_hashes_collide_get_ids_naming_each_one() {
        let mut table = LinkTable::new();
        let hash = LinkId::new("https://a.example");
        let a = table.insert_at(hash, "https://a.example");
        let b = table.insert_at(hash, "https://b.example");
        assert_ne!(a, b);
        assert_eq!(table.url(a), Some("https://a.example"));
        assert_eq!(table.url(b), Some("https://b.example"));
        assert_eq!(table.insert_at(hash, "https://b.example"), b, "found again");
    }
}
