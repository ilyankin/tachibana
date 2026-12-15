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
    #[serde(alias = "card_top_1")]
    pub shown_top_1: CountAndRate,
    #[serde(alias = "card_top_3")]
    pub shown_top_3: CountAndRate,
    #[serde(alias = "card_recall")]
    pub shown_recall: CountAndRate,
    pub recovered: CountAndRate,
    pub lost: CountAndRate,
    #[serde(alias = "card_span")]
    pub shown_span: CountAndRate,
    pub highlight_span: CountAndRate,
    pub spelling_top_1: CountAndRate,
    pub sense_top_1: CountAndRate,
    pub incorrect_empty: CountAndRate,
    pub correct_empty: CountAndRate,
    pub false_positive: CountAndRate,
    pub forbidden_hit: CountAndRate,
    /// Loaded Top-1 at labeled starts, including single-position cases.
    #[serde(default)]
    pub start_top_1: CountAndRate,
    /// Loaded Top-1 strictly inside every accepted span.
    #[serde(default)]
    pub interior_top_1: CountAndRate,
    /// Loaded Top-1 over all labeled positions with dictionary coverage.
    #[serde(default)]
    pub labeled_top_1: CountAndRate,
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
        let tap = &row.positions[0];
        self.cases += 1;
        self.replay_divergences += row
            .positions
            .iter()
            .filter(|tap| tap.replay_diverged)
            .count();
        record(
            &mut self.repeated_article_top_1,
            tap.shown
                .first()
                .is_some_and(super::ShownWord::has_repeated_article),
        );
        record(
            &mut self.token_only,
            tap.shown.is_empty() && tap.token.is_some(),
        );
        if !case.forbidden_spans.is_empty() || !case.forbidden_lemmas.is_empty() {
            record(&mut self.forbidden_hit, tap.forbidden_hit);
        }
        if case.is_negative() {
            record(&mut self.false_positive, tap.false_positive);
            if target.expects_empty() {
                record(&mut self.correct_empty, tap.shown.is_empty());
            }
            return;
        }
        record(&mut self.shown_span, tap.span_exact);
        record(&mut self.highlight_span, tap.highlight_exact);
        if let Some(hit) = tap.spelling_correct {
            record(&mut self.spelling_top_1, hit);
        }
        if let Some(hit) = tap.sense_correct {
            record(&mut self.sense_top_1, hit);
        }
        if case.reader_labels.position_span.is_some() {
            for t in &row.positions {
                record(&mut self.all_character_span, t.span_exact);
                if case.in_dictionary() {
                    record(&mut self.all_character_top_1, t.shown_rank == Some(1));
                }
            }
        }
        if !case.in_dictionary() {
            self.coverage_gaps += 1;
            return;
        }
        if !case.accepted_spans.is_empty() {
            for position in &row.positions {
                let correct = position.shown_rank == Some(1);
                record(&mut self.labeled_top_1, correct);
                let at_start = case
                    .accepted_spans
                    .iter()
                    .any(|span| span[0] == position.position.utf8 as usize);
                if at_start {
                    record(&mut self.start_top_1, correct);
                } else {
                    record(&mut self.interior_top_1, correct);
                }
            }
        }
        record(&mut self.article_top_1, tap.article_rank == Some(1));
        record(&mut self.article_recall, tap.article_rank.is_some());
        record(&mut self.shown_top_1, tap.shown_rank == Some(1));
        record(
            &mut self.shown_top_3,
            tap.shown_rank.is_some_and(|r| r <= 3),
        );
        record(&mut self.shown_recall, tap.shown_rank.is_some());
        record(&mut self.incorrect_empty, tap.shown.is_empty());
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
            record(&mut self.lost, tap.shown_rank.is_none());
        } else {
            record(&mut self.recovered, tap.shown_rank.is_some());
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
    #[serde(alias = "card_top_1")]
    pub shown_top_1: Changes,
    #[serde(alias = "card_top_3")]
    pub shown_top_3: Changes,
    #[serde(alias = "card_recall")]
    pub shown_recall: Changes,
    #[serde(alias = "card_span")]
    pub shown_span: Changes,
    pub nonempty: Changes,
    #[serde(alias = "all_taps_top_1")]
    pub all_positions_top_1: Changes,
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
            shown_top_1: Changes::default(),
            shown_top_3: Changes::default(),
            shown_recall: Changes::default(),
            shown_span: Changes::default(),
            nonempty: Changes::default(),
            all_positions_top_1: Changes::default(),
            hit_recall: Changes::default(),
            article_top_1: Changes::default(),
            sense_top_1: Changes::default(),
            spelling_top_1: Changes::default(),
            negative_correct: Changes::default(),
            no_forbidden_hit: Changes::default(),
            no_repeated_article_top_1: Changes::default(),
        });
        let id = &after.id;
        let (a, b) = (&before.positions[0], &after.positions[0]);
        c.no_repeated_article_top_1.add(
            id,
            !a.shown
                .first()
                .is_some_and(super::ShownWord::has_repeated_article),
            !b.shown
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
        c.shown_span.add(id, a.span_exact, b.span_exact);
        if let (Some(old), Some(new)) = (a.sense_correct, b.sense_correct) {
            c.sense_top_1.add(id, old, new);
        }
        if let (Some(old), Some(new)) = (a.spelling_correct, b.spelling_correct) {
            c.spelling_top_1.add(id, old, new);
        }
        if after.in_dictionary {
            c.nonempty.add(id, !a.shown.is_empty(), !b.shown.is_empty());
            if !a.replay_diverged && !b.replay_diverged {
                c.hit_recall.add(id, a.hit_found, b.hit_found);
            }
            c.article_top_1
                .add(id, a.article_rank == Some(1), b.article_rank == Some(1));
            c.all_positions_top_1.add(
                id,
                before.positions.iter().all(|t| t.shown_rank == Some(1)),
                after.positions.iter().all(|t| t.shown_rank == Some(1)),
            );
            c.shown_top_1
                .add(id, a.shown_rank == Some(1), b.shown_rank == Some(1));
            c.shown_top_3.add(
                id,
                a.shown_rank.is_some_and(|r| r <= 3),
                b.shown_rank.is_some_and(|r| r <= 3),
            );
            c.shown_recall
                .add(id, a.shown_rank.is_some(), b.shown_rank.is_some());
        }
    }
    Ok(splits.into_values().collect())
}

pub(super) fn check_cases(old: &Variant, new: &Variant) -> Result<(), crate::Error> {
    if old.cases.len() != new.cases.len() {
        return Err(crate::Error::InvalidLookupOptions(
            "word case counts differ",
        ));
    }
    for (before, after) in old.cases.iter().zip(&new.cases) {
        if before.id != after.id
            || before.split != after.split
            || before.negative != after.negative
            || before.in_dictionary != after.in_dictionary
            || before.positions.is_empty()
            || before
                .positions
                .iter()
                .map(|t| t.position)
                .ne(after.positions.iter().map(|t| t.position))
        {
            return Err(crate::Error::InvalidLookupOptions(
                "word cases or positions differ",
            ));
        }
    }
    Ok(())
}
