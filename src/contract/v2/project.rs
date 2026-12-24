//! Build the same wire word for eager and lazy loads. Preserve original evidence order across sections.
use super::{LookupDecision, SelectedWord, SelectedWordId, bound::json_upper_bound, fail};
use crate::contract::{
    Article, ContractError, ContractErrorCode as Code, DictionarySection, DualOffset, EntryRef,
    Tag, TermMeta, WordDetails, analysis, coordinates::map_dual_span,
    runtime::convert_japanese_hit,
};
use crate::{
    ContextStatus, LimitReason, LoadedWord as NativeLoadedWord, MatchOrigin, OwnedResolution,
    OwnedWord, TermKey, TextCoordinateMap,
};
use std::io;

pub(crate) fn decision(
    map: &TextCoordinateMap,
    position: DualOffset,
    s: &OwnedResolution,
) -> Result<LookupDecision, ContractError> {
    let dual = |span| map_dual_span(map, span, None);
    Ok(LookupDecision {
        resolved_position: position,
        highlight: s.highlight().map(dual).transpose()?,
        token: s
            .token()
            .map(|t| dual(t.span).map(|span| analysis::info(t, span)))
            .transpose()?,
        context_status: match s.context_status() {
            ContextStatus::Applied => "Applied",
            ContextStatus::Disabled => "Disabled",
            ContextStatus::Failed => "Failed",
            ContextStatus::Unavailable => "Unavailable",
        }
        .into(),
        outcome: if !s.words().is_empty() {
            "Found"
        } else if s.token().is_some() {
            "TokenOnly"
        } else {
            "NoMatch"
        }
        .into(),
        limits_reached: s
            .limits_reached()
            .iter()
            .map(|limit| {
                match limit {
                    LimitReason::Lookup(l) => l.as_str(),
                    LimitReason::LemmaHits => "LemmaHits",
                    LimitReason::MaxWords => "MaxWords",
                }
                .to_owned()
            })
            .collect(),
    })
}

pub(crate) fn selected_word(
    map: &TextCoordinateMap,
    id: SelectedWordId,
    word: &OwnedWord,
) -> Result<SelectedWord, ContractError> {
    let (span, hits, origins) = word_evidence(map, word)?;
    Ok(SelectedWord {
        id,
        term: word.term().into(),
        reading: word.reading().into(),
        span,
        hits,
        origins,
    })
}

fn word_evidence(
    map: &TextCoordinateMap,
    word: &OwnedWord,
) -> Result<
    (
        crate::contract::DualSpan,
        Vec<crate::contract::JapaneseLookupHit>,
        Vec<String>,
    ),
    ContractError,
> {
    let mut evidence: Vec<_> = word.entries().iter().flat_map(|e| e.evidence()).collect();
    evidence.sort_by_key(|e| e.rank());
    let mut hits = Vec::with_capacity(evidence.len());
    let mut origins = Vec::with_capacity(evidence.len());
    for e in evidence {
        hits.push(convert_japanese_hit(map, e.hit(), None)?);
        origins.push(
            match e.origin() {
                MatchOrigin::Direct => "Direct",
                MatchOrigin::Lemma => "Lemma",
                MatchOrigin::Normalized => "Normalized",
                MatchOrigin::AuxiliaryLemma => "AuxiliaryLemma",
            }
            .into(),
        );
    }
    Ok((map_dual_span(map, word.span(), None)?, hits, origins))
}

pub(crate) fn word_details_from_selected(
    loaded: &NativeLoadedWord,
    chosen: &SelectedWord,
) -> WordDetails {
    assemble_details(
        loaded,
        chosen.term.clone(),
        chosen.reading.clone(),
        chosen.span,
        chosen.hits.clone(),
    )
}

pub(crate) fn word_details(
    map: &TextCoordinateMap,
    loaded: &NativeLoadedWord,
) -> Result<WordDetails, ContractError> {
    let word = loaded.word();
    let (span, hits, _) = word_evidence(map, word)?;
    Ok(assemble_details(
        loaded,
        word.term().into(),
        word.reading().into(),
        span,
        hits,
    ))
}

fn assemble_details(
    loaded: &NativeLoadedWord,
    term: String,
    reading: String,
    span: crate::contract::DualSpan,
    hits: Vec<crate::contract::JapaneseLookupHit>,
) -> WordDetails {
    let key = TermKey::new(&term, &reading);
    let tags = |values: &[crate::Tag]| values.iter().cloned().map(Tag::from).collect();
    let sections = loaded
        .sections()
        .iter()
        .map(|section| DictionarySection {
            snapshot_id: section.snapshot_id().as_str().into(),
            dictionary_id: section.dictionary_id().as_str().into(),
            title: section.title().into(),
            tags: tags(section.tags()),
            articles: section
                .articles()
                .iter()
                .map(|a| Article::from_engine(&EntryRef::from(a.entry()), a.body()))
                .collect(),
        })
        .collect();
    WordDetails {
        term,
        reading,
        span,
        hits,
        meta: TermMeta::from_engine(&key, loaded.meta().clone()),
        term_tags: tags(loaded.term_tags()),
        sections,
    }
}

/// Accept a response within `limit` bytes of JSON. Only a response near the limit is formatted to get its exact size.
pub(super) fn check_size(value: &impl serde::Serialize, limit: usize) -> Result<(), ContractError> {
    if json_upper_bound(value).is_some_and(|bound| bound <= limit) {
        return Ok(());
    }
    measure(value, limit).map(drop)
}

// Count encoded bytes without allocating a second copy of a possibly large response.
pub(super) fn measure(value: &impl serde::Serialize, limit: usize) -> Result<usize, ContractError> {
    struct Counter(usize);
    impl io::Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0 = self
                .0
                .checked_sub(bytes.len())
                .ok_or_else(|| io::Error::other("response too large"))?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut remaining = Counter(limit);
    serde_json::to_writer(&mut remaining, value).map_err(|e| {
        if e.is_io() {
            fail(Code::ResponseTooLarge)
        } else {
            fail(Code::CorruptData)
        }
    })?;
    Ok(limit - remaining.0)
}
