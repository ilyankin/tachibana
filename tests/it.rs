//! All integration tests of the crate in one binary, one module per file of `tests/`: every file directly under
//! `tests/` would otherwise be linked against the library on its own (`autotests = false` in `Cargo.toml`). Run one
//! file with `cargo test --test it context_ranking::`. The tables of `tests/cases/` have their own binary, `cases`.

// Options are plain data with a `Default`: a test starts from the default and sets the fields it is about.
#![allow(clippy::field_reassign_with_default)]

mod catalog;
#[cfg(feature = "cli")]
mod cli;
mod common;
mod compression;
mod context_policies;
mod context_ranking;
mod contract;
mod contract_compatibility;
mod contract_limits;
mod deinflection;
mod dictionary;
mod error_codes;
mod evaluation;
mod file_store;
mod form_of;
mod forward_spans;
mod frequency;
mod installation;
mod installed_frequency;
mod installer;
mod katakana_names;
mod kolobok;
mod kolobok_storage;
mod lookup_at;
mod option_presets;
mod paradigms;
mod promoted_policies;
mod reader_cancellation;
mod reader_cards;
mod session_meta;
mod storage_integrity;
#[cfg(feature = "sudachi")]
mod sudachi_bytes;
mod term_meta_import;
mod transformation_costs;
