//! Decoded articles of one snapshot, so that repeated taps do not decompress and parse them again.
use crate::{Entry, EntryId};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

/// The entry limit covers common words of a text; the byte limit, counted over the decompressed bodies, keeps dictionaries
/// with long articles from growing a session.
const MAX_ARTICLES: usize = 512;
const MAX_ARTICLE_BYTES: usize = 4 * 1024 * 1024;

/// Least recently used articles are evicted first. Snapshots are immutable, so a cached article never goes stale.
pub(super) struct ArticleCache {
    articles: HashMap<EntryId, Cached>,
    /// Last use of every cached article, oldest first.
    recency: BTreeMap<u64, EntryId>,
    clock: u64,
    bytes: usize,
    max_articles: usize,
    max_bytes: usize,
}

struct Cached {
    article: Arc<Entry>,
    bytes: usize,
    used: u64,
}

impl Default for ArticleCache {
    fn default() -> Self {
        Self::new(MAX_ARTICLES, MAX_ARTICLE_BYTES)
    }
}

impl ArticleCache {
    fn new(max_articles: usize, max_bytes: usize) -> Self {
        Self {
            articles: HashMap::new(),
            recency: BTreeMap::new(),
            clock: 0,
            bytes: 0,
            max_articles,
            max_bytes,
        }
    }

    pub(super) fn get(&mut self, id: EntryId) -> Option<Arc<Entry>> {
        let cached = self.articles.get_mut(&id)?;
        self.clock += 1;
        self.recency.remove(&cached.used);
        self.recency.insert(self.clock, id);
        cached.used = self.clock;
        Some(Arc::clone(&cached.article))
    }

    pub(super) fn insert(&mut self, id: EntryId, article: Arc<Entry>, bytes: usize) {
        if bytes > self.max_bytes {
            return;
        }
        if let Some(old) = self.articles.remove(&id) {
            self.recency.remove(&old.used);
            self.bytes -= old.bytes;
        }
        while self.articles.len() >= self.max_articles || self.bytes + bytes > self.max_bytes {
            let Some((_, oldest)) = self.recency.pop_first() else {
                break;
            };
            if let Some(old) = self.articles.remove(&oldest) {
                self.bytes -= old.bytes;
            }
        }
        self.clock += 1;
        self.recency.insert(self.clock, id);
        self.bytes += bytes;
        self.articles.insert(
            id,
            Cached {
                article,
                bytes,
                used: self.clock,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::ArticleCache;
    use crate::{Entry, EntryId, SourceLocation};
    use std::sync::Arc;

    fn article() -> Arc<Entry> {
        let record = serde_json::from_str(r#"["猫","ねこ",null,"",0,["cat"],1,""]"#).unwrap();
        Arc::new(Entry::new(SourceLocation { bank: 1, row: 1 }, record))
    }

    fn cached(cache: &mut ArticleCache, ids: [i64; 3]) -> [bool; 3] {
        ids.map(|id| cache.get(EntryId(id)).is_some())
    }

    #[test]
    fn evicts_the_least_recently_used_article_at_the_entry_limit() {
        let mut cache = ArticleCache::new(2, 100);
        cache.insert(EntryId(1), article(), 1);
        cache.insert(EntryId(2), article(), 1);
        assert!(cache.get(EntryId(1)).is_some());
        cache.insert(EntryId(3), article(), 1);
        assert_eq!(cached(&mut cache, [1, 2, 3]), [true, false, true]);
    }

    #[test]
    fn stays_within_the_byte_limit() {
        let mut cache = ArticleCache::new(8, 10);
        cache.insert(EntryId(1), article(), 6);
        cache.insert(EntryId(2), article(), 4);
        cache.insert(EntryId(3), article(), 5);
        assert_eq!(cached(&mut cache, [1, 2, 3]), [false, true, true]);
        // An article larger than the cache leaves it unchanged.
        cache.insert(EntryId(1), article(), 11);
        assert_eq!(cached(&mut cache, [1, 2, 3]), [false, true, true]);
        cache.insert(EntryId(1), article(), 10);
        assert_eq!(cached(&mut cache, [1, 2, 3]), [true, false, false]);
    }
}
