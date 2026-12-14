//! Work bounds checked before coordinate indexing, ruby conversion or text cloning.

use super::{ContractError, ContractErrorCode, ReaderLookupRequest};
use crate::query::limits::{self, InputLimit};

pub use crate::query::limits::{
    MAX_LOOKUP_RUBY_COUNT, MAX_LOOKUP_RUBY_READING_BYTES, MAX_LOOKUP_TEXT_BYTES,
};

fn contract_error(InputLimit { what, limit }: InputLimit, request_id: u64) -> ContractError {
    ContractError::new(
        ContractErrorCode::LimitExceeded,
        format!("lookup limit exceeded: {what} ({limit})"),
        Some(request_id),
    )
}

pub(super) fn text(text: &str, request_id: u64) -> Result<(), ContractError> {
    limits::text(text).map_err(|err| contract_error(err, request_id))
}

pub(super) fn reader(request: &ReaderLookupRequest) -> Result<(), ContractError> {
    text(&request.text, request.request_id)?;
    limits::ruby(
        request.ruby.len(),
        request.ruby.iter().map(|r| r.reading.len()),
    )
    .map_err(|err| contract_error(err, request.request_id))
}
