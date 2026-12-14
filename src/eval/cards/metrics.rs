//! The primary tap has one vote per case. Extra taps measure robustness within a labeled word.
use super::{Case, LatencySummary, Target, Variant};
use crate::{JapaneseLookupOptions, eval::CountAndRate};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Metrics {
    pub cases: usize,
    pub coverage_gaps: usize,
    /// Number of divergent taps, including interior taps.
    #[serde(default)]
    pub replay_divergences: usize,
    pub hit_recall: CountAndRate,
    pub grouped_span_miss: CountAndRate,
    pub article_top_1: CountAndRate,
    pub article_recall: CountAndRate,
    pub word_top_1: CountAndRate,
    pub word_recall: CountAndRate,
    pub card_top_1: CountAndRate,
    pub card_top_3: CountAndRate,
    pub card_recall: CountAndRate,
    pub recovered: CountAndRate,
    pub lost: CountAndRate,
    pub card_span: CountAndRate,
    pub highlight_span: CountAndRate,
    pub spelling_top_1: CountAndRate,
    pub sense_top_1: CountAndRate,
    pub incorrect_empty: CountAndRate,
    pub correct_empty: CountAndRate,
    pub false_positive: CountAndRate,
    pub forbidden_hit: CountAndRate,
    pub all_character_span: CountAndRate,
    pub all_character_top_1: CountAndRate,
    pub token_only: CountAndRate,
    pub repeated_article_top_1: CountAndRate,
}

fn record(metric: &mut CountAndRate, success: bool) {
    *metric = CountAndRate::new(metric.count + usize::from(success), metric.total + 1);
}

impl Metrics {
    fn add(&mut self, target: &Target, row: &Case) {
        let case = target.case;
        let tap = &row.taps[0];
        self.cases += 1;
        self.replay_divergences += row.taps.iter().filter(|tap| tap.replay_diverged).count();
        record(
            &mut self.repeated_article_top_1,
            tap.cards
                .first()
                .is_some_and(super::ShownWord::has_repeated_article),
        );
        record(
            &mut self.token_only,
            tap.cards.is_empty() && tap.token.is_some(),
        );
        if !case.forbidden_spans.is_empty() || !case.forbidden_lemmas.is_empty() {
            record(&mut self.forbidden_hit, tap.forbidden_hit);
        }
        if case.is_negative() {
            record(&mut self.false_positive, tap.false_positive);
            if target.expects_empty() {
                record(&mut self.correct_empty, tap.cards.is_empty());
            }
            return;
        }
        record(&mut self.card_span, tap.span_exact);
        record(&mut self.highlight_span, tap.highlight_exact);
        if let Some(hit) = tap.spelling_correct {
            record(&mut self.spelling_top_1, hit);
        }
        if let Some(hit) = tap.sense_correct {
            record(&mut self.sense_top_1, hit);
        }
        if case.card_labels.tap_span.is_some() {
            for t in &row.taps {
                record(&mut self.all_character_span, t.span_exact);
                if case.in_dictionary() {
                    record(&mut self.all_character_top_1, t.card_rank == Some(1));
                }
            }
        }
        if !case.in_dictionary() {
            self.coverage_gaps += 1;
            return;
        }
        record(&mut self.article_top_1, tap.article_rank == Some(1));
        record(&mut self.article_recall, tap.article_rank.is_some());
        record(&mut self.card_top_1, tap.card_rank == Some(1));
        record(&mut self.card_top_3, tap.card_rank.is_some_and(|r| r <= 3));
        record(&mut self.card_recall, tap.card_rank.is_some());
        record(&mut self.incorrect_empty, tap.cards.is_empty());
        if tap.replay_diverged {
            return;
        }
        record(&mut self.hit_recall, tap.hit_found);
        if tap.hit_found {
            record(&mut self.grouped_span_miss, tap.word_rank.is_none());
        }
        record(&mut self.word_top_1, tap.word_rank == Some(1));
        record(&mut self.word_recall, tap.word_rank.is_some());
        if tap.word_rank.is_some() {
            record(&mut self.lost, tap.card_rank.is_none());
        } else {
            record(&mut self.recovered, tap.card_rank.is_some());
        }
    }
}

pub(super) fn summarize(
    reader_options: JapaneseLookupOptions,
    latency: LatencySummary,
    targets: &[Target],
    cases: Vec<Case>,
) -> Variant {
    let mut overall = Metrics::default();
    let mut by_split = BTreeMap::new();
    let mut by_phenomenon = BTreeMap::new();
    for (target, row) in targets.iter().zip(&cases) {
        overall.add(target, row);
        by_split
            .entry(row.split)
            .or_insert_with(Metrics::default)
            .add(target, row);
        for phenomenon in target
            .case
            .phenomena
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
        {
            by_phenomenon
                .entry(phenomenon.clone())
                .or_insert_with(Metrics::default)
                .add(target, row);
        }
    }
    Variant {
        reader_options,
        latency,
        overall,
        by_split,
        by_phenomenon,
        cases,
    }
}

/// Pair by the shared verified input order. Keep the IDs, since equal scores can hide opposite changes.
#[derive(Default, Debug, Serialize, Deserialize)]
pub struct Changes {
    pub improved: Vec<String>,
    pub regressed: Vec<String>,
}

impl Changes {
    fn add(&mut self, id: &str, before: bool, after: bool) {
        match (before, after) {
            (false, true) => self.improved.push(id.to_owned()),
            (true, false) => self.regressed.push(id.to_owned()),
            _ => {}
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Comparison {
    pub baseline: String,
    pub variant: String,
    pub split: crate::eval::DatasetSplit,
    pub card_top_1: Changes,
    pub card_top_3: Changes,
    pub card_recall: Changes,
    pub card_span: Changes,
    pub nonempty: Changes,
    pub all_taps_top_1: Changes,
    pub hit_recall: Changes,
    pub article_top_1: Changes,
    pub sense_top_1: Changes,
    pub spelling_top_1: Changes,
    pub negative_correct: Changes,
    pub no_forbidden_hit: Changes,
    pub no_repeated_article_top_1: Changes,
}

pub(super) fn compare(
    variants: &BTreeMap<String, Variant>,
) -> Result<Vec<Comparison>, crate::Error> {
    let mut result = Vec::new();
    for (name, variant) in variants {
        let base = match name.as_str() {
            "reader_extended" => continue,
            "reader_contextual" => "reader_extended",
            _ => "reader_contextual",
        };
        result.extend(paired(base, name, &variants[base], variant)?);
    }
    Ok(result)
}

pub(super) fn paired(
    base: &str,
    name: &str,
    old: &Variant,
    new: &Variant,
) -> Result<Vec<Comparison>, crate::Error> {
    let mut splits = BTreeMap::new();
    check_cases(old, new)?;
    for (before, after) in old.cases.iter().zip(&new.cases) {
        let c = splits.entry(after.split).or_insert_with(|| Comparison {
            baseline: base.to_owned(),
            variant: name.to_owned(),
            split: after.split,
            card_top_1: Changes::default(),
            card_top_3: Changes::default(),
            card_recall: Changes::default(),
            card_span: Changes::default(),
            nonempty: Changes::default(),
            all_taps_top_1: Changes::default(),
            hit_recall: Changes::default(),
            article_top_1: Changes::default(),
            sense_top_1: Changes::default(),
            spelling_top_1: Changes::default(),
            negative_correct: Changes::default(),
            no_forbidden_hit: Changes::default(),
            no_repeated_article_top_1: Changes::default(),
        });
        let id = &after.id;
        let (a, b) = (&before.taps[0], &after.taps[0]);
        c.no_repeated_article_top_1.add(
            id,
            !a.cards
                .first()
                .is_some_and(super::ShownWord::has_repeated_article),
            !b.cards
                .first()
                .is_some_and(super::ShownWord::has_repeated_article),
        );
        c.no_forbidden_hit
            .add(id, !a.forbidden_hit, !b.forbidden_hit);
        if after.negative {
            c.negative_correct
                .add(id, !a.false_positive, !b.false_positive);
            continue;
        }
        c.card_span.add(id, a.span_exact, b.span_exact);
        if let (Some(old), Some(new)) = (a.sense_correct, b.sense_correct) {
            c.sense_top_1.add(id, old, new);
        }
        if let (Some(old), Some(new)) = (a.spelling_correct, b.spelling_correct) {
            c.spelling_top_1.add(id, old, new);
        }
        if after.in_dictionary {
            c.nonempty.add(id, !a.cards.is_empty(), !b.cards.is_empty());
            if !a.replay_diverged && !b.replay_diverged {
                c.hit_recall.add(id, a.hit_found, b.hit_found);
            }
            c.article_top_1
                .add(id, a.article_rank == Some(1), b.article_rank == Some(1));
            c.all_taps_top_1.add(
                id,
                before.taps.iter().all(|t| t.card_rank == Some(1)),
                after.taps.iter().all(|t| t.card_rank == Some(1)),
            );
            c.card_top_1
                .add(id, a.card_rank == Some(1), b.card_rank == Some(1));
            c.card_top_3.add(
                id,
                a.card_rank.is_some_and(|r| r <= 3),
                b.card_rank.is_some_and(|r| r <= 3),
            );
            c.card_recall
                .add(id, a.card_rank.is_some(), b.card_rank.is_some());
        }
    }
    Ok(splits.into_values().collect())
}

pub(super) fn check_cases(old: &Variant, new: &Variant) -> Result<(), crate::Error> {
    if old.cases.len() != new.cases.len() {
        return Err(crate::Error::InvalidLookupOptions(
            "card case counts differ",
        ));
    }
    for (before, after) in old.cases.iter().zip(&new.cases) {
        if before.id != after.id
            || before.split != after.split
            || before.negative != after.negative
            || before.in_dictionary != after.in_dictionary
            || before.taps.is_empty()
            || before
                .taps
                .iter()
                .map(|t| t.position)
                .ne(after.taps.iter().map(|t| t.position))
        {
            return Err(crate::Error::InvalidLookupOptions(
                "card cases or taps differ",
            ));
        }
    }
    Ok(())
}
