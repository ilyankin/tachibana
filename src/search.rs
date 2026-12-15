//! Low-level exact, prefix, morphological, and `FormOf` retrieval types.
//!
//! Ordinary reader lookups use [`crate::LookupSession::at`] and [`crate::LookupSession::search`].
//! This module exposes the lower-level options, hits, normalization rules, deinflection steps,
//! context ranking metadata, and `FormOf` traversal types used by direct retrieval methods on
//! [`crate::LookupSession`].

pub use crate::context::{ContextFallback, ContextPromotion, ContextRanking};
pub use crate::form_of::{
    FormOfLimit, FormOfLink, FormOfOptions, FormOfOutcome, FormOfPath, FormOfResolution, FormOfStep,
};
pub use crate::installation::{LookupHit, LookupResults, MatchKind};
pub use crate::japanese_lookup::{
    ContextPolicies, JapaneseLookupHit, JapaneseLookupLimit, JapaneseLookupOptions,
    JapaneseLookupResults, JapaneseLookupStats, JapaneseRanking, MorphologyGroups,
};
pub use crate::language::cost::TransformationRanking;
pub use crate::language::deinflect::{DeinflectionStep, Inflection, InflectionClass};
pub use crate::language::normalize::{NormalizationOptions, NormalizationRule, NormalizationStep};
pub use crate::lookup::{LookupAtHit, LookupAtLimit, LookupAtOptions, LookupAtResults};
