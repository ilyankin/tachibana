//! The integration tests of the analyzer in one binary, one module per file. Tests that need SudachiDict read its
//! `system.dic` from `TACHIBANA_SUDACHI_DICTIONARY` (small) and `TACHIBANA_SUDACHI_CORE_DICTIONARY` (core); the
//! repository's `.cargo/config.toml` points them at a local copy.

#![allow(clippy::field_reassign_with_default)]

use std::path::PathBuf;

#[path = "../../../tests/common/mod.rs"]
mod common;
mod context_ranking;
mod sudachi_bytes;

/// The `system.dic` of SudachiDict small.
fn small_dictionary() -> PathBuf {
    std::env::var_os("TACHIBANA_SUDACHI_DICTIONARY")
        .expect("TACHIBANA_SUDACHI_DICTIONARY names the system.dic of SudachiDict small")
        .into()
}

/// The root of the tachibana repository, where `data/` holds the installations of the real-data tests.
fn repository() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}
