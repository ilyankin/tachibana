# Experiment conditions for stages 3.2–3.6

Recorded before implementation on 2026-11-01. The existing Extended and Contextual profiles serve as controls.
The personal-name filter is tested separately. All new policies start disabled.

Stage 3.2 compares the roadmap weights in place of the existing counters, before the score and after the dictionary,
kana conversion direction, and MatchKind. Spans stay in their existing positions. The comparison selects the cheapest
valid path among the generated paths. A search truncated by the budget may miss the global minimum. SourceOrder stays
in place.

Stage 3.3 tests whether a word starting at the tap should outrank a derived span that includes a particle to its left.
Direct expressions and taps inside words retain their behavior. Hiragana and mixed-script text are tested separately.

Stage 3.4 tests separate A/B units nested inside C without retokenization. The analyzer-supported spans are selected
before the hit limit applies. A limit of 2 or more checks that both the whole and the component are present when both
are in the dictionary. A limit of 1 checks the expected first answer. OOV tokens and custom analyzers without nesting
retain their existing behavior.

Promotion requires no loss of returned candidate recall on v1, no unexplained losses in Top-1 or span accuracy, and
passing paradigm and spelling tests. The performance target on one configuration is at most +20% warm p95 and +10%
RSS. A single measurement is diagnostic. Final evaluation on new data awaits manual labels for the
[review-v1 queue](review-v1/README.md). Until then, the experiment stays opt-in.

The stage 3.5 pilot repeats the diagnostic examples using Rust Sudachi and prepares ambiguous dictionary entries for
manual labeling. Model answers and the analyzer's normalized forms do not serve as sense labels. The pilot
infrastructure can be completed while manual labels are pending. A WSD improvement claim requires manual answers.

Stage 3.6 begins by measuring the existing JPFI index on a pinned frequency dictionary. A storage format change
requires a comparison with a prototype. The existing index stays in use unless the prototype shows a measurable gain.
