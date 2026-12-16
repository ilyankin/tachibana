//! Standalone synthetic FFI benchmark fixture for comparing UniFFI transports.
//!
//! Kept outside the published SDK workspace so experimental bindings and native libraries never
//! enter release artifacts.
#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicU64, Ordering};

uniffi::setup_scaffolding!();

/// Seed pattern containing a 4-byte emoji (UTF-16 surrogate pair), kanji, kana, and ASCII.
const STRING_SEED_UNIT: &str = "🍣食べる日本語テストa";

/// Structured record matching typical dictionary/reader payload shapes.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct BenchRecord {
    pub id: u64,
    pub score: i32,
    pub term: String,
    pub reading: String,
    pub tags: Vec<String>,
}

/// Deterministic FNV-1a 64-bit hash over raw bytes.
fn fnv1a_step(mut hash: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn fnv1a_init() -> u64 {
    0xcbf2_9ce4_8422_2325
}

/// Builds a deterministic string with exactly `code_points` Unicode scalar values, mixing Japanese
/// text, ASCII, and 4-byte emoji.
pub fn build_string(code_points: u32) -> String {
    let seed: Vec<char> = STRING_SEED_UNIT.chars().collect();
    let count = code_points as usize;
    let mut out = String::with_capacity(count * 3);
    for idx in 0..count {
        out.push(seed[idx % seed.len()]);
    }
    out
}

/// Builds a deterministic byte buffer of exact `len` bytes.
pub fn build_bytes(len: u32) -> Vec<u8> {
    let count = len as usize;
    let mut out = Vec::with_capacity(count);
    for idx in 0..count {
        out.push(((idx.wrapping_mul(31).wrapping_add(17)) & 0xff) as u8);
    }
    out
}

/// Builds a deterministic batch of `count` structured records.
pub fn build_records(count: u32) -> Vec<BenchRecord> {
    let n = count as usize;
    let mut out = Vec::with_capacity(n);
    for idx in 0..n {
        let i = idx as u64;
        out.push(BenchRecord {
            id: i,
            score: ((idx % 1000) as i32) - 500,
            term: format!("食べる{idx}"),
            reading: format!("たべる{idx}"),
            tags: vec!["v1".to_string(), "ichidan".to_string()],
        });
    }
    out
}

/// Minimal empty boundary crossing.
#[uniffi::export]
pub fn noop() {}

/// Scalar integer round-trip.
#[uniffi::export]
pub fn add_i64(a: i64, b: i64) -> i64 {
    a.wrapping_add(b)
}

/// String round-trip (UTF-8 / UTF-16 conversion in both directions).
#[uniffi::export]
pub fn echo_string(input: String) -> String {
    input
}

/// Input-only string crossing: returns deterministic FNV-1a checksum of UTF-8 bytes.
#[uniffi::export]
pub fn checksum_string(input: String) -> u64 {
    fnv1a_step(fnv1a_init(), input.as_bytes())
}

/// Output-only string crossing: returns a prebuilt string of `code_points` scalars.
#[uniffi::export]
pub fn prebuilt_string(code_points: u32) -> String {
    build_string(code_points)
}

/// Byte array round-trip.
#[uniffi::export]
pub fn echo_bytes(input: Vec<u8>) -> Vec<u8> {
    input
}

/// Input-only byte array crossing: returns deterministic FNV-1a checksum.
#[uniffi::export]
pub fn checksum_bytes(input: Vec<u8>) -> u64 {
    fnv1a_step(fnv1a_init(), &input)
}

/// Output-only byte array crossing: returns a deterministic buffer of `len` bytes.
#[uniffi::export]
pub fn prebuilt_bytes(len: u32) -> Vec<u8> {
    build_bytes(len)
}

/// Structured record batch round-trip.
#[uniffi::export]
pub fn echo_records(records: Vec<BenchRecord>) -> Vec<BenchRecord> {
    records
}

/// Input-only structured record batch crossing: returns deterministic FNV-1a checksum.
#[uniffi::export]
pub fn checksum_records(records: Vec<BenchRecord>) -> u64 {
    let mut hash = fnv1a_init();
    for rec in &records {
        hash = fnv1a_step(hash, &rec.id.to_le_bytes());
        hash = fnv1a_step(hash, &rec.score.to_le_bytes());
        hash = fnv1a_step(hash, rec.term.as_bytes());
        hash = fnv1a_step(hash, rec.reading.as_bytes());
        for tag in &rec.tags {
            hash = fnv1a_step(hash, tag.as_bytes());
        }
    }
    hash
}

/// Output-only structured record batch crossing.
#[uniffi::export]
pub fn prebuilt_records(count: u32) -> Vec<BenchRecord> {
    build_records(count)
}

static LIVE_HANDLES: AtomicU64 = AtomicU64::new(0);

/// Returns the number of currently live [`BenchHandle`] instances for leak checks.
#[uniffi::export]
pub fn live_handle_count() -> u64 {
    LIVE_HANDLES.load(Ordering::Acquire)
}

/// Opaque UniFFI object for measuring handle allocation, method dispatch, and release.
#[derive(uniffi::Object)]
pub struct BenchHandle {
    seed: u64,
}

impl Drop for BenchHandle {
    fn drop(&mut self) {
        LIVE_HANDLES.fetch_sub(1, Ordering::AcqRel);
    }
}

#[uniffi::export]
impl BenchHandle {
    #[uniffi::constructor]
    pub fn new(seed: u64) -> Self {
        LIVE_HANDLES.fetch_add(1, Ordering::AcqRel);
        Self { seed }
    }

    pub fn value(&self) -> u64 {
        self.seed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_builders_match_expected_sizes() {
        for cp in [16u32, 256, 4096] {
            let s = build_string(cp);
            assert_eq!(s.chars().count(), cp as usize);
            assert_eq!(echo_string(s.clone()), s);
            assert_eq!(
                checksum_string(s.clone()),
                checksum_string(prebuilt_string(cp))
            );
        }
        for len in [1024u32, 65_536, 1_048_576] {
            let b = build_bytes(len);
            assert_eq!(b.len(), len as usize);
            assert_eq!(
                checksum_bytes(b.clone()),
                checksum_bytes(prebuilt_bytes(len))
            );
        }
        for count in [1u32, 1000, 10_000] {
            let r = build_records(count);
            assert_eq!(r.len(), count as usize);
            assert_eq!(
                checksum_records(r.clone()),
                checksum_records(prebuilt_records(count))
            );
        }
    }

    #[test]
    fn handle_lifecycle_tracks_live_count() {
        assert_eq!(live_handle_count(), 0);
        {
            let h = BenchHandle::new(123_456_789);
            assert_eq!(h.value(), 123_456_789);
            assert_eq!(live_handle_count(), 1);
        }
        assert_eq!(live_handle_count(), 0);
    }
}
