//! Work bounds checked before coordinate indexing, ruby conversion or text cloning.

use super::{ContractError, ContractErrorCode, ReaderLookupRequest};

/// Maximum UTF-8 bytes in the text or query of one host lookup request.
pub const MAX_LOOKUP_TEXT_BYTES: u32 = 1024 * 1024;
/// Maximum ruby bases in one reader request, including empty bases.
pub const MAX_LOOKUP_RUBY_COUNT: u32 = 65_536;
/// Maximum total UTF-8 bytes in the ruby readings of one reader request.
pub const MAX_LOOKUP_RUBY_READING_BYTES: u32 = 1024 * 1024;

fn check(value: usize, limit: u32, what: &str, request_id: u64) -> Result<(), ContractError> {
    if value > limit as usize {
        return Err(ContractError::new(
            ContractErrorCode::LimitExceeded,
            format!("lookup limit exceeded: {what} ({limit})"),
            Some(request_id),
        ));
    }
    Ok(())
}

pub(super) fn text(text: &str, request_id: u64) -> Result<(), ContractError> {
    check(text.len(), MAX_LOOKUP_TEXT_BYTES, "text bytes", request_id)
}

pub(super) fn reader(request: &ReaderLookupRequest) -> Result<(), ContractError> {
    text(&request.text, request.request_id)?;
    check(
        request.ruby.len(),
        MAX_LOOKUP_RUBY_COUNT,
        "ruby count",
        request.request_id,
    )?;
    let mut bytes = 0;
    for ruby in &request.ruby {
        bytes = usize::saturating_add(bytes, ruby.reading.len());
        check(
            bytes,
            MAX_LOOKUP_RUBY_READING_BYTES,
            "ruby reading bytes",
            request.request_id,
        )?;
    }
    Ok(())
}
