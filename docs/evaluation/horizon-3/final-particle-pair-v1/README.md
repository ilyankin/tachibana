# Final-particle pairs on held-out dialogue

`Contextual` enables `final_particle_pairs` by default. It promotes the card for the complete construction and uses the reader's normal dictionary order within the card. When a dictionary only has the classical exclamation, that article can appear first in a modern context. The evaluation logged 25 additional first-ranked classical hits in NYARS and 48 improved first-particle taps in Kolobok. [Results](results.json)

## Cases and labels

The set has 108 taps on 98 utterances from ASDC and Tatoeba, grouped into 43 dialogue or contributor clusters. The two JSONL files use the same texts and taps. They differ in which dictionary entries qualify. Text overlaps with earlier fixtures and tuning examples were excluded before the run. A single reviewer labeled meanings and UTF-8 spans before seeing the output. This targeted set measures specific failure modes, so its proportions should not be read as estimates for all Japanese text. [Protocol and source licenses](protocol.json), [Kolobok cases](kolobok.jsonl), [NYARS cases](nyars.jsonl)

The 61 first-particle taps ask for the full expression. The ten second-particle taps ask for the local particle. The 37 controls cover lexical overlaps, boundaries such as `か + なんて`, lengthened `よねえ` or `よねぇ`, and other particle pairs. A forbidden hit counts anywhere in the returned list. Changes at rank 1 are recorded separately. [Protocol](protocol.json)

## Results

| Group | Without the policy | With the policy |
|---|---:|---:|
| Kolobok, clause-final `かな` at rank 1 | 1/20 | 20/20 |
| Kolobok, `かな` before quotation at rank 1 | 1/21 | 21/21 |
| Kolobok, `よね` at rank 1 | 11/20 | 20/20 |
| Kolobok, accepted local particle at rank 1 | 10/10 | 10/10 |
| NYARS, classical `かな` or `哉` at rank 1 in modern `かな` contexts | 16/41 | 41/41 |

Both runs used SudachiDict Small and the reader limit of 16. The table is identical with and without Jiten. All 61 accepted first-tap entries were already present in Kolobok's bounded response. The rule added no forbidden hit and changed no first-ranked hit on the 37 controls in either dictionary. NYARS had no accepted entries for the modern pair targets, so promoting its classical article does not count as recovering a missing answer. [Quality results](results.json)

In the isolated native benchmark on Kolobok with Jiten, the largest paired warm p95 ratio was 1.046 and the largest peak RSS ratio was 1.020 across eight rounds. Both were within the recorded budgets. The benchmark alternated process order and warmed each text before timing it. [Native timing and memory](results.json)

## Reproduce

Build the release binary and benchmark runner using the command in the [protocol](protocol.json). Import the matching dictionary ZIP into an installation, then run `tachibana eval` with that installation and its JSONL file. Pass `--context` with the pinned Sudachi dictionary, `--final-particle-pairs`, and `--output` with a new report path. Run once with `--frequency` pointing to Jiten and once without it. Check the held-out comparison between `reader_contextual_without_final_pairs` and `reader_contextual`. The `new_archaic_rank_1` IDs in the [archived results](results.json) point to the individual NYARS regressions.

For native timing and memory, use [the performance runner](../../../../scripts/horizon3-perf.py) with the Kolobok installation, JSONL, Jiten and Sudachi. Pass `--only reader_contextual_final_pairs --rounds 8 --warmups 5 --repeats 21` and a new output directory. Confirm that successive rounds swap the order of the policy and the control.
