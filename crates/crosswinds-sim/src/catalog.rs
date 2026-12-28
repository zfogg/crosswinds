//! Generic embedded-RON catalog with O(1) ID lookup and duplicate-ID validation.

use std::{collections::HashMap, fmt::Debug, hash::Hash};

use serde::de::DeserializeOwned;

/// Contract for data-driven definitions stored in a [`RonCatalog`].
pub trait CatalogEntry: Sized {
    type Id: Copy + Eq + Hash + Debug;

    fn id(&self) -> Self::Id;
    fn slug(&self) -> &str;
}

/// Embedded-RON definition catalog with O(1) ID lookup and duplicate-ID verification.
#[derive(Clone, Debug)]
pub struct RonCatalog<T: CatalogEntry> {
    entries: Vec<T>,
    /// O(1) lookup index only — never iterate `by_id` for gameplay logic (see `AGENTS.md`
    /// Simulation Randomness); always iterate `entries` to preserve deterministic RON order.
    by_id: HashMap<T::Id, usize>,
}

impl<T: CatalogEntry + DeserializeOwned> RonCatalog<T> {
    pub fn from_ron_str(source: &str) -> Self {
        let entries: Vec<T> = ron::from_str(source).expect("valid RON catalog");
        let mut by_id = HashMap::with_capacity(entries.len());
        for (idx, entry) in entries.iter().enumerate() {
            let prev = by_id.insert(entry.id(), idx);
            assert!(prev.is_none(), "duplicate catalog id {:?}", entry.id());
        }
        Self { entries, by_id }
    }
}

impl<T: CatalogEntry> RonCatalog<T> {
    pub fn get(&self, id: T::Id) -> Option<&T> {
        self.by_id.get(&id).map(|&idx| &self.entries[idx])
    }

    pub fn all(&self) -> &[T] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn iter(&self) -> std::slice::Iter<'_, T> {
        self.entries.iter()
    }
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    #[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq)]
    enum EntryId {
        Alpha,
        Beta,
    }

    #[derive(Debug, Deserialize)]
    struct TestEntry {
        id: EntryId,
        slug: String,
    }

    impl CatalogEntry for TestEntry {
        type Id = EntryId;

        fn id(&self) -> Self::Id {
            self.id
        }

        fn slug(&self) -> &str {
            &self.slug
        }
    }

    #[test]
    fn loads_ron_catalog_with_o1_lookup() {
        let catalog: RonCatalog<TestEntry> = RonCatalog::from_ron_str(
            r#"[
                (id: Alpha, slug: "alpha"),
                (id: Beta, slug: "beta"),
            ]"#,
        );
        assert_eq!(catalog.len(), 2);
        assert!(!catalog.is_empty());
        assert_eq!(catalog.all().len(), 2);
        assert_eq!(
            catalog.get(EntryId::Alpha).map(CatalogEntry::slug),
            Some("alpha")
        );
        assert_eq!(
            catalog.get(EntryId::Beta).map(CatalogEntry::slug),
            Some("beta")
        );
    }

    #[test]
    #[should_panic(expected = "duplicate catalog id")]
    fn rejects_duplicate_ids() {
        let _catalog: RonCatalog<TestEntry> = RonCatalog::from_ron_str(
            r#"[
                (id: Alpha, slug: "first"),
                (id: Alpha, slug: "second"),
            ]"#,
        );
    }
}
