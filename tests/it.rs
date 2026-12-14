//! All integration tests of the crate in one binary, one module per file of `tests/`: every file directly under
//! `tests/` would otherwise be linked against the library on its own (`autotests = false` in `Cargo.toml`). Run one
//! file with `cargo test --test it context_ranking::`. The tables of `tests/cases/` have their own binary, `cases`.

// Options are plain data with a `Default`: a test starts from the default and sets the fields it is about.
#![allow(clippy::field_reassign_with_default)]

mod card_evaluation;
mod catalog;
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
mod particle_homophones;
mod prepared_text;
mod promoted_policies;
mod reader_cancellation;
mod reader_cards;
mod reader_loading;
mod reader_parity;
mod reader_positions;
mod reader_queries;
mod reader_trace;
mod session_meta;
mod storage_integrity;
mod term_meta_import;
mod transformation_costs;
