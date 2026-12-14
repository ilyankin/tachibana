//! Bounded traversal of dictionary-provided links, without loading article bodies.

use crate::{
    CancellationToken, EntryId, EntryRef, Error, LookupHit, LookupSession, SnapshotId,
    model::FormOf, ranking::Score, storage::filter::FxHashMap,
};
use serde::{Deserialize, Serialize};

/// Budgets of `FormOf` traversal. The same type is the serialized contract option; a missing field takes its default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(default)]
#[non_exhaustive]
pub struct FormOfOptions {
    /// Maximum number of followed links in one path; 0 disables traversal.
    #[cfg_attr(feature = "uniffi", uniffi(default = 8))]
    pub max_depth: u32,
    /// Global budget of source links read across all visited entries and paths.
    #[cfg_attr(feature = "uniffi", uniffi(default = 64))]
    pub max_links: u32,
    /// Global budget of matching target entries followed, including cycle edges.
    #[cfg_attr(feature = "uniffi", uniffi(default = 128))]
    pub max_targets: u32,
}

impl Default for FormOfOptions {
    fn default() -> Self {
        Self {
            max_depth: 8,
            max_links: 64,
            max_targets: 128,
        }
    }
}

/// Single outgoing `FormOf` reference stored on a dictionary entry.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct FormOfLink {
    /// Entry that declares this `FormOf` link.
    pub source: EntryRef,
    /// Zero-based ordinal among FormOf items, not among all glossary items.
    pub position: u32,
    /// Target term and inflection metadata stored in the link.
    pub form: FormOf,
}

/// One traversed edge from a `FormOf` link to a matching target entry.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct FormOfStep {
    /// Outgoing link followed in this step.
    pub link: FormOfLink,
    /// Matching dictionary entry header within the same snapshot.
    pub target: LookupHit,
}

/// Terminal state of a single [`FormOfPath`].
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum FormOfOutcome {
    /// The final entry has no outgoing FormOf links. Its article may still be empty.
    /// An empty path denotes the original entry, which itself has no links.
    Terminal,
    /// No entry in the snapshot matched the link's target term.
    MissingTarget(FormOfLink),
    /// The last step returns to an ancestor entry in this path.
    Cycle,
    /// Following this link would exceed [`FormOfOptions::max_depth`].
    DepthLimit(FormOfLink),
    /// This entry has additional outgoing links not included in the global budget.
    LinkLimit(EntryRef),
    /// Additional matching targets for this link were not followed.
    TargetLimit(FormOfLink),
}

/// Sequence of followed `FormOf` steps ending in a [`FormOfOutcome`].
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct FormOfPath {
    /// Traversed `FormOf` edges in order from the source entry.
    pub steps: Vec<FormOfStep>,
    /// Reason traversal ended on this path.
    pub outcome: FormOfOutcome,
}

/// Budget reached while resolving `FormOf` links.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[non_exhaustive]
pub enum FormOfLimit {
    /// Maximum path depth ([`FormOfOptions::max_depth`]) was reached.
    Depth,
    /// Global outgoing-link budget ([`FormOfOptions::max_links`]) was exhausted.
    Links,
    /// Global followed-target budget ([`FormOfOptions::max_targets`]) was exhausted.
    Targets,
}

impl FormOfLimit {
    /// Stable identifier shared by serialized results and foreign-language adapters.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Depth => "Depth",
            Self::Links => "Links",
            Self::Targets => "Targets",
        }
    }
}

/// Result of resolving `FormOf` links starting from a single dictionary entry.
#[derive(Debug)]
#[non_exhaustive]
pub struct FormOfResolution {
    /// Always retained, including when every outgoing link is unresolved.
    pub source: EntryRef,
    /// All paths explored from [`Self::source`].
    pub paths: Vec<FormOfPath>,
    /// Distinct budgets hit during resolution.
    pub limits_reached: Vec<FormOfLimit>,
    /// Probe rows used to detect an exceeded budget are not included.
    pub links_read: u32,
    /// Total matching target entries followed across all paths, excluding overflow probe rows.
    pub targets_followed: u32,
}

impl FormOfResolution {
    /// Returns true if any limit in [`Self::limits_reached`] was reached.
    pub fn is_truncated(&self) -> bool {
        !self.limits_reached.is_empty()
    }
}

#[derive(Default)]
pub(crate) struct FormOfBudget {
    pub links_read: u32,
    pub targets_followed: u32,
    pub limits_reached: Vec<FormOfLimit>,
    prefetched: FxHashMap<(SnapshotId, EntryId), PrefetchedRoot>,
}

type TargetRank = (Option<Score>, Option<i64>);

struct PrefetchedRoot {
    links: Limited<(FormOfLink, Option<Limited<LookupHit>>)>,
    rank: TargetRank,
}

struct Limited<T> {
    items: Vec<T>,
    truncated: bool,
}

impl<T> Limited<T> {
    fn read(
        used: &mut u32,
        max: u32,
        fetch: impl FnOnce(usize) -> Result<Vec<T>, Error>,
    ) -> Result<Self, Error> {
        let remaining = (max - *used) as usize;
        let mut items = fetch(remaining + 1)?;
        let truncated = items.len() > remaining;
        items.truncate(remaining);
        *used += items.len() as u32;
        Ok(Self { items, truncated })
    }
}

impl FormOfBudget {
    /// Reserve one-hop rows for a root marked as having FormOf links. The first traversal from this root
    /// reuses them without charging twice. Subsequent traversals still count each path's links and targets.
    pub(crate) fn rank_one_hop(
        &mut self,
        session: &LookupSession,
        source: &EntryRef,
        options: &FormOfOptions,
        frequency: bool,
        cancellation: &CancellationToken,
    ) -> Result<TargetRank, Error> {
        let key = (source.snapshot().clone(), source.id());
        if let Some(root) = self.prefetched.get(&key) {
            return Ok(root.rank.clone());
        }
        if self.links_read == options.max_links {
            mark_limit(self, FormOfLimit::Links);
            return Ok((None, None));
        }
        let links = Limited::read(&mut self.links_read, options.max_links, |limit| {
            session.form_of_links(source, limit)
        })?;
        if links.truncated {
            mark_limit(self, FormOfLimit::Links);
        }
        let mut prefetched = Vec::with_capacity(links.items.len());
        let mut rank: TargetRank = (None, None);
        for link in links.items {
            cancellation.check()?;
            let targets =
                Limited::read(&mut self.targets_followed, options.max_targets, |limit| {
                    if link.form.term.is_empty() {
                        Ok(Vec::new())
                    } else {
                        session.form_of_target_ranks(
                            source.snapshot(),
                            &link.form.term,
                            limit,
                            frequency,
                        )
                    }
                })?;
            if targets.truncated {
                mark_limit(self, FormOfLimit::Targets);
            }
            let mut hits = Vec::with_capacity(targets.items.len());
            for target in targets.items {
                if rank.0.as_ref().is_none_or(|score| target.score > *score) {
                    rank.0 = Some(target.score);
                }
                if let Some(frequency) = target.frequency
                    && rank.1.is_none_or(|best| frequency < best)
                {
                    rank.1 = Some(frequency);
                }
                hits.push(target.hit);
            }
            prefetched.push((
                link,
                Some(Limited {
                    items: hits,
                    truncated: targets.truncated,
                }),
            ));
        }
        self.prefetched.insert(
            key,
            PrefetchedRoot {
                links: Limited {
                    items: prefetched,
                    truncated: links.truncated,
                },
                rank: rank.clone(),
            },
        );
        Ok(rank)
    }
}

enum Work {
    Visit {
        entry: EntryRef,
        path: Vec<FormOfStep>,
    },
    Follow {
        link: FormOfLink,
        path: Vec<FormOfStep>,
        targets: Option<Limited<LookupHit>>,
    },
    Finish(FormOfPath),
}

pub(crate) fn validate_options(options: &FormOfOptions) -> Result<(), Error> {
    for budget in [options.max_links, options.max_targets] {
        budget
            .checked_add(1)
            .filter(|_| budget > 0)
            .ok_or(Error::InvalidLookupOptions(
                "FormOf link/target budgets must be positive and their probe must fit in u32",
            ))?;
    }
    if options.max_depth > 64 {
        return Err(Error::InvalidLookupOptions(
            "FormOf max_depth must be in 0..=64",
        ));
    }
    Ok(())
}

pub(crate) fn resolve(
    session: &LookupSession,
    source: &EntryRef,
    options: &FormOfOptions,
    cancellation: &CancellationToken,
) -> Result<FormOfResolution, Error> {
    validate_options(options)?;
    let mut budget = FormOfBudget::default();
    let paths = resolve_with_budget(session, source, options, cancellation, &mut budget)?;
    Ok(FormOfResolution {
        source: source.clone(),
        paths,
        limits_reached: budget.limits_reached,
        links_read: budget.links_read,
        targets_followed: budget.targets_followed,
    })
}

pub(crate) fn resolve_with_budget(
    session: &LookupSession,
    source: &EntryRef,
    options: &FormOfOptions,
    cancellation: &CancellationToken,
    budget: &mut FormOfBudget,
) -> Result<Vec<FormOfPath>, Error> {
    let check_cancelled = || cancellation.check();
    check_cancelled()?;
    let mut paths = Vec::new();
    let mut work = vec![Work::Visit {
        entry: source.clone(),
        path: Vec::new(),
    }];
    while let Some(item) = work.pop() {
        check_cancelled()?;
        match item {
            Work::Finish(path) => {
                match path.outcome {
                    FormOfOutcome::DepthLimit(_) => mark_limit(budget, FormOfLimit::Depth),
                    FormOfOutcome::LinkLimit(_) => mark_limit(budget, FormOfLimit::Links),
                    FormOfOutcome::TargetLimit(_) => mark_limit(budget, FormOfLimit::Targets),
                    _ => {}
                }
                paths.push(path);
            }
            Work::Visit { entry, path } => {
                let prefetched = if path.is_empty() {
                    budget
                        .prefetched
                        .remove(&(entry.snapshot().clone(), entry.id()))
                } else {
                    None
                };
                let links = if let Some(root) = prefetched {
                    root.links
                } else {
                    // Reserve this batch before descending so siblings share the budget.
                    let links =
                        Limited::read(&mut budget.links_read, options.max_links, |limit| {
                            session.form_of_links(&entry, limit)
                        })?;
                    Limited {
                        items: links.items.into_iter().map(|link| (link, None)).collect(),
                        truncated: links.truncated,
                    }
                };
                if links.truncated {
                    work.push(Work::Finish(FormOfPath {
                        steps: path.clone(),
                        outcome: FormOfOutcome::LinkLimit(entry),
                    }));
                } else if links.items.is_empty() {
                    work.push(Work::Finish(FormOfPath {
                        steps: path.clone(),
                        outcome: FormOfOutcome::Terminal,
                    }));
                }
                for (link, targets) in links.items.into_iter().rev() {
                    work.push(Work::Follow {
                        link,
                        path: path.clone(),
                        targets,
                    });
                }
            }
            Work::Follow {
                link,
                path,
                targets,
            } => {
                if path.len() == options.max_depth as usize {
                    work.push(Work::Finish(FormOfPath {
                        steps: path,
                        outcome: FormOfOutcome::DepthLimit(link),
                    }));
                    continue;
                }
                let targets = if let Some(targets) = targets {
                    targets
                } else {
                    Limited::read(&mut budget.targets_followed, options.max_targets, |limit| {
                        if link.form.term.is_empty() {
                            Ok(Vec::new())
                        } else {
                            session.form_of_targets(source.snapshot(), &link.form.term, limit)
                        }
                    })?
                };
                if targets.truncated {
                    work.push(Work::Finish(FormOfPath {
                        steps: path.clone(),
                        outcome: FormOfOutcome::TargetLimit(link.clone()),
                    }));
                } else if targets.items.is_empty() {
                    work.push(Work::Finish(FormOfPath {
                        steps: path.clone(),
                        outcome: FormOfOutcome::MissingTarget(link.clone()),
                    }));
                }
                for target in targets.items.into_iter().rev() {
                    let cycle = &target.entry == source
                        || path.iter().any(|step| step.target.entry == target.entry);
                    let mut next = path.clone();
                    let entry = target.entry.clone();
                    let has_form_of = target.has_form_of;
                    next.push(FormOfStep {
                        link: link.clone(),
                        target,
                    });
                    work.push(if cycle {
                        Work::Finish(FormOfPath {
                            steps: next,
                            outcome: FormOfOutcome::Cycle,
                        })
                    } else if !has_form_of {
                        Work::Finish(FormOfPath {
                            steps: next,
                            outcome: FormOfOutcome::Terminal,
                        })
                    } else {
                        Work::Visit { entry, path: next }
                    });
                }
            }
        }
    }
    check_cancelled()?;
    Ok(paths)
}

fn mark_limit(budget: &mut FormOfBudget, limit: FormOfLimit) {
    if !budget.limits_reached.contains(&limit) {
        budget.limits_reached.push(limit);
    }
}
