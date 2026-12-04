//! The integration tests of the CLI in one binary, one module per file. They run the `tachibana` binary of this
//! crate over synthetic archives of the core crate's test helpers.

#![allow(clippy::field_reassign_with_default)]

mod cli;
#[path = "../../../tests/common/mod.rs"]
mod common;
mod contract;
mod deinflection;
mod evaluation;
mod form_of;
mod frequency;
mod lookup_at;
