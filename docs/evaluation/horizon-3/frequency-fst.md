# Frequency index FST experiment

The FST prototype reduced the in-memory payload by 24%, about 3.93 MiB for the tested dictionary. Lookup took
about 44% longer and the compressed index grew by 30%. JPFI remains the storage format and can read existing snapshots.

The native comparison uses a pinned Jiten dictionary. The report measures representation payloads and excludes
WebAssembly, application RSS, I/O, and decompression on open.

## Results and sources

See report.json (`2026-11-01/frequency-fst-checked/report.json`) and
manifest.json (`2026-11-01/frequency-fst-checked/manifest.json`). The manifest records hashes for the inputs,
binary, source, and Cargo.lock, along with the Rust version and the revision of the local `fst 0.4.7`.
The Jiten ZIP has SHA-256 `579e07a99d71eb20a7350515b9187b3687ce7b3014fcc72f13427cc7b80ea226`.
The test exported JPFI from `FrequencyDictionary`, loaded it again, and compared keys.

| Metric from the report | JPFI | FST |
|---|---:|---:|
| Entries | 465 810 | 465 810 |
| In-memory payload, bytes | 17 171 472 | 13 053 476 |
| Uncompressed representation, bytes | 15 308 244 | 13 053 476 |
| zstd level 1, bytes | 5 008 455 | 6 513 904 |
| Mean lookup, ns | 252.5 | 364.6 |

In memory, JPFI uses a string arena and a `FreqEntry` table with 16 bytes per entry. The FST estimate
assumes an owned buffer of exactly the required length and excludes builder capacity and peak allocations during
construction. FST construction took about 390 ms in this run. The JSON records opening an existing FST buffer
and decoding JPFI separately. Neither measurement covers opening SQLite sessions.

The lookup test took 10 passes over 10 127 entries sampled evenly in key order, with normalized readings as
input. This single diagnostic run does not model the distribution of reader requests. A previous run,
frequency-fst/report.json (`2026-11-01/frequency-fst/report.json`), measured about a 50% slowdown. Evaluating
whether FST benefits the target application requires measuring Wasm heap usage and a real request stream.

## Key compatibility

All 465 810 exact values matched, and the test ran 931 620 fallback comparisons for empty and missing readings.
Pair keys escape NUL and use a separate delimiter, so `(a, b\0c)` differs from `(a\0b, c)`.
Converting a signed `order_key` to `u64` flips the high bit. The test checked round trips and ordering for
negative values, zero, and the `i64` limits. Two prototype tests passed.

Reading normalization stays outside the FST. The prototype omitted full occurrence-based import, corrupt snapshot
handling, format migration, and support for reading old snapshots with the new codec. The experiment kept the
existing codec.

## Reproduction

The prototype code (`scripts/frequency-fst`, `scripts/frequency-fst-benchmark.py`, and the `frequency::benchmark`
export) was removed in 1.2.0 under rule 9. The last commit with the prototype, `9a97035`, contains the
reproduction commands in this file.
