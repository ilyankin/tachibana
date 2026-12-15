# Reader release checks · 2026-12-16

The reader gained 42 strict first places and lost 40 across the
[141 paired configurations](reader-release-matrix.tsv). The 129 historical
configurations lost eight. The 12 from the final audit gained 42 and lost 32.
The net change of two includes repeated taps, dictionaries and analyzer
editions. It gives little evidence about accuracy on new prose.

Keep the conservative motion rule for its explicit evidence requirement.
Motion alone gained 28 and lost 40. The other 14 gains came from
もっと and 小さいくつ. A caller that needs the shortest possible highlight
will still see overextended predicates in causal clauses.

## Inspect the regressions

The [change ledger](reader-release-changes.tsv) lists all affected profiles.
The counts below use reader_contextual with Small and Core. Each loss retains
the first lemma and extends its highlight through 行けなかった. The original
short path remains on the same loaded entry in all 40 cases. Strict matching requires the labeled span.

| Cases | Store | Strict first places lost | Intended interpretation |
| --- | --- | ---: | --- |
| check8-06, check8-07 | Kolobok | 8 | Losing the way or falling prevented the trip |
| probe9-00 through 04 | Kolobok | 24 | Slipping, coughing, getting drunk, falling or losing the way prevented the trip |
| probe9-01 | NYARS | 8 | Coughing prevented the trip |

In check8-08, する expands from bytes 6..12 to 6..30 in both stores.
Neither range matches the intended 寝坊して at 0..12. In probe9-08,
NYARS still leads with 歩いて行く and now shows the labeled 歩く second.
Offsets are zero-based UTF-8 bytes with exclusive ends. Ranks start at one.
A dash marks missing credit or an absent word.

## Read the metrics

Across 28,857 primary taps, 26,637 had covered positive labels. Strict
Top-1 went from 20,687 to 20,689. The start positions gained 20 and lost
16. Interior positions gained 22 and lost 24. A correct span appeared
anywhere in the displayed list 36 times and disappeared 40 times relative
to baseline. The primary profiles added no forbidden hits or false positives.
All 47 configurations without Sudachi were unchanged.

The 141 eval-words runs include 423 variants and 86,571 tap observations.
The primary profile is reader_extended without an analyzer and reader_contextual
otherwise. Extra variants enable normalized spelling or disable particle
filtering. The paired eval lookup runs changed six outcomes after excluding
latency. All six improved Top-1 on gsd9-051 or probe9-15. The default Core
comparison below adds 1,956 observations outside these totals.

All 270 changed observations in the main matrix and 39 in the default runs
preserved the multiset of direct hits, including spans and transformations.
UTF-16 checks passed, replay never diverged and resolved ranks matched the
loaded ranks throughout.

## Default Core checks

The [default ledger](reader-release-default.tsv) covers changes across four
extra eval-words runs with the standard particle and spelling settings.
The table counts covered reader_contextual targets. Start and interior columns
show strict first places before and after the patch.

| Sample | Store | Start | Interior |
| --- | --- | ---: | ---: |
| Natural | Kolobok | 113 → 114 / 137 | 186 → 188 / 238 |
| Natural | NYARS | 121 → 121 / 137 | 198 → 198 / 238 |
| Controls | Kolobok | 14 → 15 / 20 | 16 → 15 / 74 |
| Controls | NYARS | 5 → 7 / 13 | 25 → 25 / 48 |

The 157 natural cases include 20 negative controls. Seven of the 20 authored
targets lack exact dictionary coverage in NYARS. Keep those gaps separate from
ranking errors. These audit samples now serve as regression tests.

## Why the first word changed

- [Context ranking](../../src/context.rs) passes evidence about its final leader
  through a private [lookup result](../../src/japanese_lookup.rs). The evidence
  follows the group through ruby ordering. The public JapaneseLookupResults
  layout and API fixtures stay unchanged.
- [Motion analysis](../../src/context/boundaries.rs) requires a contiguous
  object marker を before the verb. [Display selection](../../src/resolution/display.rs)
  requires an independent dictionary path through that object and predicate before
  shortening the same entry. Without that evidence the original path wins.
  This preserves directional readings like 泳いで行けなかった岸. A dictionary
  phrase can support a separate predicate but cannot prove causality.
- [Spelling confirmation](../../src/context/reanalysis.rs) handles a prefix
  followed by a kana noun, including 小 + さいくつ. It tests one cut after い.
  The substituted spelling must produce a known adjective and a known common
  noun with matching bounds and reading. [Eligibility](../../src/resolution/eligibility.rs)
  retains that group even when every candidate is a fragment of the original token.
- [Normalization](../../src/context/guards.rs) accepts the literal whole token
  when the competing emphatic spelling ends inside the next known token.
  In もっとはっきり this prevents 元は from consuming は.

The [regression tests](../../src/resolution/reader_resolution.rs) cover all three
mechanisms. The earlier lexical rule for 風邪を引く in separate_motion remains
independent of the negative potential display rule.

## Reproduce the comparison

Use the private release-fixes directory under data/evaluation. The baseline is
83064a5. The candidate uses the same checkout with the source patch in source.diff.
Build tachibana-cli in release mode with locked dependencies and the sudachi
feature. The two executable hashes and input hashes are in hashes. Use the
[same stores and analyzer settings](reader-boundary-selection.md) as the earlier run.

From the repository root, set W to a fresh copy of the private directory and
load the project environment. Keep the baseline executable and frozen inputs.
The default run reads the candidate from target/release/tachibana.

    python3 "$W/run.py" base "$W/full"
    python3 "$W/default/flow.py" base
    bash "$W/matrix.sh"
    python3 "$W/report.py"
    python3 "$W/evidence.py"
    python3 "$W/perf.py"

## Local checks and timing

The Rust, wire, TypeScript and UniFFI baselines passed unchanged. The workspace
passed 1,574 tests plus 13 optional tests run separately. Formatting, workspace
check, strict Clippy, minimal features, 21 Python tests, nine contract tests and
six WASM tests passed. See checks and the corresponding logs in release-fixes.

Medians across seven alternating release runs per build and store use the
post-audit inputs, Core and Jiten on macOS. Peak RSS includes the CLI and data.
These measurements cannot establish device latency or a significant speedup.

| Store and build | First query ms | Warm p50 ms | Warm p95 ms | Peak RSS MiB |
| --- | ---: | ---: | ---: | ---: |
| Kolobok baseline | 0.880 | 0.504 | 1.098 | 248.23 |
| Kolobok candidate | 0.932 | 0.484 | 1.072 | 247.38 |
| NYARS baseline | 0.820 | 0.422 | 0.964 | 242.97 |
| NYARS candidate | 0.826 | 0.417 | 0.961 | 243.80 |
