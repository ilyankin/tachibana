//! Adapt the native ruby rules to the v1 dual-coordinate response.
use super::{
    ContractError, CoordinateUnit, DualSpan, ReaderWord, Span, convert_span,
    coordinates::checked_u32_span,
};
use crate::language::ruby;

pub(super) fn by_ruby(
    words: Vec<ReaderWord>,
    text: &str,
    bases: &[(DualSpan, &str)],
    request_id: u64,
) -> Result<Vec<ReaderWord>, ContractError> {
    let bases: Vec<_> = bases
        .iter()
        .map(|(base, reading)| ruby::Ruby {
            base: base.utf8.start as usize..base.utf8.end as usize,
            reading,
        })
        .collect();
    ruby::order(words, |word| {
        let first = &word.hits[0];
        let inflected = !first.normalizations.is_empty() || !first.transformations.is_empty();
        let span = word.span.utf8.start as usize..word.span.utf8.end as usize;
        let agreement = ruby::agreement(text, span, &word.reading, inflected, &bases);
        if let ruby::Agreement::Agrees { end } = agreement {
            let covered = Span::new(
                word.span.utf8.start,
                checked_u32_span(end, Some(request_id))?,
            );
            word.span = convert_span(text, covered, CoordinateUnit::Utf8Bytes)
                .map_err(|error| error.for_request(request_id))?;
        }
        Ok(agreement)
    })
}
