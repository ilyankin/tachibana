//! Migration scoring view shared by measured v2 cards and native replay.
use super::{
    ContractError, DualOffset, ReaderCardsResponse, analysis, coordinates::map_dual_span,
    v2::project as wire,
};
use crate::{Cards, ContextRanking, LimitReason, TextCoordinateMap};

pub(crate) fn project(
    map: &TextCoordinateMap,
    position: DualOffset,
    cards: &Cards,
    context: Option<&ContextRanking>,
) -> Result<ReaderCardsResponse, ContractError> {
    let dual = |span| map_dual_span(map, span, None);
    let projected = cards
        .cards()
        .iter()
        .map(|card| Ok(wire::card(card, wire::word(map, card.word())?.0)))
        .collect::<Result<_, ContractError>>()?;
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

pub(crate) fn measured(
    response: super::CardsResponse,
    selection: &crate::OwnedResolution,
) -> ReaderCardsResponse {
    ReaderCardsResponse {
        request_id: 0,
        resolved_position: response.decision.resolved_position,
        highlight: response.decision.highlight,
        token: response.decision.token,
        context: selection.context_ranking().cloned(),
        limits_reached: selection
            .limits_reached()
            .iter()
            .filter_map(|l| match l {
                LimitReason::Lookup(l) => Some(*l),
                _ => None,
            })
            .collect(),
        cards: response.cards,
    }
}

pub(crate) fn matches_decision(
    map: &TextCoordinateMap,
    position: DualOffset,
    decision: &super::ReaderDecision,
    selection: &crate::OwnedResolution,
) -> Result<bool, ContractError> {
    Ok(*decision == wire::decision(map, position, selection)?)
}
