//! Cache-line-sized (512-bit, 8-lane) blocked Bloom filter and fast internal hasher.

use crate::Error;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

#[derive(Default)]
pub(crate) struct FxHasher {
    hash: u64,
}

impl FxHasher {
    const K: u64 = 0x517cc1b727220a95;

    #[inline]
    fn add(&mut self, word: u64) {
        self.hash = (self.hash.rotate_left(5) ^ word).wrapping_mul(Self::K);
    }
}

impl Hasher for FxHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let (chunks, rem) = bytes.as_chunks::<8>();
        for &chunk in chunks {
            self.add(u64::from_ne_bytes(chunk));
        }
        if !rem.is_empty() {
            let mut tail = 0u64;
            for (i, &b) in rem.iter().enumerate() {
                tail |= (b as u64) << (i * 8);
            }
            self.add(tail);
        }
    }

    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.add(i as u64);
    }

    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.add(i as u64);
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.add(i);
    }

    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.add(i as u64);
    }

    #[inline]
    fn finish(&self) -> u64 {
        self.hash
    }
}

pub(crate) type FxBuildHasher = BuildHasherDefault<FxHasher>;
pub(crate) type FxHashMap<K, V> = HashMap<K, V, FxBuildHasher>;
pub(crate) type FxHashSet<T> = HashSet<T, FxBuildHasher>;

const WORDS_PER_BLOCK: usize = 8;
const BYTES_PER_BLOCK: usize = WORDS_PER_BLOCK * 8;
#[cfg(any(feature = "import", test))]
const BITS_PER_KEY: usize = 16;

fn mix64(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

fn hash64(bytes: &[u8]) -> u64 {
    let mut state = 0x9e3779b97f4a7c15u64 ^ (bytes.len() as u64).wrapping_mul(0x517cc1b727220a95);
    let (chunks, rem) = bytes.as_chunks::<8>();
    for &chunk in chunks {
        let word = u64::from_le_bytes(chunk);
        state = mix64(state ^ word);
    }
    if !rem.is_empty() {
        let mut tail = 0u64;
        for (i, &b) in rem.iter().enumerate() {
            tail |= (b as u64) << (i * 8);
        }
        state = mix64(state ^ tail);
    }
    mix64(state)
}

#[cfg(any(feature = "import", test))]
#[derive(Default)]
pub(crate) struct TermFilterBuilder {
    hashes: Vec<u64>,
}

#[cfg(any(feature = "import", test))]
impl TermFilterBuilder {
    pub(crate) fn insert(&mut self, key: &str) {
        if !key.is_empty() {
            self.hashes.push(hash64(key.as_bytes()));
        }
    }

    pub(crate) fn finish(mut self) -> Vec<u8> {
        if self.hashes.is_empty() {
            return Vec::new();
        }
        self.hashes.sort_unstable();
        self.hashes.dedup();
        let num_blocks = (self.hashes.len() * BITS_PER_KEY)
            .div_ceil(BYTES_PER_BLOCK * 8)
            .max(1);
        let mut words = vec![0u64; num_blocks * WORDS_PER_BLOCK];
        for h in self.hashes {
            let block_idx = ((h as u128 * num_blocks as u128) >> 64) as usize;
            let tags = mix64(h);
            let base = block_idx * WORDS_PER_BLOCK;
            for lane in 0..WORDS_PER_BLOCK {
                let bit = (tags >> (lane * 8)) & 63;
                words[base + lane] |= 1u64 << bit;
            }
        }
        let mut bytes = Vec::with_capacity(words.len() * 8);
        for word in words {
            bytes.extend_from_slice(&word.to_le_bytes());
        }
        bytes
    }
}

pub(crate) struct TermFilter {
    words: Box<[u64]>,
}

impl TermFilter {
    pub(crate) fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        if !bytes.len().is_multiple_of(BYTES_PER_BLOCK) {
            return Err(Error::InvalidStore("invalid term filter size".into()));
        }
        let words: Vec<u64> = bytes
            .as_chunks::<8>()
            .0
            .iter()
            .copied()
            .map(u64::from_le_bytes)
            .collect();
        Ok(Self {
            words: words.into_boxed_slice(),
        })
    }

    pub(crate) fn contains(&self, key: &str) -> bool {
        if self.words.is_empty() || key.is_empty() {
            return false;
        }
        let num_blocks = self.words.len() / WORDS_PER_BLOCK;
        let h = hash64(key.as_bytes());
        let block_idx = ((h as u128 * num_blocks as u128) >> 64) as usize;
        let tags = mix64(h);
        let base = block_idx * WORDS_PER_BLOCK;
        for lane in 0..WORDS_PER_BLOCK {
            let bit = (tags >> (lane * 8)) & 63;
            if (self.words[base + lane] & (1u64 << bit)) == 0 {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_filter_rejects_all_keys() {
        let bytes = TermFilterBuilder::default().finish();
        assert!(bytes.is_empty());
        let filter = TermFilter::from_bytes(&bytes).unwrap();
        assert!(!filter.contains("食べる"));
        assert!(!filter.contains(""));
    }

    #[test]
    fn filter_has_zero_false_negatives_and_low_false_positives() {
        let mut builder = TermFilterBuilder::default();
        for i in 0..10_000 {
            builder.insert(&format!("語彙_{i}"));
        }
        let bytes = builder.finish();
        let filter = TermFilter::from_bytes(&bytes).unwrap();
        for i in 0..10_000 {
            assert!(filter.contains(&format!("語彙_{i}")));
        }
        let mut false_positives = 0;
        for i in 0..10_000 {
            if filter.contains(&format!("不在_{i}")) {
                false_positives += 1;
            }
        }
        assert!(
            false_positives < 30,
            "unexpectedly high false positives: {false_positives}"
        );
    }

    #[test]
    fn rejects_unaligned_filter_blob() {
        assert!(TermFilter::from_bytes(&[1, 2, 3]).is_err());
    }
}
