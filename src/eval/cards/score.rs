//! Match only displayed articles against the pinned dictionary. A FormOf target in a hit
//! does not by itself put that article in a section of the popup.
use super::{Target, invalid};
use crate::{
    ContextRanking, JapaneseLookupLimit,
    contract::{
        ContractError, CoordinateUnit, DualOffset, DualSpan, ReaderCardsResponse, ReaderWord,
        SourceLocation, TokenInfo, convert_span,
    },
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct ArticleKey {
    pub snapshot_id: String,
    pub bank: u64,
    pub row: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Card {
    pub term: String,
    pub reading: String,
    pub span: DualSpan,
    pub articles: Vec<ArticleKey>,
}

impl Card {
    /// Multiple hits can refer to one row on different spans. Count repeats only within a card.
    pub fn has_repeated_article(&self) -> bool {
        let mut seen = std::collections::HashSet::new();
        self.articles.iter().any(|key| !seen.insert(key))
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Tap {
    pub position: DualOffset,
    /// An independent observation disagreed with the timed response. Pre-filter scores are unavailable.
    #[serde(default)]
    pub replay_diverged: bool,
    /// Native status of the measured call. The v1 wire format cannot distinguish failed and absent analysis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_status: Option<crate::ContextStatus>,
    /// One-based rank in the native selection. Unobserved in the v1 section.
    #[serde(default)]
    pub resolved_rank: Option<usize>,
    /// Native recovery can exhaust a separate budget that the v1 wire format lacks.
    #[serde(default)]
    pub lemma_hits_exhausted: bool,
    pub highlight: Option<DualSpan>,
    pub token: Option<TokenInfo>,
    pub context: Option<ContextRanking>,
    pub limits_reached: Vec<JapaneseLookupLimit>,
    pub first_word: Option<String>,
    /// A direct hit has its own span, which grouping may replace with another hit's span.
    pub hit_found: bool,
    /// Correct dictionary article anywhere on this card, ignoring its displayed span.
    pub article_rank: Option<usize>,
    /// One-based position among grouped words before article loading.
    pub word_rank: Option<usize>,
    /// One-based position of the first card containing an accepted article on an accepted span.
    pub card_rank: Option<usize>,
    pub span_exact: bool,
    pub highlight_exact: bool,
    pub spelling_correct: Option<bool>,
    pub sense_correct: Option<bool>,
    pub false_positive: bool,
    pub forbidden_hit: bool,
    pub cards: Vec<Card>,
}

impl Target<'_> {
    fn span(&self, span: DualSpan) -> bool {
        self.case
            .accepted_spans
            .contains(&[span.utf8.start as usize, span.utf8.end as usize])
    }

    pub(super) fn accepts(
        &self,
        snapshot: &str,
        source: &SourceLocation,
        term: &str,
        reading: &str,
    ) -> bool {
        self.snapshot == snapshot
            && self.case.accepted_entries.iter().any(|e| {
                e.bank == source.bank
                    && e.row == source.row
                    && e.term == term
                    && e.reading == reading
            })
    }

    fn check_span(&self, span: DualSpan) -> Result<(), ContractError> {
        if convert_span(&self.case.source_text, span.utf8, CoordinateUnit::Utf8Bytes)? != span {
            return Err(invalid(self.case, "inconsistent UTF-8 and UTF-16 spans"));
        }
        Ok(())
    }
    fn forbidden(&self, word: &ReaderWord) -> bool {
        let case = self.case;
        let span = [word.span.utf8.start as usize, word.span.utf8.end as usize];
        !(case.forbidden_spans.is_empty() && case.forbidden_lemmas.is_empty())
            && (case.forbidden_spans.is_empty() || case.forbidden_spans.contains(&span))
            && (case.forbidden_lemmas.is_empty() || case.forbidden_lemmas.contains(&word.term))
    }

    pub(super) fn expects_empty(&self) -> bool {
        let c = self.case;
        c.is_negative()
            && c.forbidden_spans.is_empty()
            && c.forbidden_lemmas.is_empty()
            && c.accepted_spans.is_empty()
            && c.accepted_entries.is_empty()
    }
}

pub(super) fn compare_words(target: &Target, words: &[ReaderWord], tap: &mut Tap) {
    tap.first_word = words.first().map(|w| w.term.clone());
    for (index, word) in words.iter().enumerate() {
        for found in &word.hits {
            let hit = &found.hit;
            if target.accepts(&hit.entry.snapshot_id, &hit.source, &hit.term, &hit.reading) {
                tap.hit_found |= target.span(found.span);
                if target.span(word.span) {
                    tap.word_rank.get_or_insert(index + 1);
                }
            }
        }
    }
}

pub(super) fn measure(
    target: &Target,
    response: ReaderCardsResponse,
) -> Result<Tap, ContractError> {
    let case = target.case;
    let labels = &case.card_labels;
    if let Some(span) = response.highlight {
        target.check_span(span)?;
    }
    if let Some(token) = &response.token {
        target.check_span(token.span)?;
    }
    let mut forbidden_hit = false;
    let mut card_rank = None;
    let mut article_rank = None;
    let mut first_article = false;
    let mut false_positive = target.expects_empty() && !response.cards.is_empty();
    let mut cards = Vec::new();
    for (index, card) in response.cards.into_iter().enumerate() {
        let word = card.word;
        target.check_span(word.span)?;
        let mut accepted = false;
        let mut articles = Vec::new();
        for article in card.sections.into_iter().flat_map(|s| s.articles) {
            let snapshot_id = article.entry.snapshot_id;
            let matches = target.accepts(
                &snapshot_id,
                &article.source,
                &article.term,
                &article.reading,
            );
            if index == 0 && articles.is_empty() {
                first_article = matches;
            }
            accepted |= matches;
            articles.push(ArticleKey {
                snapshot_id,
                bank: article.source.bank,
                row: article.source.row,
            });
        }
        if accepted {
            article_rank.get_or_insert(index + 1);
        }
        if accepted && target.span(word.span) {
            card_rank.get_or_insert(index + 1);
        }
        forbidden_hit |= target.forbidden(&word);
        if case.is_negative() && index == 0 {
            false_positive |= (!case.accepted_spans.is_empty() && !target.span(word.span))
                || (!case.accepted_entries.is_empty() && !accepted);
        }
        cards.push(Card {
            term: word.term,
            reading: word.reading,
            span: word.span,
            articles,
        });
    }
    let span_exact = cards.first().is_some_and(|card| target.span(card.span));
    let highlight_exact = response.highlight.is_some_and(|span| target.span(span));
    let spelling_correct = (!labels.preferred_spellings.is_empty()).then(|| {
        cards
            .first()
            .is_some_and(|card| labels.preferred_spellings.contains(&card.term))
    });
    Ok(Tap {
        position: response.resolved_position,
        replay_diverged: false,
        context_status: None,
        resolved_rank: None,
        lemma_hits_exhausted: false,
        highlight: response.highlight,
        token: response.token,
        context: response.context,
        limits_reached: response.limits_reached,
        first_word: None,
        word_rank: None,
        hit_found: false,
        article_rank,
        card_rank,
        span_exact,
        highlight_exact,
        spelling_correct,
        sense_correct: labels.sense_annotated.then_some(first_article),
        false_positive: case.is_negative() && (false_positive || forbidden_hit),
        forbidden_hit,
        cards,
    })
}
