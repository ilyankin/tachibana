# Migrate from Tachibana 1.x to 2.0

Tachibana 2.0 moves reader selection into native Rust, replaces host contract v1 reader calls with
`CONTRACT_SCHEMA_VERSION = 2`, narrows crate-root exports, and updates CLI and browser clients.
SQLite storage `SCHEMA_VERSION` is unchanged: existing 1.x installations open without reimport.

## Store compatibility and recovery

| Symptom | Cause | Action |
|---|---|---|
| Existing 1.x dictionary directory opens normally | `SCHEMA_VERSION` did not change | Reuse the directory directly; no reimport required. |
| `UnsupportedContractVersion` (host or browser tab) | Client sent schema/RPC v1 to a v2 host or vice versa | Upgrade the client, worker bundle, and native binary together. Keep the dictionary directory. |
| `SchemaVersion` | Incompatible SQLite schema | Reimport source Yomitan ZIPs into a fresh directory. |
| Rust `InvalidStore` or host `CorruptData` | Wrong installation path, missing catalog or damaged data | Check the directory and restore a matching backup. See [storage recovery](storage.md#open-or-verify-an-installation). |
| `StaleResolution` or `ForeignResolution` | Handle used after release, session close, or worker restart | Call `resolve` again on the current session; never reuse handles across sessions or worker generations. |

## Rust API changes

Core lookup types (`Engine`, `Catalog`, `LookupSession`, `PositionQuery`, `TextQuery`, `PreparedText`, `Resolution`,
`OwnedResolution`, `Word`, `OwnedWord`, `LoadedResolution`, `LoadedWord`, `DictionarySection`, `DictionaryMetadata`,
typed offsets/spans, `ContextAnalyzer`, errors, `CancellationToken`) remain at the crate root. Low-level retrieval
options, hits, normalization rules, deinflection steps, context ranking metadata, and FormOf traversal types move to
`tachibana::search`. The glossary type `tachibana::FormOf` stays at the root. Experimental policy knobs (`ContextPolicies::normalized_spelling`, `ContextPolicies::split_pairs`,
`NormalizationOptions::hiragana_to_katakana_min_chars`) are gated behind `feature = "eval"`.

| 1.x Rust call | 2.0 replacement |
|---|---|
| `use tachibana::{JapaneseLookupOptions, NormalizationOptions, FormOfOptions, ...}` | `use tachibana::search::{JapaneseLookupOptions, NormalizationOptions, FormOfOptions, ...}` |
| `Importer`, `contract::HostInstaller`, `Metadata`, `contract::Metadata` | `Catalog`, `contract::HostCatalog`, `DictionaryMetadata`, `contract::DictionaryMetadata` |
| `truncated()` on `LookupAtResults`, `JapaneseLookupResults` and `FormOfResolution` | `is_truncated()` |
| `HostSession::articles(&req)` | `HostSession::load_articles(&req)` |
| `HostSession::lookup_reader(&req)` | `session.at_utf16(text, unit).resolve()?` (native) or `host.resolve(&req, &cancel)?` (host v2) |
| `HostSession::lookup_reader_cards(&req)` | `session.at_utf16(text, unit).load()?` (native) or `host.lookup_words(&req, &cancel)?` (host v2) |
| `HostSession::reader_options(&opts)` | Removed; native queries pick contextual or dictionary-only behavior from `ContextMode` and attached session components. |
| Repeated lookups on one passage | `let doc = session.prepare(text)?; doc.at_utf16(unit).resolve()?;` |
| Inspecting why a word ranked or disappeared | `session.at_utf8(text, byte).explain()?` (`tachibana::diagnostics`) |

See compiling examples under [`examples/`](../examples/): `quickstart`, `reader`, `lazy_loading`, `prepared_text`,
`morphology`, `custom_analyzer`, `multiple_dictionaries`, and `diagnostics`.

## Host contract v1 to v2

`CONTRACT_SCHEMA_VERSION` is now `2`. For `resolve`, `lookup_words` and `load_selected`, pass a
`CancellationToken` and set `schema_version: 2`. These requests reject unknown JSON fields.
The Rust constructors [`ResolveRequest::new` and `LoadSelectedRequest::new`](../src/contract/v2/model.rs)
set the version automatically. `release_resolution` takes only the resolution ID.

Read the first term at `response.words[0].term` after `lookup_words`. After `load_selected`,
each item pairs its selected word ID with the article details at `response.words[0].details`.
Check for an empty list before indexing either response.

### Calls and payloads

| v1 host call / type | v2 replacement | Notes |
|---|---|---|
| `lookup_reader(&ReaderLookupRequest)` | `resolve(&ResolveRequest, &CancellationToken)` -> `ResolveResponse` | Returns `resolution_id`, `decision`, and `words` without reading article bodies. Release the handle with `release_resolution`, even when `words` is empty. |
| `lookup_reader_cards(&ReaderLookupRequest)` | `lookup_words(&ResolveRequest, &CancellationToken)` -> `LookupWordsResponse` | One-call eager path; retains no handle and deduplicates repeated words and articles. |
| Manual `articles` / `term_meta` / `tags` after `lookup_reader` | `load_selected(&LoadSelectedRequest, &CancellationToken)` -> `LoadSelectedResponse` | Loads requested `SelectedWordId`s in original selection order, collapsing duplicates and preserving `decision.highlight`. |
| `HostSession::cancel(request_id)` for reader calls | Share a `CancellationToken` only across calls that should cancel together | `request_id` is correlation-only; a late cancel never leaks across sessions reusing an ID. Legacy non-reader calls still honor `cancel(request_id)`. |
| `ReaderLookupProfile::{Automatic, Extended, Contextual, Recall}` | `ContextMode::{Automatic, Disabled, Required}` on `ResolveRequest` | `Automatic` uses the analyzer when present and falls back to `Disabled` selection on failure while reporting `context_status = "Failed"`. Use `lookup_japanese_at` for `JapaneseLookupOptions::recall()`. |
| `ReaderLookupOptions::{limit, word_hits, ...}` | `ResolveRequest::max_words: Option<u32>` | `max_words` caps displayed words after grouping and recovery; retrieval hit budgets remain internal to the reader profile. Zero returns `InvalidLimit`. |

### Presets and limits

| Area | v1 behavior | v2 behavior |
|---|---|---|
| Retrieval vs display cap | `limit` capped pre-grouping hits; `word_hits` expanded dictionary coverage. | Reader keeps internal retrieval budgets and adds `max_words` as a post-selection display cap. `limits_reached` distinguishes retrieval limits, `LemmaHits`, and `MaxWords`. |
| Duplicate articles and words | `lookup_reader_cards` could emit duplicate rows across spans or repeat a recovered word. | Words consolidate by `(term, reading)` and sections consolidate unique `EntryRef` rows while retaining all evidence spans. |
| Lemma recovery truncation | Silently omitted when recovery hit its 64-row cap. | Reported explicitly as `LimitReason::LemmaHits` / `"LemmaHits"`. |
| Host resource budgets | Unbounded handle lifetime (no server-side handles). | Per session: 32 live resolutions (`MAX_RESOLUTIONS`), 4 MiB retained selections (`MAX_SELECTION_BYTES`), 1,024 word IDs per `load_selected` (`MAX_SELECTED_WORDS`), 16 MiB uncompressed JSON response (`MAX_RESPONSE_BYTES`). |

### New error codes

| `ContractErrorCode` | When returned | Client action |
|---|---|---|
| `UnsupportedContractVersion` | Request `schema_version != 2` or mismatched browser RPC peer | Align client and host versions. |
| `InvalidWordId` | Word ID missing or belongs to another resolution | Pass only `SelectedWord.id` from the same `ResolveResponse`. |
| `ForeignResolution` | Handle belongs to another `HostSession` or worker generation | Resolve again on the active session. |
| `StaleResolution` | Handle was already released | Resolve again if still needed. |
| `ResolutionCapacity` | The next selection would exceed 32 handles or 4 MiB in total | Release unused handles. If the selection alone is too large, reduce `max_words`. Existing handles stay valid. |
| `ResponseTooLarge` | Serialized response exceeds 16 MiB | Load a smaller subset via `load_selected`. |
| `ContextAnalysis` | `ContextMode::Required` with missing or failed analyzer, or failed `analyze_text` | Check analyzer availability or fall back to `Automatic` / `Disabled`. |

## CLI and browser package (`@ilyankin/tachibana` 0.3.0)

- **CLI `tachibana reader`:** Replaced `--profile`, `--limit`, `--word-hits`, and policy override flags with
  `--context-mode automatic|disabled|required`, `--max-words <N>`, and `--explain`. JSON output exposes `response`
  (`LookupWordsResponse`), `budgets` (`word_cap`, `word_cap_reached`, `retrieval_limits_reached`), and optional `diagnostics`.
- **CLI `tachibana eval-cards` → `eval-words`:** Emits `schema: "reader-words-v1"` with
  `measured_call: "HostSession::lookup_words"` and single-reader v2 results in top-level `variants`.
  Report and dataset fields are renamed: `card_top_1`, `card_top_3`, `card_recall`, `card_span`, `card_rank` →
  `shown_*`; `cards` → `shown`; `taps` → `positions`; `all_taps_top_1` → `all_positions_top_1`; dataset
  `card_labels` → `reader_labels`; `tap_span` → `position_span`. Writers emit only the new names. Readers accept
  both, and `--compare-with` reads `reader-cards-v1`, `-v2` and `-v3` baselines. The `reader_taps` example flag
  `--cards` is now `--words`.
- **Browser package `@ilyankin/tachibana` `0.3.0` (`tachibana-wasm` `0.3.0`):** Replaced `lookupReader` and
  `lookupReaderCards` with `resolve`, `loadSelected`, `releaseResolution`, and `lookupWords` (UTF-16 offsets by
  default, `schema_version: 2`, camelCase `*Input` wrappers). Multi-tab coordination keeps the shared OPFS lock
  `tachibana:leader:<directory>`, negotiates RPC/contract v2, rejects mismatched v1/future peers with
  `UnsupportedContractVersion`, binds `ResolutionId` handles to `workerGeneration`, and never replays `loadSelected`
  or `releaseResolution` across worker restarts or leader failover.

## Kotlin and Swift adapter example

Pin `uniffi = "=0.32.0"` in the host binding crate to match `tachibana`. The snippets below mirror the tested UniFFI
smoke wrapper in [`tests/bindings/`](../tests/bindings/) (verified on macOS via `bash tests/bindings/check.sh`).
`Reader` and `Operation` belong to the [test wrapper](../tests/bindings/src/lib.rs).
Expose equivalent operations in your own binding crate before using these snippets.

### Kotlin (JVM / Android adapter)

```kotlin
val op = Operation() // wraps tachibana::CancellationToken
val tap = ResolveRequest(
    schemaVersion = 2u,
    requestId = 1uL,
    text = "🍡生",
    position = 2u,
    unit = CoordinateUnit.UTF16_CODE_UNITS,
)
val resolved = reader.resolve(tap, op)
try {
    val ids = resolved.words.take(1).map { it.id }
    val loaded = reader.loadSelected(
        LoadSelectedRequest(2u, 2uL, resolved.resolutionId, ids),
        op,
    )
    // Render loaded.decision.highlight and loaded.words
} finally {
    reader.releaseResolution(resolved.resolutionId)
}
```

### Swift (iOS / macOS adapter)

```swift
let op = Operation() // wraps tachibana::CancellationToken
let tap = ResolveRequest(
    schemaVersion: 2,
    requestId: 1,
    text: "🍡生",
    position: 2,
    unit: .utf16CodeUnits
)
let resolved = try reader.resolve(request: tap, op: op)
defer { try? reader.releaseResolution(id: resolved.resolutionId) }

let ids = resolved.words.prefix(1).map(\.id)
let loaded = try reader.loadSelected(
    request: LoadSelectedRequest(
        schemaVersion: 2,
        requestId: 2,
        resolutionId: resolved.resolutionId,
        wordIds: ids
    ),
    op: op
)
// Render loaded.decision.highlight and loaded.words
```

For one-call eager lookups where no handle needs to be retained, call `reader.lookupWords(tap, op)` in Kotlin or
`try reader.lookupWords(request: tap, op: op)` in Swift. Always create a fresh `Operation` token per independent lookup
and call `op.cancel()` when the user dismisses the popup or moves to another word.
