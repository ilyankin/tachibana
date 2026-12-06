# Word sense disambiguation pilot

The pilot prepares a manual review workflow with a queue of ambiguous contexts, a completion check, export of
accepted answers to the SDK evaluator, and reproducible Rust Sudachi diagnostics. The sense reranker awaits manual
gold labels. These materials do not establish a WSD improvement.

The historical file `wsd-review.jsonl` contains 12 purpose-written diagnostic phrases covering `書く/欠く`, `経つ/立つ`,
`合う/会う/遭う`, and direct kanji spellings. The `gold` and `reviewer` fields are empty in every row. The phrases test
hypotheses and direct spellings. Final corpus evaluation requires separate, independent documents.

## Rust adapter results

[sudachi-diagnostics.json](sudachi-diagnostics.json) records the observations for SudachiDict small `20261015`,
SHA-256 `c5e2bb9988cc88b05c37734d985eac59c9c4b35353187f068c605f3d3908716a`.
The run repeats the roadmap diagnostics in Rust and checks that the ordinary and extended analysis methods
return identical primary tokens.

| Text | Token | normalized |
|---|---|---|
| じかんがたつ | たつ | たつ |
| ともだちにあう | あう | あう |
| 事故に遭う | 遭う | 会う |

A bonus for normalized forms fails to resolve these senses and can conflict with the direct spelling. The main
profile did not adopt a stronger bonus. Current lookup loads neither a glossary nor a WSD model, so the pilot
does not affect its cost.

## Pilot code

The pilot ended in 1.2.0 without manual labels. The `horizon3_diagnostics` example, the `wsd-pilot.py` and
`label-wsd-review.py` scripts, and the `wsd-review.jsonl` queue were removed. Commit `9a97035` last contained them.
The [wsd-review-model](wsd-review-model/README.md) labels remain and were used in the [promotion report](promotion.md).
