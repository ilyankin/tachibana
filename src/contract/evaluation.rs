//! Temporary projection for paired v1/v2 evaluation. Only loaded articles populate the visible sections.
//! Keep this outside the timer and reuse the host conversions until the v2 host owns them.
use super::{
    Article, ContractError, DualOffset, EntryRef, ReaderCard, ReaderCardsResponse, ReaderSection,
    ReaderWord, Tag, TermMeta, analysis, coordinates::map_dual_span, runtime::convert_japanese_hit,
};
use crate::{Cards, ContextRanking, LimitReason, TermKey, TextCoordinateMap};

pub(crate) fn project(
    map: &TextCoordinateMap,
    position: DualOffset,
    cards: &Cards,
    context: Option<&ContextRanking>,
) -> Result<ReaderCardsResponse, ContractError> {
    let dual = |span| map_dual_span(map, span, None);
    let tags = |values: &[crate::Tag]| values.iter().cloned().map(Tag::from).collect();
    let mut projected = Vec::with_capacity(cards.cards().len());
    for card in cards.cards() {
        let word = card.word();
        let key = TermKey::new(word.term(), word.reading());
        let mut evidence: Vec<_> = word.entries().iter().flat_map(|e| e.evidence()).collect();
        evidence.sort_by_key(|e| e.rank());
        let hits = evidence
            .into_iter()
            .map(|e| convert_japanese_hit(map, e.hit(), None))
            .collect::<Result<_, _>>()?;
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
        projected.push(ReaderCard {
            meta: TermMeta::from_engine(&key, card.meta().clone()),
            word: ReaderWord {
                term: key.term,
                reading: key.reading,
                span: dual(word.span())?,
                hits,
            },
            term_tags: tags(card.term_tags()),
            sections,
        });
    }
    Ok(ReaderCardsResponse {
        request_id: 0,
        resolved_position: position,
        highlight: cards.highlight().map(dual).transpose()?,
        token: match cards.token() {
            Some(token) => Some(analysis::info(token, dual(token.span)?)),
            None => None,
        },
        context: context.cloned(),
        limits_reached: cards
            .limits_reached()
            .iter()
            .filter_map(|limit| match limit {
                LimitReason::Lookup(limit) => Some(*limit),
                LimitReason::LemmaHits | LimitReason::MaxWords => None,
            })
            .collect(),
        cards: projected,
    })
}
