# Changelog

All notable changes to `jp-dictionary` are documented in this file.

## [1.2.0] - 2026-12-04

### Added

- `HostEngine::with_context_analyzer` attaches a context analyzer to a host engine opened from a directory or a store.
- `examples/browser-worker`: the engine in a dedicated browser worker with the installation in OPFS.
- CI builds the workspace on Windows and checks the crates.io archive with `cargo package`.
- `ContextPolicies::kana_expressions`, on in `contextual` and in the reader profile with an analyzer: a tap on the first token of an expression written in kana (`いつも`, `なんでもない`, `それほど`, `われにかえる`) leads with the kanji headword the tokens spell in order (`何時も`, `何でもない`, `それ程`, `我に返る`). A noun before a case particle keeps the noun reading after a formal noun or a modifier. `jpdict reader --kana-expressions` and the `reader_contextual_kana` eval variant expose it. On `kana-expression-v1`, `reader_contextual` Top-1 on Kolobok small rose from 444 to 718 of 781 ([report](docs/evaluation/horizon-3/kana-expression-v1/README.md)).
- `ContextPolicies::particle_capture`, enabled in `contextual` and in the reader profile with an analyzer: a normalized first hit that takes in a whole particle token at its edge (`は` + `いつ` read as `ハイツ`, `ある` + `と` read as `アルト`) no longer keeps the lexical order, so the analyzer's word leads the tap. On held-out UD Japanese GSD the first card changes on 109 of 107,389 taps: 99 better, 10 neutral, 0 worse. `ReaderLookupOptions.particle_capture` and `jpdict reader --particle-capture` override the profile; `jpdict eval --particle-capture` adds the `reader_contextual_particle_capture` ablation ([report](docs/evaluation/horizon-3/particle-capture/README.md)).
- Catalogs and snapshots store their schema number in `PRAGMA user_version` (4). A database with another number fails with `Error::SchemaVersion` and `ContractErrorCode::SchemaVersion` instead of an SQL error, and the host installs the dictionaries again.
- Every field of the input options that has a serde default (`JapaneseLookupOptions`, `ContextPolicies`, `MorphologyGroups`, `FormOfOptions`, `LookupAtOptions`, `ReaderLookupOptions`) has the same UniFFI default, so Kotlin and Swift hosts can leave it out. `tests/contract_compatibility.rs` checks that the two agree and that a record used as a default value has a UniFFI default for every field.

### Changed

- **Breaking:** the repository is a Cargo workspace. The library `jp-dictionary` no longer contains Sudachi or the CLI: `SudachiAnalyzer` moved to the crate `jp-dictionary-sudachi`, which builds the patched Sudachi copy in `third_party/sudachi-rs`, and `jpdict` to `crates/jpdict` (`cargo run -p jpdict`). The features `sudachi` and `cli` are gone; default features are `import` and `zstd-c`.
- **Breaking:** `HostEngineOptions.sudachi_dictionary` and `HostEngine::open_sudachi` are removed; open `SudachiAnalyzer` and pass it to `HostEngine::with_context_analyzer`. The `sudachi_dictionary` field left the contract fixture `contract-v1.json`.
- **Breaking:** `TermEntry::score` is `Box<RawValue>`, the number text of the archive. `serde_json` no longer enables `arbitrary_precision`, which changed how every other crate in a host's dependency graph parses JSON numbers.
- `zstd` comes from crates.io (0.14) instead of a sibling checkout, and `build.rs` runs only with the `eval` feature. The library builds from its crates.io archive without other checkouts.
- **Breaking:** contract types drop the `Contract` prefix (`ContractArticle` → `Article`, `ContractReaderCard` → `ReaderCard`, `ContractTextLookupHit` → `LookupAtHit` and the rest; `ContractError` and `ContractErrorCode` keep it). The request pairs `TextPositionLookup*` → `LookupAt*`, `JapaneseQueryLookup*` → `JapaneseLookup*` and `JapanesePositionLookup*` → `JapaneseLookupAt*`, `ReaderLookupConfig` → `ReaderLookupOptions`, `HostEngineConfig` → `HostEngineOptions`, and the root `TextLookupHit` → `LookupAtHit`. The contract takes the root `DictionaryKind` and `TermKey` instead of its own copies.
- **Breaking:** options, requests, responses and the other public data types are `#[non_exhaustive]`. Rust hosts start options from `Default::default()` or a profile and build requests with `new(...)` and `with_*` (`ReaderLookupRequest::new(id, text, position, unit).with_ruby(ruby).with_options(options)`).
- **Breaking:** `ReaderLookupRequest.options: Option<ReaderLookupOptions>` (`None` takes the defaults) replaces the `_with` methods: `HostSession::lookup_reader` (was `lookup_reader_at`) and `lookup_reader_cards` read it, and `reader_options(&ReaderLookupOptions)` replaces `reader_options()` and `reader_options_with`. `JapaneseLookupRequest.options` and `JapaneseLookupAtRequest.options` are required, because UniFFI gives no default to a record with enum fields.
- **Breaking:** `From<Engine> for HostEngine` replaces `HostEngine::from_engine`, and `From<Error> for ContractError` replaces `ContractError::from_engine` and `from_import`. Malformed JSON and term rows of an archive map to `InvalidArchive` (was `CorruptData` outside an import); a damaged store stays `CorruptData`.
- **Breaking:** native API names. `Importer::open(root)` and `open_store(store)`, `import_file(path, &options)` and `import_reader(reader, &options, progress)`; `ImportOptions.replace` (was `dictionary_id`); `Dictionary` → `YomitanArchive` (`src/archive.rs`); `PitchRow` → `Pitch`, `TagRow` → `Tag`, `SourcedPitch.pitch` (was `row`); `term_meta(&[TermKey])` instead of tuples; `DictionaryInfo.frequency_mode: Option<FrequencyMode>` replaces `FrequencyDictionary::declared_mode`; `SourceLocation.row` is `u64`; `Error::UnknownDictionary(DictionaryId)`, `SnapshotUnavailable(SnapshotId)` and `EntryNotFound(EntryRef)` carry typed ids. `AnalyzedToken::new(surface, span)` with `with_lemma`, `with_normalized`, `with_pos`, `with_oov` and `with_reading`, `AnalyzedUnit::new` and `ContextAnalysis::new(tokens).with_units(units)` build analyzer output. `CancellationToken::is_cancelled` is new.
- **Breaking:** `Error` no longer converts from `rusqlite::Error`, so `rusqlite` is not part of the public API.
- **Breaking:** no longer public: the modules `model` and `content` (their types are re-exported at the root), `JapaneseLookupOptions::reader` (hosts use `HostSession::reader_options`, evaluation `eval::presets::reader`), `READER_LOOKUP_LIMIT`, `READER_WORD_HITS`, `decode_utf16_strict` and `encode_utf16_units`. The `eval` module is hidden from the documentation and outside semver.
- **Breaking:** installations written by 1.1.0 (`user_version` 0 to 3) fail with `SchemaVersion`; import the dictionaries again.
- Faster reader taps. Against commit `eb5a0f0` (this release before these changes), p50 of a lookup went from 0.222 to 0.157 ms (p95 0.649 to 0.488 ms) and of a lookup with cards from 0.512 to 0.332 ms (p95 1.073 to 0.767 ms); peak RSS stayed at 192–194 MiB and every response is byte-identical. Measured on 34,722 taps over 3000 Tatoeba lines with Kolobok 400k, SudachiDict small, Jiten frequencies and the `contextual` profile. The changes: SQLite keeps one plan for every `LIMIT` value (`LIMIT +?`), an article is read with two keyed queries, a plain structured-content glossary is classified from its outer keys, `jp_frequency` runs once per row, and NFKC skips its table for kana, kanji and ASCII.
- `jpdict` help groups the `search-at` policy flags under «Policy options» and the `eval` ablation flags under «Ablation variants»; the `[EXPERIMENTAL]` tags are gone, since every listed policy is in a profile.
- Dependencies updated to their latest releases: `rusqlite` 0.43 (bundled SQLite from `libsqlite3-sys` 0.40), `sqlite-wasm-rs` 0.6 (the version `rusqlite` 0.43 requires), `structured-zstd` 0.4.4, `sha2` 0.11 and `zip` 9.9. `uniffi` stays at 0.32.0, the version the OxiKT 1.4.0 Kotlin generator is built on.

### Fixed

- A lookup no longer panics when the noun + `に`/`で` expression rule meets a candidate over a single token (`呼ばれる` over `呼ばれ` in `お呼ばれ`).

### Removed

- Experimental policies `boundary_ranking` and `rendaku`, together with the `experimental` group of `JapaneseLookupOptions` and `ReaderLookupOptions`, `NormalizationRule::Rendaku`, the CLI flags `--boundary-ranking` and `--rendaku`, and their `eval` variants. Contract version 1 is unpublished, so `CONTRACT_SCHEMA_VERSION` stays 1 ([report](docs/evaluation/horizon-3/experimental-removal.md)).
- **Breaking (`eval` feature):** the historical evaluation variants A, B, C and `C_*`, with `evaluate_store`, `evaluate_store_with_frequency`, `EvalQueryOptions`, `VariantReport.query_options` and the presets `variant_c`, `variant_c_lexical`, `contextual_core` and `context_retrieval_v3`. `jpdict eval` always compares the reader profiles, so its `--reader-profiles` flag is gone, and `VariantReport.reader_options` is no longer optional.
- The rejected FST frequency prototype (`scripts/frequency-fst`, its benchmark script and fixture export), the unfinished WSD pilot (the `horizon3_diagnostics` example, `wsd-pilot.py`, `label-wsd-review.py`, the review queue) and the raw run directories `docs/evaluation/horizon-3/2026-11-01` and `2026-11-03`; the reports keep their numbers and point to commit `9a97035` for the removed files.

## [1.1.0] - 2026-11-30

### Highlights

- **Importer & install contract**: added archive byte progress tracking (`bytes_processed` / `bytes_total`), custom dictionary display titles while preserving the archive title, duplicate installation conflict reporting, and Yomitan update metadata fields (`is_updatable`, `index_url`, `download_url`).
- **Deinflection & keigo morphology**:
  - Added honorific and humble keigo verb circumfixes (`お〜になる`, `お〜くださる`, `お〜なさる`, `お〜です`, `お〜する`/`いたす`/`いただく`/`申し上げる`/`願う`, `ご〜` suru-noun equivalents) and polite prefix stripping (`お`/`ご`/`御`) as additive `Inflection::Honorific`, `Inflection::Humble`, and `NormalizationRule::PolitePrefix`.
  - Added `-やすい`/`-にくい` (`Easy`/`Hard`), `-べき` (`Obligation`), `-め` (`Degree`), `-がち` (`Tendency`), `-っぱなし` (`LeftAsIs`), `-ませんでした`/`-ませんで` (`PoliteNegativeTe`), `-がる`/`-み`, `-てほしい`, `-たまえ`, `-ていらっしゃる`/`-てらっしゃる`, `-てやがる`, classical/u-onbin adjective forms, exclamatory truncated `adj-i` (`すごっ`), `NContraction` chaining (`分かんなかった`), and expanded irregular/potential/Kansai coverage.
  - Added regression guards on `出来る → する` (`SuruNounStem`), leaf rules (`-み`, exclamatory `っ → い`), and word-end boundaries.
- **Orthographic & emphatic normalization**:
  - Added additive `NormalizationRule::FullwidthAlphanumeric` (`Tシャツ → Ｔシャツ`, `3D → ３Ｄ`, skipping pure ASCII digits), `NormalizationRule::MiddleDot` with bounded internal `・`/`･`/`゠` span scanning (`<= 16` chars, preserving `WordLength` bounds), and `NormalizationRule::KanjiNumeral` (Arabic-to-kanji numerals in Japanese compounds plus `ヶ`/`ヵ`/`か`/`箇` counter unification).
  - Extended `EmphaticSequence` and `CombiningVoicing` for repeated small/full vowels, katakana small vowels, standalone full-width `゛`/`゜`, and bounded emphatic `っ`/`ッ` stripping.
- **Contextual ranking (`sudachi`)**: promoted predicate-initial expressions, adjectival suffix inflections, kana compounds with normalized headword agreement, numeral OOV tokens inside expressions, and colloquial `んだ`/`んで` particle pairs, while keeping inflected single-verb dictionary entries (`表立って`, `食べられる`, `忘れられない`) below their verb lemmas.

## [1.0.0] - 2026-11-15

First stable `1.0.0` release of `jp-dictionary`.

### Highlights

- **Yomitan import & immutable SQLite storage**: atomic snapshot-based dictionary installations with source preservation (`Entry`, `TermEntry`, `Metadata`, `FormOf`, resource blobs), per-snapshot zstd dictionary compression (C zstd and pure-Rust fallback for WebAssembly), shared read locks across non-writable installations, strict metadata/row validation, and `verify` integrity checks.
- **Japanese lookup & morphology**: exact and text-position lookup, UTF-8 / UTF-16 dual coordinate mapping, orthographic normalization (`NormalizationRule`), inflection/deinflection chains (`Inflection`, `InflectionClass`, `-kucha`, `-zuru`, long-vowel and variation-selector handling), frequency priors (`FrequencyMode`, `FrequencySource`), and bounded `form_of` resolution.
- **Contextual ranking & Sudachi integration**: optional Sudachi morphological analysis (`sudachi` feature) with zero-width nested unit restoration, UniDic POS guards (`ContextFallback`), expression/nested-unit promotions (`ContextPromotion`), and reader profiles (`Automatic`, `Extended`, `Contextual`, `Recall`).
- **Stable host contract v1 (`CONTRACT_SCHEMA_VERSION = 1`)**: `HostRuntime` / `HostSession` with cooperative request cancellation (`request_id` / `CancellationToken`), golden contract fixtures (`contract-v1.json`, `contract-codes-v1.json`, `option-presets.json`), and optional TypeScript (`typescript`) and UniFFI (`uniffi`) schema bindings.
- **CLI & corpus evaluation (`cli`, `eval`)**: `jpdict` commands (`import`, `verify`, `list`, `lookup`, `search`, `search-at`, `reader`, `resolve`, `analyze`, `eval`) with UTF-8/UTF-16 display, terminal control escaping, and reproducible corpus evaluation.
- **Release fixes**: synchronized `ContextPromotion::NestedUnitsAtTap` into `tests/fixtures/contract-codes-v1.json`, fixed private intra-doc links in rustdoc so `RUSTDOCFLAGS="-D warnings" cargo doc` passes cleanly across all feature sets, and scoped CI formatting check to `cargo fmt -- --check`.
