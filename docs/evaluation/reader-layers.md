# Reader rule and layer audit · 2026-12-15

Keep nested units, optional analysis and native word selection. Start the cleanup at the
point where a valid dictionary hit becomes an empty popup. Four natural targets lost
their grouped word in at least one profile. Increasing the retrieval limit from 16 to
64 recovered none of them. A fifth target, 見せておらず, returned the right verb with a
longer span than the frozen label.

This audit predates the [reader refactoring](reader-refactoring.md). No engine change or rule removal was
tested beyond existing switches. See the [rule inventory](reader-rules.md),
[case ledger](reader-layers-cases.tsv), [scores](reader-layers-scores.tsv) and
[policy comparisons](reader-layers-policies.tsv).

See the [research follow-up](reader-architecture-research.md) for paired interior-tap
results and the revised proposal for boundary evidence and lexical exceptions.

## Where the decisions happen

| Stage and owner | Input and output | Boundary to preserve or change |
| --- | --- | --- |
| [Query and session](../../src/engine.rs#L435) | Validate the tap, request or reuse primary analysis, choose one profile | Keep cancellation, typed coordinates and complete fallback to Extended with explicit budgets. A failed secondary spelling probe must not invalidate primary analysis. |
| [Sudachi adapter](../../crates/tachibana-sudachi/src/lib.rs) and [context](../../src/context.rs#L177) | Tokens, offsets, POS, readings, OOV and alternative units | Validate and translate facts once. An analyzer unit proposes a boundary. It cannot establish dictionary identity or user intent. |
| [Source spans](../../src/language/japanese.rs) and [lookup](../../src/japanese_lookup/retrieval.rs) | Enumerate substrings around a tap and admit supported units before consuming budgets | Independent of tokenization when analysis is absent. Keep number and cluster checks on both paths. Context already affects recall here through units and name filtering. |
| [Normalization](../../src/language/normalize.rs) and [inflection](../../src/language/deinflect.rs) | Produce possible spellings and lemma paths with class constraints | Keep alternatives and source ranges. Move preferences such as desire before final な to one explicit path-choice policy. |
| [Lexical selection](../../src/japanese_lookup/lexical_ranking.rs) | Dictionary matches, FormOf, frequency, per-span order, budgets and supplementation | Keep stable order and a separate Extended fallback. Make all reasons for reserving or omitting hits visible before ranking. |
| [Context order](../../src/context.rs) | Propose, restore, promote expressions, probe spellings, then promote units in the caller | Keep the [permutation invariant](../decisions/0010-context-reranking.md). Record which proposal won after the last promotion. A historical promotion event is insufficient proof about the current first word. |
| [Resolution](../../src/resolution.rs) | Group by term and reading, choose the first span, apply ruby, filter and recover | Preserve paths with different spans through selection. Separate eligibility, recovery queries and display choice. Keep one public word per existing identity. |
| [Result](../../src/result.rs) and [loading](../../src/loaded/presentation.rs#L104) | Merge recovered evidence, choose highlight, order articles and fill missing tags | Keep the [v2 host contract](../decisions/0011-host-contract-v2.md). Clients render a pinned decision. Article order and token-only highlights are separate from word rank. |

Two interactions warrant tests before moving code.

* [Grouping](../../src/resolution/grouping.rs) keeps evidence from multiple spans under one
  term and reading. Selection tests the leading span for coverage. Ruby can extend
  that span before selection. Keep source, grammatical coverage and display spans
  distinct internally. Test the same row reached at two lengths and a ruby extension
  across a token boundary. The present data do not isolate a ruby defect.
* [Selection](../../src/resolution.rs) consumes an expression promotion flag after
  further sorting and ruby. This can protect a different first group in principle.
  Pass the winning evidence identity through grouping and verify it still leads.
  Test expression plus nested unit, adjective override and ruby separately.
  This is a control-flow risk, without a confirmed wrong popup in this run.

## Independent measurements

The new natural sample has 231 distinct UD Japanese GSD sentences. It contains 201
dictionary-backed positives and 30 punctuation controls. Each cell counts the first
labeled tap once. Exact rank requires an accepted article and span. All-character
Top-1 counts the declared positions, including interior taps on nominal targets.

| Dictionary | Analyzer | Top-1 | Top-3 | Shown recall | All-character Top-1 |
| --- | --- | ---: | ---: | ---: | ---: |
| Kolobok | off | 162/201 | 198/201 | 200/201 | 287/446 |
| Kolobok | Small | 163/201 | 198/201 | 200/201 | 359/446 |
| Kolobok | Core | 165/201 | 197/201 | 199/201 | 385/446 |
| NYARS | off | 183/201 | 198/201 | 200/201 | 369/446 |
| NYARS | Small | 181/201 | 199/201 | 199/201 | 402/446 |
| NYARS | Core | 181/201 | 196/201 | 196/201 | 415/446 |

All six profiles found 201/201 direct targets, retained 200/201 at grouping and
returned no punctuation false positives. Core helps interior taps and also loses
some components. Many first-place differences are whole words ahead of a requested
component, e.g. 予算案 ahead of 予算. The sample favors nouns and known dictionary
pairs. Its Top-1 cannot estimate general reading accuracy.

The two authored sets contain 83 and 47 distinct scored texts. They deliberately
stress competing interpretations. The second set was designed after the first run.
Their results stay separate from the natural sample. On Core, Kolobok retained
71/80 and 43/46 positives, NYARS 38/44 and 26/27. Missing exact dictionary pairs
were excluded per store. A missing pair may have a different spelling in that store.
The isolated 走れ also occurs in local J-UniMorph lists. Treat it as a control.
No sense labels were assigned. A strict spelling preference can penalize an
equivalent dictionary entry.

## What the switches establish

The [lookup variants](../../src/eval.rs#L1038) mostly add one policy to an older
baseline. Final pairs and normalized spelling use the current profile as their
reference. The two reader switches measure loaded words. A gain in lookup Top-1
does not establish a gain after filtering. Counts below are paired observations
across stores and editions. Repeated sentences do not add independent evidence.

| Intervention | Observed effect | Decision |
| --- | --- | --- |
| Nested units | 20 natural and 7 authored lookup Top-1 gains, no Top-1 losses | Keep. Separate the reservation of hits from preference at the tap. |
| Particle pairs and final pairs | 8 and 12 authored lookup Top-1 gains respectively | Keep the two decisions distinct. Test taps on each side and quoted tails. |
| Kana expressions and personal-name filter | One authored Top-1 gain and four fewer forbidden lookup results respectively | Keep. ユキ no longer shows 雪 in the contextual popup. This says little about place names. |
| Particle capture | Two natural and four authored lookup Top-1 gains, four authored losses on とまと | Require evidence that the larger spelling really captures a particle. |
| Final particle filter enabled | NYARS とまと loses トマト from rank 6 in both editions. Kolobok 空港でも improves で from 3 to 2 twice | Prefer demotion to deletion when tokenization conflicts with a complete spelling. Test both directions. |
| Minimum four characters for hiragana conversion | Four contextual and two Extended returned-hit recall losses on authored inputs | Keep disabled. A universal length cutoff discards short words. |
| Normalized spelling enabled | Six favorable reader rank changes on サクラ and ぶどう, including 武道 → 葡萄 twice. No natural rank changes | Keep experimental until tested against names and competing spellings. |
| Reading tier and weighted tie-break | No measured change to the first lookup identity or reported success counts | Retain pending a sample with ties and distinct readings. Lower ranks and path changes remain possible. |
| Retrieval limit 64 | No first-tap shown recall change on any of the three sets | Keep 16. |
| Frequency removed | No natural recall change. Four authored losses across は, いこー and お世話 | Keep the frequency profile. Removing frequency also changes diversification and ranking mode. |

## Residual cases and ownership

The [review ledger](reader-layers-review.tsv) records every current first-tap
Top-1 miss and forbidden result, including the actual first loaded word and its
UTF-8 bounds. Join on ID with the case ledger. The observation column reports the
first visible discrepancy for unrecovered targets. Ordered means the accepted word
is still available. Filtered means a grouped match disappeared. A missing direct
hit can reflect the requested span. These observations establish a baseline for future comparisons.

| IDs | Observation | Next check |
| --- | --- | --- |
| gsd5-031, 048, 056 | NYARS groups ワーク, ヘア and デー first, then shows no word. Both editions lose ワーク, Core loses the other two. | Compare whole-token coverage with supported components. Require geographic negatives before relaxing the fallback. |
| gsd5-125 | Both Core runs see 堀代 across 堀代表側 and drop rank-one 代表. 新代表 and 元代表 survive in extra-029/030. | Test a literal noun crossing an analyzer boundary after a name. A global fragment ban is too broad for this target. |
| gsd5-013 | Label 見せて, first word 見せる over 見せておらず in all six profiles | Review chain extent with a second annotator. Preserve the original miss. |
| gsd5-067, probe-023/051/057 | 満盈 over マン in ロボットマンエース, 並行 over いこー, と over とまと, 挟む over さむーい | Check competing normalized spans and literal paths before adding any lexical exception. |
| probe-040, 078–082 | Core loses ミニ in ミニストップ. アイス and フィン survive below correct country words in both stores. Their standalone controls rank first. | Track forbidden words anywhere separately from wrong first words. Shorter name thresholds need negative controls. |
| probe-000/067 | NYARS lacks the accepted direct hit for 違った and 動いた. Small and Core recover both at rank one. | Test dictionary class and reading coverage separately from context-free generation. |
| probe-012/014/015, extra-000–003 | Contextual gets the short label on 風邪を引いて行く. It does not cover 行けなかった. Longer directional and completive chains compete with the requested short span. | Review the intended unit first. Keep both paths for genuinely ambiguous motion. |
| probe-018–020/061/077, extra-047 | Requests and polite forms can extend beyond the requested stem. 登る excludes な in the first word of 登るなと叫んだ. | Specify accepted display lengths for independent requests, quotations and complete predicates before changing grammar. |
| probe-016/036/052/062/065/066 | Auxiliary senses, equivalent spellings, 市場 readings and たった require different evidence | Label acceptable readings, orthographies and senses separately. No sense accuracy claim follows from these ranks. |

## Implementation order and acceptance

1. Freeze the six profiles and four previous matrices from the [recovery review](reader-recovery.md).
   Add evaluation-only switches and reason IDs for fragment rejection, alternative
   boundaries, motion, particle protection, spelling probes and lemma recovery.
   Log the winning path, losing path and budget event. Require identical public output
   with every new switch off. Do not expose experimental switches to clients.
2. Separate source evidence from display span inside resolution. Test grouping,
   ruby, restored lemmas and header-based auxiliary order with identical loaded
   output first. Add one shared boundary assessment for whole, analyzer unit,
   crossing, partial and unsupported spans. Use it in ranking and selection with
   different permitted actions. Start with gsd5-125 and the three NYARS losses.
3. Centralize particle spellings with per-use eligibility. Share ending and voicing
   facts between morphology and recovery. Keep inflected readings distinct from
   lemma readings. Move duplicate lists only after positive and negative parity.
4. Replace one narrow rule at a time. Test the 風邪 restriction against distinct
   predicates, 非 against other productive prefixes, and fixed name lengths against
   verified companions. Compare current, disabled and generalized behavior on the
   same inputs. Remove a branch only when the replacement covers its intended cases
   or the exact loss has been explicitly accepted.
5. Run fresh document and lemma-family holdouts before enabling a behavior change.
   Compare Top-1, Top-3, recall, forbidden words, empty popups, article order,
   display spans, all-character taps, latency and memory. Check optional analysis,
   UTF equivalence, replay, workspace tests and the host contract.

For each proposed rule record the failing stage, evidence available there, allowed
action, nearest counterexample, independent examples, switch and removal criterion.
A dictionary spelling belongs in lexical data. A productive ending belongs in
morphology. An uncertain ordering should keep the alternative available.

Use roughly 90% of **distinct adjudicated cases in the affected family** as a review
signal for preferring a simpler rule. Report numerator, denominator and coverage by
store and analyzer. Do not pool repeated taps or offset a lost word with unrelated
rank gains. Small families need individual review. Coordinate errors, lost valid
words, new forbidden results and broken contracts require separate disposition.

For each accepted loss keep the frozen ID, old and new ranks and spans, profile,
cause, evidence, rejected workaround and condition for reopening. Distinguish
engine, analyzer, dictionary, label, legitimate ambiguity and unknown. Call a
case ambiguous only after checking coverage, competing readings and context.
No future regression has been accepted by this audit.

## Reproduction and scope

The local archive `data/evaluation/tachibana-2-layers.zip` contains the six frozen
JSONL inputs, hashes, run settings and JSON reports. Keep dictionary content local.
The release CLI at dirty `7d9d374` with Sudachi has SHA-256
`32ef31aca9cd077699bb982c71c082439c5119bb964c82e1aa5c2417a9c9cf07`.
Use the Kolobok and NYARS v1 installations, Jiten global 2026-10-21 and the Small
and Core hashes in the reports. The natural selection used seed
`layer-audit-20261215`, filtered previously seen normalized sentences and source
IDs, and excluded five uncertain targets before evaluation. UD Japanese GSD
authors, CC BY-SA 4.0. The ledger identifies sentences by source ID.

Run [eval-words](README.md) with UTF-16 checks, both available contextual switches
and a private parity output. Repeat without frequency and separately with limit 64.
Run eval with baseline, transformation costs, hiragana minimum and all applicable
context variants once with frequency. All 54 reader and 18 lookup reports completed.
Across 43,200 reader position observations including repeated controls, no replay
diverged or resolved rank disagreed with loaded rank. This was a quality audit.
No performance, device, publication or changed-engine validation was performed.

In the ledger K and N identify the stores. NA means unscored, empty means no loaded
word, miss means no accepted article and span together, and FP includes forbidden
alternatives. The review column is a triage label across profiles. In the policy
table `hits:` identifies lookup. Plus and minus count gains and losses of each
boolean outcome. A decrease in false positives is favorable. For variants named
`without`, differences describe enabling the policy. Reader up/down counts rank
changes and list counts changed loaded lists at the labeled tap. Dashes indicate
inapplicable metrics.
