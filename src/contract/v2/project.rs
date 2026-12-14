//! Build the same wire word for eager and lazy loads. Preserve original evidence order across sections.
use super::{ReaderDecision, fail};
use crate::contract::{
    Article, ContractError, ContractErrorCode as Code, DualOffset, EntryRef, ReaderCard,
    ReaderSection, ReaderWord, Tag, TermMeta, analysis, coordinates::map_dual_span,
    runtime::convert_japanese_hit,
};
use crate::{
    Card, ContextStatus, LimitReason, MatchOrigin, OwnedResolution, ResolvedWord, TermKey,
    TextCoordinateMap,
};
use std::io;

pub(crate) fn decision(
    map: &TextCoordinateMap,
    position: DualOffset,
    s: &OwnedResolution,
) -> Result<ReaderDecision, ContractError> {
    let dual = |span| map_dual_span(map, span, None);
    Ok(ReaderDecision {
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

pub(crate) fn word(
    map: &TextCoordinateMap,
    word: &ResolvedWord,
) -> Result<(ReaderWord, Vec<String>), ContractError> {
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
    Ok((
        ReaderWord {
            term: word.term().into(),
            reading: word.reading().into(),
            span: map_dual_span(map, word.span(), None)?,
            hits,
        },
        origins,
    ))
}
pub(crate) fn card(card: &Card, word: ReaderWord) -> ReaderCard {
    let key = TermKey::new(&word.term, &word.reading);
    let tags = |values: &[crate::Tag]| values.iter().cloned().map(Tag::from).collect();
    let sections = card
        .sections()
        .iter()
        .map(|section| ReaderSection {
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
    ReaderCard {
        meta: TermMeta::from_engine(&key, card.meta().clone()),
        word,
        term_tags: tags(card.term_tags()),
        sections,
    }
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
