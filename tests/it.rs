//! All integration tests of the crate in one binary, one module per file of `tests/`: every file directly under
//! `tests/` would otherwise be linked against the library on its own (`autotests = false` in `Cargo.toml`). Run one
//! file with `cargo test --test it context_ranking::`. The tables of `tests/cases/` have their own binary, `cases`.

// Options are plain data with a `Default`: a test starts from the default and sets the fields it is about.
#![allow(clippy::field_reassign_with_default)]

#[path = "catalog.rs"]
mod catalog;
#[cfg(feature = "cli")]
#[path = "cli.rs"]
mod cli;
#[path = "common/mod.rs"]
mod common;
#[path = "compression.rs"]
mod compression;
#[path = "context_ranking.rs"]
mod context_ranking;
#[path = "contract.rs"]
mod contract;
#[path = "contract_compatibility.rs"]
mod contract_compatibility;
mod contract_limits;
#[path = "deinflection.rs"]
mod deinflection;
#[path = "dictionary.rs"]
mod dictionary;
#[path = "error_codes.rs"]
mod error_codes;
#[path = "evaluation.rs"]
mod evaluation;
mod experimental_ranking;
#[path = "file_store.rs"]
mod file_store;
#[path = "form_of.rs"]
mod form_of;
#[path = "forward_spans.rs"]
mod forward_spans;
#[path = "frequency.rs"]
mod frequency;
#[path = "installation.rs"]
mod installation;
#[path = "installed_frequency.rs"]
mod installed_frequency;
#[path = "installer.rs"]
mod installer;
#[path = "katakana_names.rs"]
mod katakana_names;
#[path = "kolobok.rs"]
mod kolobok;
#[path = "kolobok_storage.rs"]
mod kolobok_storage;
#[path = "lookup_at.rs"]
mod lookup_at;
#[path = "option_presets.rs"]
mod option_presets;
#[path = "paradigms.rs"]
mod paradigms;
#[path = "promoted_policies.rs"]
mod promoted_policies;
#[path = "reader_cancellation.rs"]
mod reader_cancellation;
#[path = "reader_cards.rs"]
mod reader_cards;
#[path = "rendaku.rs"]
mod rendaku;
#[path = "session_meta.rs"]
mod session_meta;
mod storage_integrity;
#[cfg(feature = "sudachi")]
#[path = "sudachi_bytes.rs"]
mod sudachi_bytes;
#[path = "term_meta_import.rs"]
mod term_meta_import;
mod transformation_costs;
