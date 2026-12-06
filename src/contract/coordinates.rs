//! Fixed-width text coordinates and checked conversion at the host boundary.

use super::{ContractError, ContractErrorCode};
use crate::{Error, TextCoordinateMap, Utf8Offset, Utf8Span, Utf16Offset, Utf16Span};
use serde::{Deserialize, Serialize};

/// Coordinate system used by the host platform when passing text offsets or spans.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum CoordinateUnit {
    /// UTF-8 byte offsets (Rust `&str`, Swift `String.utf8`, C strings).
    Utf8Bytes,
    /// UTF-16 code-unit offsets (Kotlin `String`/`CharSequence`, Swift `NSRange`/`String.utf16`).
    Utf16CodeUnits,
}

/// Same scalar boundary expressed simultaneously in UTF-8 bytes and UTF-16 code units.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct DualOffset {
    /// Byte offset in UTF-8 encoding.
    pub utf8: u32,
    /// Code-unit offset in UTF-16 encoding.
    pub utf16: u32,
}

/// Half-open `[start, end)` range in a single coordinate system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Span {
    /// Inclusive start offset.
    pub start: u32,
    /// Exclusive end offset.
    pub end: u32,
}

impl Span {
    /// Creates a half-open span `[start, end)`.
    pub const fn new(start: u32, end: u32) -> Self {
        Self { start, end }
    }

    /// Length of the span, saturating at `0` when `start >= end`.
    pub const fn len(self) -> u32 {
        self.end.saturating_sub(self.start)
    }

    /// Returns `true` when `start >= end`.
    pub const fn is_empty(self) -> bool {
        self.start >= self.end
    }
}

/// Same source text range expressed in both UTF-8 bytes and UTF-16 code units.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct DualSpan {
    /// Half-open byte span in UTF-8 encoding.
    pub utf8: Span,
    /// Half-open code-unit span in UTF-16 encoding.
    pub utf16: Span,
}

/// Validates and converts a single cursor/boundary offset in `text` into both
/// UTF-8 byte and UTF-16 code-unit coordinates.
pub fn convert_offset(
    text: &str,
    offset: u32,
    unit: CoordinateUnit,
) -> Result<DualOffset, ContractError> {
    let raw = usize::try_from(offset).map_err(|_| {
        ContractError::new(
            ContractErrorCode::InvalidPosition,
            format!("offset overflow: {offset}"),
            None,
        )
    })?;
    let (utf8, utf16) = match unit {
        CoordinateUnit::Utf8Bytes => {
            let utf8 =
                Utf8Offset::new(text, raw).map_err(|err| ContractError::from_engine(None, err))?;
            let utf16 = utf8
                .to_utf16(text)
                .map_err(|err| ContractError::from_engine(None, err))?;
            (utf8.get(), utf16.get())
        }
        CoordinateUnit::Utf16CodeUnits => {
            let utf16 =
                Utf16Offset::new(text, raw).map_err(|err| ContractError::from_engine(None, err))?;
            let utf8 = utf16
                .to_utf8(text)
                .map_err(|err| ContractError::from_engine(None, err))?;
            (utf8.get(), utf16.get())
        }
    };
    Ok(DualOffset {
        utf8: checked_u32_offset(utf8, None)?,
        utf16: checked_u32_offset(utf16, None)?,
    })
}

/// Validates and converts a half-open span in `text` into both UTF-8 byte and
/// UTF-16 code-unit spans.
pub fn convert_span(
    text: &str,
    span: Span,
    unit: CoordinateUnit,
) -> Result<DualSpan, ContractError> {
    let start = usize::try_from(span.start).map_err(|_| {
        ContractError::new(
            ContractErrorCode::InvalidSpan,
            format!("span start overflow: {}", span.start),
            None,
        )
    })?;
    let end = usize::try_from(span.end).map_err(|_| {
        ContractError::new(
            ContractErrorCode::InvalidSpan,
            format!("span end overflow: {}", span.end),
            None,
        )
    })?;
    let (utf8, utf16) = match unit {
        CoordinateUnit::Utf8Bytes => {
            let utf8 = Utf8Span::new(text, start..end)
                .map_err(|err| ContractError::from_engine(None, err))?;
            let utf16 = utf8
                .to_utf16(text)
                .map_err(|err| ContractError::from_engine(None, err))?;
            (utf8, utf16)
        }
        CoordinateUnit::Utf16CodeUnits => {
            let utf16 = Utf16Span::new(text, start..end)
                .map_err(|err| ContractError::from_engine(None, err))?;
            let utf8 = utf16
                .to_utf8(text)
                .map_err(|err| ContractError::from_engine(None, err))?;
            (utf8, utf16)
        }
    };
    Ok(DualSpan {
        utf8: Span {
            start: checked_u32_span(utf8.start().get(), None)?,
            end: checked_u32_span(utf8.end().get(), None)?,
        },
        utf16: Span {
            start: checked_u32_span(utf16.start().get(), None)?,
            end: checked_u32_span(utf16.end().get(), None)?,
        },
    })
}

pub(super) fn resolve_tap_position(
    map: &TextCoordinateMap,
    position: u32,
    unit: CoordinateUnit,
    request_id: Option<u64>,
) -> Result<(Utf8Offset, DualOffset), ContractError> {
    let raw = position as usize;
    let (utf8_offset, utf16_offset) = match unit {
        CoordinateUnit::Utf8Bytes => {
            let utf8 = map
                .validate_utf8(raw)
                .map_err(|err| ContractError::from_engine(request_id, err))?;
            if utf8.get() >= map.utf8_len() {
                return Err(ContractError::from_engine(
                    request_id,
                    Error::InvalidPosition { offset: raw },
                ));
            }
            let utf16 = map
                .utf8_to_utf16(raw)
                .map_err(|err| ContractError::from_engine(request_id, err))?;
            (utf8, utf16)
        }
        CoordinateUnit::Utf16CodeUnits => {
            let utf16 = map
                .validate_utf16(raw)
                .map_err(|err| ContractError::from_engine(request_id, err))?;
            if utf16.get() >= map.utf16_len() {
                return Err(ContractError::from_engine(
                    request_id,
                    Error::InvalidUtf16Position { offset: raw },
                ));
            }
            let utf8 = map
                .utf16_to_utf8(raw)
                .map_err(|err| ContractError::from_engine(request_id, err))?;
            (utf8, utf16)
        }
    };
    let dual = DualOffset {
        utf8: checked_u32_offset(utf8_offset.get(), request_id)?,
        utf16: checked_u32_offset(utf16_offset.get(), request_id)?,
    };
    Ok((utf8_offset, dual))
}

pub(super) fn map_dual_span(
    map: &TextCoordinateMap,
    span: Utf8Span,
    request_id: Option<u64>,
) -> Result<DualSpan, ContractError> {
    let utf16 = map
        .span_utf8_to_utf16(span)
        .map_err(|err| ContractError::from_engine(request_id, err))?;
    Ok(DualSpan {
        utf8: Span {
            start: checked_u32_span(span.start().get(), request_id)?,
            end: checked_u32_span(span.end().get(), request_id)?,
        },
        utf16: Span {
            start: checked_u32_span(utf16.start().get(), request_id)?,
            end: checked_u32_span(utf16.end().get(), request_id)?,
        },
    })
}

/// Validates both boundaries through one precomputed map instead of rescanning the text for every ruby.
pub(super) fn map_span(
    map: &TextCoordinateMap,
    span: Span,
    unit: CoordinateUnit,
    request_id: u64,
) -> Result<DualSpan, ContractError> {
    let start = span.start as usize;
    let end = span.end as usize;
    let invalid = || {
        ContractError::from_engine(
            Some(request_id),
            match unit {
                CoordinateUnit::Utf8Bytes => Error::InvalidSpan { start, end },
                CoordinateUnit::Utf16CodeUnits => Error::InvalidUtf16Span { start, end },
            },
        )
    };
    if start > end {
        return Err(invalid());
    }
    let (utf8, utf16) = match unit {
        CoordinateUnit::Utf8Bytes => {
            let from = map.utf8_to_utf16(start).map_err(|_| invalid())?;
            let to = map.utf8_to_utf16(end).map_err(|_| invalid())?;
            (
                span,
                Span::new(
                    checked_u32_span(from.get(), Some(request_id))?,
                    checked_u32_span(to.get(), Some(request_id))?,
                ),
            )
        }
        CoordinateUnit::Utf16CodeUnits => {
            let from = map.utf16_to_utf8(start).map_err(|_| invalid())?;
            let to = map.utf16_to_utf8(end).map_err(|_| invalid())?;
            (
                Span::new(
                    checked_u32_span(from.get(), Some(request_id))?,
                    checked_u32_span(to.get(), Some(request_id))?,
                ),
                span,
            )
        }
    };
    Ok(DualSpan { utf8, utf16 })
}

pub(super) fn checked_u32_offset(
    value: usize,
    request_id: Option<u64>,
) -> Result<u32, ContractError> {
    u32::try_from(value).map_err(|_| {
        ContractError::new(
            ContractErrorCode::InvalidPosition,
            format!("text offset exceeds u32::MAX: {value}"),
            request_id,
        )
    })
}

pub(super) fn checked_u32_span(
    value: usize,
    request_id: Option<u64>,
) -> Result<u32, ContractError> {
    u32::try_from(value).map_err(|_| {
        ContractError::new(
            ContractErrorCode::InvalidSpan,
            format!("text span offset exceeds u32::MAX: {value}"),
            request_id,
        )
    })
}
