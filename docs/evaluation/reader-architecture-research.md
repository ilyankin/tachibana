# Japanese reader architecture · evidence and proposed experiments

Keep several interpretations of the tapped text until the reader has enough
evidence to select a word and a display range. Start with a bounded list of
existing match paths. A sentence-wide decoder, a trained model and changes to
the public API would each need separate justification.

This research note revises the [layer audit](reader-layers.md) on 2026-12-15.
It uses primary NLP studies and a paired reanalysis of existing reader reports.
The studies evaluate different tasks. None measures the proposed Tachibana
implementation. The [rule inventory](reader-rules.md) describes current behavior.

## Separate the position of the tap from the linguistic unit

The original all-character score includes the first character. Splitting those
positions reveals where the profiles differ. Each entry below is the number of
times the expected article and span ranked first in the loaded popup.

| Store and position | Extended | Small | Core | Core minus Extended, percentage points | Paired 95% interval |
| --- | ---: | ---: | ---: | ---: | ---: |
| Kolobok, labeled start | 162/201 | 163/201 | 165/201 | +1.5 | −1.0 to +4.0 |
| Kolobok, interior | 145/266 | 216/266 | 240/266 | +35.7 | +29.5 to +41.8 |
| NYARS, labeled start | 183/201 | 181/201 | 181/201 | −1.0 | −4.0 to +1.5 |
| NYARS, interior | 206/266 | 241/266 | 254/266 | +18.0 | +12.4 to +23.6 |

Core also gained 24 interior Top-1 results over Small on Kolobok and 13 on
NYARS. The paired intervals for these differences were +5.0 to +13.8 and +1.5
to +8.7 points. The start comparisons are inconclusive. The two populations
differ. Only 180 nominal and kana targets have interior labels. The comparison
measures profile changes on the same positions within each row. It does not
isolate a specific Sudachi feature or demonstrate what a human intended.

**A better average can conceal empty results.** Within the 446 labeled positions
on those 180 targets, NYARS Core lost nine grouped matches and showed no word
at those positions. Four were starts and five were interior taps. The latter
were two in ワーク and one each in ヘア, デー and 代表. In 堀代表側 the token at 代
was 堀代 and the token at 表 was 表側. Both taps had 代表 at grouped rank one.
A rule conditioned on just the left edge of the first token would miss half of
this example. Test both edges and log the actual rejection reason before changing
eligibility. Preserve negatives such as アイス inside アイスランド.

### How to reproduce the paired calculation

Use the six current/audit-natural reports and the two corresponding JSONL files
in the local archive `data/evaluation/tachibana-2-layers.zip`. Join on case ID,
use reader_extended for none and reader_contextual for Small and Core, and
verify identical ordered positions. Keep the 201 entries with accepted dictionary
rows. Count the first position once for each, then count only positions after
the first on targets with position_span. Match the [reader metric](../../src/eval/words/metrics.rs)
using shown_rank equal to one. The [case ledger](reader-layers-cases.tsv) alone
contains only the first positions.

For each comparison sort IDs, pair the profiles and sample the same number of
IDs with replacement 10,000 times using Python Random(20261215).choices,
restarting the generator for each comparison. Each ID has a distinct sentence.
Keep all positions of a sampled sentence together. Divide the summed difference
in correct taps by the summed tap count for that draw. Report the 250th and
9,750th ordered percentages. The intervals describe resampling uncertainty on
this selected corpus. They do not correct for repeated exploration, sampling
bias or label uncertainty. This is an offline calculation. The existing
[reader evaluator](../../src/eval/words.rs#L301) disables its bootstrap metadata.
For test selection see [Dror et al. (2018)](https://aclanthology.org/P18-1128/).

## What the literature changes

| Question | Evidence | Consequence for Tachibana |
| --- | --- | --- |
| Is there a single correct word length? | [Takaoka et al. (2018), §3.1](https://aclanthology.org/L18-1355.pdf#page=2) describe three granularities in Sudachi. [Murawaki and Kurohashi (2011)](https://aclanthology.org/D11-1056/) show why segmentation criteria diverge between resources for human readers and morphological dictionaries. | Preserve whole, component and crossing candidates separately. A nested unit supports a boundary. An absent split alone is weak evidence against a dictionary word. |
| Should one model decide everything? | [Neubig et al. (2011), Table 4](https://aclanthology.org/P11-2093.pdf#page=4) report 98.08 Word/POS F1 for a two-step CRF versus 97.31 for their joint system on general text. [Higashiyama et al. (2021), W-NUT](https://aclanthology.org/2021.wnut-1.9/) jointly predict edits, segmentation and tags on noisy text. | Retain separate modules while sharing evidence. Neither experiment determines the best tap policy. Test joint scoring only if a measurable error survives simpler changes. |
| How late should alternatives survive? | [Tolmachev et al. (2018), Juman++](https://aclanthology.org/D18-2010.pdf) retain multiple morphological paths with bounded search. Full and trimmed searches disagreed on 1,969 of 510,595 web sentences. The wider search also made mistakes. | Preserve distinct span evidence within the existing budget. Measure when a correct path is pruned. A local list suffices until a task requires scoring compatibility across a sentence. |
| Are literal rules inherently undesirable? | [Hazelbeck and Saito (2010), Tables 1 and 4](https://aclanthology.org/W10-3712.pdf) combine pattern recognition and disambiguation in a Japanese reading assistant. They report F1 of 0.933 on 54 difficult expressions and separately verify pattern matches. | Keep attested constructions with conditions and counterexamples. An expression match creates a hypothesis. Its grammatical role still depends on context. |
| Can spelling stand in for word identity? | [Den et al. (2008)](https://aclanthology.org/L08-1535/) distinguish written form and lemma in heteronyms. [Sato (2012), Tables 4–5](https://aclanthology.org/L12-1121.pdf#page=5) separates katakana spelling variants, form variants and unknown words. | Retain the original text, rewrite, form reading, lemma reading and row identity. An equivalent spelling and a different sense need separate labels. |
| Is a high average enough? | [Higashiyama et al. (2021), NAACL, Tables 5–6](https://aclanthology.org/2021.naacl-main.438.pdf#page=5) report segmentation F1 of 95.0 for MeCab+ER but normalization F1 of 35.3. [Sasano et al. (2013)](https://aclanthology.org/I13-1019/) report about 4,500 unknown words recognized, 80 harmful side effects and a 6% speed loss on 100,000 web sentences. | Report segmentation, spelling, readings, sense, new false positives and cost separately. These published scores cannot be compared numerically with popup Top-1. |

## Revised internal design

Use two inputs and one native decision. Keep the [context permutation rule](../decisions/0010-context-reranking.md)
and [v2 contract](../decisions/0011-host-contract-v2.md).

1. **Gather evidence.** Dictionary search supplies source ranges, literal and
   transformed matches, classes and pinned rows. Optional analysis supplies tokens,
   readings, POS and nested units. Analysis may already affect retrieval through
   unit reservation and name filtering. Trace these effects before ranking.
2. **Describe each path.** For each existing hit retain its original span, the
   proposed grammatical coverage, the matching token and unit edges, and any
   competing literal evidence. A span can be both a complete unit and part of a
   larger token. Use independent facts instead of one exclusive boundary label.
   Represent missing analysis explicitly. Reuse references to paths and rows.
3. **Order existing hits.** Keep stable order on ties. Record the actual winning
   path after promotions. An earlier promotion flag cannot authorize protection
   of a different group after reordering. Preserve the original trace for replay.
4. **Choose eligible paths.** Separate a structurally invalid path from a plausible
   but poorly supported interpretation. Reject the former. Evaluate demotion of
   the latter against accidental substrings and homophones. Keep existing hard
   filters until the comparison passes. A provisional group may index paths by
   term and reading but must retain the alternatives for coverage checks.
5. **Recover once when justified.** Keep recovery in resolution with an explicit
   reason and the existing budgets. Reuse the same evidence checks on new matches.
   Do not repeat primary analysis or recursively rerun the lookup pipeline.
6. **Resolve and display.** Select a surviving path per public word. Ruby can
   inform reading preference while display extension stays separate from source
   coverage. Keep section order, token-only highlights and lazy article loading
   observable independently.

The distinction that matters is whether a candidate was absent, pruned, ranked
low, grouped under another span, rejected or shown with a different highlight.
The first experiment should identify those events without changing the response.

## Experiments that could reject the proposal

| Order | Compare | Evidence required to continue |
| --- | --- | --- |
| 1 | Existing output versus recording path identity and rejection reasons | Identical public responses, UTF replay and pinned rows. Measure allocations, p50/p95 and peak memory with tracing disabled. |
| 2 | Leading-span coverage versus coverage of every retained path | Count reachable exact targets rescued after grouping. Use a same-row, two-span fixture and ruby extension controls. If no correct alternative existed, address retrieval or the label instead. |
| 3 | Current rejection versus demotion for conflicting boundaries | Check first and interior taps on 代表, ワーク, ヘア, デー, ミニ and とまと. Pair with country names, unrelated fragments, real particles and empty controls. Reject indiscriminate retention. |
| 4 | Current lexical guard, disabled guard, shared structural rule and documented lexical construction | For 風邪を引いて行く include literal pulling, independent motion, auxiliary movement and 行けなかった. Hold out entire predicates. Keep a lexical entry if it predicts a stable construction and the broader rule causes harm. |
| 5 | Existing order versus a more complex scorer only on unresolved competition | First measure how often an accepted path exists before selection. A scorer cannot repair an absent path. Require gains on fresh documents and acceptable time and memory on target devices. |

Predeclare the primary metric and acceptable regressions by family before each run.
Record acceptable whole and component readings, article identity, allowed display
ends and forbidden alternatives independently. Adjudicate disputed cases without
showing model output first. Retain the original labels alongside reviewed labels.
Use the previous matrices for regression checks and fresh documents for decisions.
Include conversational text, prose, compounds and names. Hold out entire templates
as well as documents when testing productive rules.

The proposed 90% threshold is a maintenance preference. Report distinct cases,
harm to controls and the cost of the remaining exceptions. A simpler solution can
win with a documented residual. Attribute a residual to ambiguity only when an
independent review supports multiple interpretations in the available context.
Otherwise keep its cause open.
