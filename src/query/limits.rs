use crate::Error;

/// Maximum UTF-8 bytes in the text or query of one lookup request.
pub const MAX_LOOKUP_TEXT_BYTES: u32 = 1024 * 1024;
/// Maximum ruby bases in one reader request, including empty bases.
pub const MAX_LOOKUP_RUBY_COUNT: u32 = 65_536;
/// Maximum total UTF-8 bytes in the ruby readings of one reader request.
pub const MAX_LOOKUP_RUBY_READING_BYTES: u32 = 1024 * 1024;

#[derive(Debug, Clone, Copy)]
pub(crate) struct InputLimit {
    pub(crate) what: &'static str,
    pub(crate) limit: u32,
}

impl From<InputLimit> for Error {
    fn from(bound: InputLimit) -> Self {
        Self::LimitExceeded {
            what: bound.what,
            limit: u64::from(bound.limit),
        }
    }
}

fn check(value: usize, limit: u32, what: &'static str) -> Result<(), InputLimit> {
    if value > limit as usize {
        return Err(InputLimit { what, limit });
    }
    Ok(())
}

pub(crate) fn text(text: &str) -> Result<(), InputLimit> {
    check(text.len(), MAX_LOOKUP_TEXT_BYTES, "text bytes")
}

pub(crate) fn ruby(
    count: usize,
    reading_lengths: impl Iterator<Item = usize>,
) -> Result<(), InputLimit> {
    check(count, MAX_LOOKUP_RUBY_COUNT, "ruby count")?;
    let mut bytes = 0;
    for len in reading_lengths {
        bytes = usize::saturating_add(bytes, len);
        check(bytes, MAX_LOOKUP_RUBY_READING_BYTES, "ruby reading bytes")?;
    }
    Ok(())
}
