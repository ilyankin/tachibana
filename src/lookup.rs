use crate::{
    CancellationToken, Error, LookupHit, LookupSession, Utf8Offset, Utf8Span, language::japanese,
    storage::filter::FxHashMap,
};
use serde::{Deserialize, Serialize};

const SQL_BATCH_CANDIDATES: usize = 64;

/// Budgets for direct source-text lookup. Lengths count Unicode scalar values,
/// not UTF-8 bytes or grapheme clusters. Always direct-only; use
/// `JapaneseLookupOptions` for the separate morphological pipeline. The same type is the serialized contract option;
/// a missing field takes its default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(default)]
#[non_exhaustive]
pub struct LookupAtOptions {
    #[cfg_attr(feature = "uniffi", uniffi(default = 20))]
    pub limit: u32,
    /// Maximum candidate length; supported range is 1..=256.
    #[cfg_attr(feature = "uniffi", uniffi(default = 32))]
    pub max_word_chars: u32,
    #[cfg_attr(feature = "uniffi", uniffi(default = 1024))]
    pub max_candidates: u32,
}

impl Default for LookupAtOptions {
    fn default() -> Self {
        Self {
            limit: 20,
            max_word_chars: 32,
            max_candidates: 1024,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[non_exhaustive]
pub enum LookupAtLimit {
    /// The contiguous word-character run permits candidates longer than allowed.
    WordLength,
    Candidates,
    Results,
}

impl LookupAtLimit {
    /// Stable identifier shared by serialized results and foreign-language adapters.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WordLength => "WordLength",
            Self::Candidates => "Candidates",
            Self::Results => "Results",
        }
    }
}

#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct LookupAtHit {
    pub hit: LookupHit,
    pub span: Utf8Span,
}

#[derive(Debug)]
#[non_exhaustive]
pub struct LookupAtResults {
    pub hits: Vec<LookupAtHit>,
    /// A bounded miss does not prove absence outside the explored candidates.
    pub limits_reached: Vec<LookupAtLimit>,
    pub candidates_searched: u32,
}

impl LookupAtResults {
    pub fn truncated(&self) -> bool {
        !self.limits_reached.is_empty()
    }
}

pub(crate) fn lookup_at(
    session: &LookupSession,
    text: &str,
    position: Utf8Offset,
    options: &LookupAtOptions,
    cancellation: &CancellationToken,
) -> Result<LookupAtResults, Error> {
    // The limit plus one is the probe row of the search; checked in u32, so that 32-bit targets agree.
    options
        .limit
        .checked_add(1)
        .filter(|_| options.limit > 0)
        .ok_or(Error::InvalidLimit)?;
    let limit = options.limit as usize;
    if !(1..=256).contains(&options.max_word_chars) {
        return Err(Error::InvalidLookupOptions(
            "max_word_chars must be in 1..=256",
        ));
    }
    if options.max_candidates == 0 {
        return Err(Error::InvalidLookupOptions(
            "max_candidates must be positive",
        ));
    }
    cancellation.check()?;
    let candidates = japanese::candidates(
        text,
        position,
        options.max_word_chars as usize,
        options.max_candidates as usize,
        false,
        cancellation,
    )?;
    let mut result = LookupAtResults {
        hits: Vec::new(),
        limits_reached: Vec::new(),
        candidates_searched: 0,
    };
    if candidates.word_length_limited {
        result.limits_reached.push(LookupAtLimit::WordLength);
    }
    if candidates.candidate_limited {
        result.limits_reached.push(LookupAtLimit::Candidates);
    }
    let initial_remaining = limit.max(1);
    let mut cache: FxHashMap<&str, Vec<LookupHit>> = FxHashMap::default();
    let mut new_keys: Vec<(&str, Option<crate::InflectionClass>)> = Vec::new();
    for spans in candidates.spans.chunks(SQL_BATCH_CANDIDATES) {
        new_keys.clear();
        for span in spans {
            let key = &text[span.range()];
            if !cache.contains_key(key) && !new_keys.iter().any(|&(k, _)| k == key) {
                new_keys.push((key, None));
            }
        }
        if !new_keys.is_empty() {
            cancellation.check()?;
            let batch = session.lookup_conditioned_batch(&new_keys, initial_remaining)?;
            for ((key, _), hits) in new_keys.iter().zip(batch) {
                cache.insert(key, hits);
            }
        }
        for &span in spans {
            cancellation.check()?;
            let remaining = limit - result.hits.len();
            let hits = cache
                .get(&text[span.range()])
                .map_or(&[][..], Vec::as_slice);
            result.candidates_searched += 1;
            let overflow = hits.len() > remaining;
            result.hits.extend(
                hits.iter()
                    .take(remaining)
                    .cloned()
                    .map(|hit| LookupAtHit { hit, span }),
            );
            if overflow {
                result.limits_reached.push(LookupAtLimit::Results);
                return Ok(result);
            }
        }
    }
    cancellation.check()?;
    result.hits.truncate(limit);
    Ok(result)
}
