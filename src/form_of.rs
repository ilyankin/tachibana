//! Bounded traversal of dictionary-provided links, without loading article bodies.

use crate::{CancellationToken, EntryRef, Error, LookupHit, LookupSession, model::FormOf};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct FormOfOptions {
    /// Maximum number of followed links in one path; 0 disables traversal.
    pub max_depth: usize,
    /// Global budget of source links read across all visited entries and paths.
    pub max_links: usize,
    /// Global budget of matching target entries followed, including cycle edges.
    pub max_targets: usize,
    pub cancellation: CancellationToken,
}

impl Default for FormOfOptions {
    fn default() -> Self {
        Self {
            max_depth: 8,
            max_links: 64,
            max_targets: 128,
            cancellation: CancellationToken::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormOfLink {
    pub source: EntryRef,
    /// Zero-based ordinal among FormOf items, not among all glossary items.
    pub position: usize,
    pub form: FormOf,
}

#[derive(Debug, Clone)]
pub struct FormOfStep {
    pub link: FormOfLink,
    pub target: LookupHit,
}

#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum FormOfOutcome {
    /// The final entry has no outgoing FormOf links. Its article may still be empty.
    /// An empty path denotes the original entry, which itself has no links.
    Terminal,
    MissingTarget(FormOfLink),
    /// The last step returns to an ancestor entry in this path.
    Cycle,
    DepthLimit(FormOfLink),
    /// This entry has additional outgoing links not included in the global budget.
    LinkLimit(EntryRef),
    /// Additional matching targets for this link were not followed.
    TargetLimit(FormOfLink),
}

#[derive(Debug, Clone)]
pub struct FormOfPath {
    pub steps: Vec<FormOfStep>,
    pub outcome: FormOfOutcome,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(tsify::Tsify))]
#[non_exhaustive]
pub enum FormOfLimit {
    #[serde(rename = "Depth")]
    Depth,
    #[serde(rename = "Links")]
    Links,
    #[serde(rename = "Targets")]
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

#[derive(Debug)]
pub struct FormOfResolution {
    /// Always retained, including when every outgoing link is unresolved.
    pub source: EntryRef,
    pub paths: Vec<FormOfPath>,
    pub limits_reached: Vec<FormOfLimit>,
    /// Probe rows used to detect an exceeded budget are not included.
    pub links_read: usize,
    pub targets_followed: usize,
}

impl FormOfResolution {
    pub fn truncated(&self) -> bool {
        !self.limits_reached.is_empty()
    }
}

#[derive(Default)]
pub(crate) struct FormOfBudget {
    pub links_read: usize,
    pub targets_followed: usize,
    pub limits_reached: Vec<FormOfLimit>,
}

enum Work {
    Visit {
        entry: EntryRef,
        path: Vec<FormOfStep>,
    },
    Follow {
        link: FormOfLink,
        path: Vec<FormOfStep>,
    },
    Finish(FormOfPath),
}

pub(crate) fn validate_options(options: &FormOfOptions) -> Result<(), Error> {
    for budget in [options.max_links, options.max_targets] {
        budget
            .checked_add(1)
            .filter(|&probe| i64::try_from(probe).is_ok())
            .filter(|_| budget > 0)
            .ok_or(Error::InvalidLookupOptions(
                "FormOf link/target budgets must be positive and their probe must fit in i64",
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
) -> Result<FormOfResolution, Error> {
    validate_options(options)?;
    let mut budget = FormOfBudget::default();
    let paths = resolve_with_budget(session, source, options, None, &mut budget)?;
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
    extra_cancellation: Option<&CancellationToken>,
    budget: &mut FormOfBudget,
) -> Result<Vec<FormOfPath>, Error> {
    let check_cancelled = || -> Result<(), Error> {
        if let Some(token) = extra_cancellation {
            token.check()?;
        }
        options.cancellation.check()
    };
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
                let remaining = options.max_links - budget.links_read;
                let mut links = session.form_of_links(&entry, remaining + 1)?;
                if links.len() > remaining {
                    links.truncate(remaining);
                    work.push(Work::Finish(FormOfPath {
                        steps: path.clone(),
                        outcome: FormOfOutcome::LinkLimit(entry),
                    }));
                } else if links.is_empty() {
                    work.push(Work::Finish(FormOfPath {
                        steps: path.clone(),
                        outcome: FormOfOutcome::Terminal,
                    }));
                }
                // Reserve this batch before descending; pending siblings share
                // the same request-wide budget, rather than each getting a new one.
                budget.links_read += links.len();
                for link in links.into_iter().rev() {
                    work.push(Work::Follow {
                        link,
                        path: path.clone(),
                    });
                }
            }
            Work::Follow { link, path } => {
                if path.len() == options.max_depth {
                    work.push(Work::Finish(FormOfPath {
                        steps: path,
                        outcome: FormOfOutcome::DepthLimit(link),
                    }));
                    continue;
                }
                let remaining = options.max_targets - budget.targets_followed;
                let mut targets = if link.form.term.is_empty() {
                    Vec::new()
                } else {
                    session.form_of_targets(source.snapshot(), &link.form.term, remaining + 1)?
                };
                if targets.len() > remaining {
                    targets.truncate(remaining);
                    work.push(Work::Finish(FormOfPath {
                        steps: path.clone(),
                        outcome: FormOfOutcome::TargetLimit(link.clone()),
                    }));
                } else if targets.is_empty() {
                    work.push(Work::Finish(FormOfPath {
                        steps: path.clone(),
                        outcome: FormOfOutcome::MissingTarget(link.clone()),
                    }));
                }
                budget.targets_followed += targets.len();
                for target in targets.into_iter().rev() {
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
