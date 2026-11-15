//! A hit of the pool with what the rules ask about it.

use crate::{DeinflectionStep, EntryRef, JapaneseLookupHit, NormalizationStep};
use std::ops::Range;

pub(super) struct Candidate<'a> {
    pub span: Range<usize>,
    pub surface: &'a str,
    pub term: &'a str,
    /// Hit entry, then every FormOf target, as (term, reading).
    pub entries: Vec<(&'a str, &'a str)>,
    pub has_form_of: bool,
    pub article: &'a EntryRef,
    pub steps: &'a [DeinflectionStep],
    pub normalizations: &'a [NormalizationStep],
}

impl<'a> Candidate<'a> {
    pub(super) fn new(text: &'a str, found: &'a JapaneseLookupHit) -> Self {
        let targets = found.form_of.iter().flat_map(|path| &path.steps);
        Self {
            span: found.span.range(),
            surface: &text[found.span.range()],
            term: &found.hit.term,
            entries: std::iter::once((found.hit.term.as_str(), found.hit.reading.as_str()))
                .chain(
                    targets.map(|step| (step.target.term.as_str(), step.target.reading.as_str())),
                )
                .collect(),
            has_form_of: found.form_of.iter().any(|path| !path.steps.is_empty()),
            article: &found.hit.entry,
            steps: &found.transformations,
            normalizations: &found.normalizations,
        }
    }

    pub(super) fn literal(&self) -> bool {
        self.steps.is_empty() && self.normalizations.is_empty() && self.term == self.surface
    }

    /// The surface is the headword or its reading, with no inflection or normalization in between.
    pub(super) fn exact(&self) -> bool {
        self.steps.is_empty()
            && self.normalizations.is_empty()
            && (self.term == self.surface
                || self
                    .entries
                    .first()
                    .is_some_and(|&(_, reading)| reading == self.surface))
    }

    /// Final word of a coherent normalization chain starting at the surface.
    pub(super) fn normalization_target(&self) -> Option<&'a str> {
        let mut word = self.surface;
        for step in self.normalizations {
            if step.from != word {
                return None;
            }
            word = &step.to;
        }
        Some(word)
    }

    pub(super) fn canonical_normalization(&self) -> Option<&'a str> {
        if !self.steps.is_empty() || self.normalizations.is_empty() {
            return None;
        }
        self.normalization_target()
    }
}
