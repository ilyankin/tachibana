# Reader ordering and display boundaries · 2026-12-15

The [release checks](reader-release-checks.md) supersede the motion and adjective rules below.

The reader in this trial gained 40 strict first places and lost none across 25,923 primary
tap observations. Sixteen gains restored the requested span of an article that was
already available. Extended stayed unchanged. The [matrix](reader-boundary-matrix.tsv)
counts repeated profiles and taps on the same texts.

Keep the object check on negative motion. A broader trial lost 16 first places
and 24 strict matches on the added controls. The narrower rule leaves two
confirmed long highlights in Kolobok. Neither a blanket cut at て nor a list of
verbs reliably distinguishes a reason for missing a trip from carrying an object.

## Evidence and confidence

| Finding | Confidence | Evidence |
| --- | --- | --- |
| All 129 configurations passed replay, UTF-16 and resolved versus loaded rank checks | Verified | [Matrix](reader-boundary-matrix.tsv) and local verify.log |
| Every changed direct pool retained the original multiset of hits, spans and transformations | Verified | Local invariants.py and [132 changed observations](reader-boundary-changes.tsv) |
| A preceding adjective can explain the initial い of an apparent noun | Confirmed on three texts | probe7-33, ctrl7-02 and ctrl7-08 |
| An object and verb with an independent dictionary path support a separate predicate | Useful heuristic on this sample | ctrl7-09 and [rejected variants](reader-boundary-trials.tsv) |
| General accuracy on unseen prose or reader preference for grammatical endings | Unknown | [Intent breakdown](reader-boundary-intent.tsv) uses authored targets, without user preference data |

## Follow the decision

1. [Retrieval](../../src/japanese_lookup/retrieval.rs) admits candidates and reserves unit
   slots. [Context](../../src/context.rs) owns the final permutation, including nested
   units. Both use the same compound precedence. The observer interface lives in
   [diagnostics](../../src/diagnostics.rs). Public promotions describe history.
   Only a promoted expression still leading the final index order marks its group.
   Ruby and filtering can displace that group without transferring protection.
2. [Reanalysis](../../src/context/reanalysis.rs) isolates spelling probes. If a noun
   starting in い follows a common noun, the reader checks an existing kana reading
   ending before a particle. The boundary can include a nominal suffix. One substitute
   spelling must produce a known adjective followed by a known noun with the expected
   reading and matching bounds. Only the original hit moves. Inspect AdjectiveNounBoundary.
3. [Grouping](../../src/resolution/grouping.rs) collects paths by term and reading.
   [Display selection](../../src/resolution/display.rs) can put a shorter path of the
   same entry first before ruby. The tap must be on the initial verb. A continuous
   analysis must support て or で followed by written motion, negation and a noun
   after any auxiliary tail. The longer path must include directional, potential
   and negative transformations. With を immediately before the verb, a separate
   dictionary match must also cover the object through the connective.
   The trace links SelectedWord to the chosen path. Other spans remain available.
4. [Eligibility](../../src/resolution/eligibility.rs) evaluates closed classes, supplied
   headers, particle evidence and the need for a word or reading probe.
   [Recovery](../../src/resolution/recovery.rs) performs bounded lookups.
   [Selection](../../src/resolution.rs) requests headers, applies the same eligibility
   check to direct and recovered auxiliaries, and places accepted groups.
   [Reader tests](../../src/resolution/reader_resolution.rs) compare native, eager and
   selected results. [Tap cases](../../tests/cases/tap.md) protect directional and counting readings.

## Review outcomes by target

| Target | Primary result | Interpretation |
| --- | --- | --- |
| 白いくつ and 青いくつ | 24 gains across three texts, two characters, two dictionaries and two analyzers | 靴 now leads on both く and つ. Counting controls check8-09 through 11 stayed unchanged. |
| 風邪を引いて行けなかった | Eight gains on ctrl7-09 | Both dictionaries keep 引く at bytes 9..18 instead of 9..36 on the verb. The longer path remains in the evidence. |
| 迷って and 転んで | Eight gains on check8-06/07 | Kolobok now ends at the connective. NYARS lacks the exact labeled entries. |
| 寝坊して | Four changes without rank credit on check8-08 | At し the highlight for する shrinks to して. The label asks for the complete noun plus verb. |
| 熱を出して and 足を痛めて | No new credit on ctrl7-10/11 | Kolobok still extends through 行けなかった. The required object phrase is absent from the returned pool. NYARS lacks the exact standalone labels. |
| はし and 郡上白鳥 | Unchanged | Sense selection and name readings remain open from the [audit](post-audit.md). |

The [intent table](reader-boundary-intent.tsv) splits positive authored examples by
target. For inflections and motion, predicate covers the first verb or adjective
stem. Ending covers the remaining tapped characters, including auxiliary chains
and motion. Components and name parts have separate rows. Other classes keep their
fixture labels. Strict scoring still requires the original target at every tap.
A miss on て can be a useful grammatical answer. Coverage excludes missing exact
dictionary pairs. The table does not change the frozen labels.

## Rejected changes

The [trial ledger](reader-boundary-trials.tsv) includes primary changes only.
The unguarded motion experiment improved ctrl7-10/11 but lost both verb taps on
そりを引いて行けなかった and 車を運んで行けなかった across Small and Core in both
dictionaries. It also lost strict lower-ranked matches for 持つ and 連れる.
The object check restored these cases. The noun reanalysis rows record the
independent spelling change in the same build.

Three isolated removal trials used Core and Jiten in both stores on eight sets
each. Disabling the older 風邪 veto lost ten first places. Requiring exact units
lost six strict matches, including two first places for 売品. Requiring a separator
in name fallback lost 52 first places and produced 52 empty results. Keep all
three policies until replacement evidence covers those cases.

## Reproduce the paired runs

Use the private archive data/evaluation/tachibana-2-boundary-selection.zip.
Its SHA-256 is 895d7135379520e2e8128941a2ba11f0c50dd46a2823cf01f9cd3bfcb2f46555.
The working tree included local changes on 7d9d374ff. The stored hashes identify
baseline (before this pass), final (rejected broader trial) and guarded (accepted).
The release build used tachibana-cli with the sudachi feature and locked dependencies.
The resources file lists SHA-256 values for Small, Core and Jiten in order. Each parity manifest
pins its inputs. Keep the original Kolobok and NYARS stores and repository fixtures.

In a fresh private directory D copy run.py, verify.py, full, all, the frozen
JSONL files and the executable baseline and guarded binaries. From the project
root with the project environment loaded, run

    python3 "$D/run.py" base "$D/full"
    python3 "$D/run.py" guardedruns "$D/full" > "$D/guarded.log"
    python3 "$D/verify.py"

The full list combines the previous 123 configurations with six for 16 added
contrastive examples. These examples now belong to regression testing. The reader
runs use eval-words with UTF-16, parity output and comparison against baseline.
Contextual runs include normalized spelling and disabled particle filtering.
Lookup uses eval with the historical options. Comparison excludes lookup latency.
The [change ledger](reader-boundary-changes.tsv) lists all variants. Ranks are
one-based, offsets zero-based and ranges half-open UTF-8 bytes. A dash denotes
missing credit or data. The matrix counts gains and losses on covered primary
targets, parity changes across all variants and lookup changes per case and variant.

## Timing and checks

The archive records seven alternating release runs per build and store on the
post-audit inputs with Core and Jiten. Values are medians across processes from
perf.results. Peak RSS includes the CLI, analyzer and loaded data. These local
measurements do not establish a mobile performance bound.

| Store and build | First query ms | Warm p50 ms | Warm p95 ms | Peak RSS MiB |
| --- | ---: | ---: | ---: | ---: |
| Kolobok before | 1.004 | 0.511 | 1.108 | 248.48 |
| Kolobok guarded | 0.938 | 0.509 | 1.127 | 248.33 |
| NYARS before | 0.788 | 0.426 | 0.988 | 242.83 |
| NYARS guarded | 0.816 | 0.426 | 0.978 | 242.61 |

The final workspace log records 1,571 passing tests. The separate optional runs
passed all 13 ignored tests. Formatting, workspace check, strict Clippy, contract
compatibility, no-default-feature examples, Python and both WASM runs passed.
See complete, verified-results and the individual verification logs in the archive.
