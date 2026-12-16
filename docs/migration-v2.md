# Migrate from Tachibana 1.x to 2.0

Keep your 1.x dictionary directory. The SQLite schema stays the same.
If your app calls the host API, update its reader requests to schema version 2.

| If you use | Start here |
|---|---|
| Rust | [Update imports and lookup calls](#rust-api-changes) |
| Native bindings | [Update host requests](#host-contract-v1-to-v2) and [regenerate Kotlin or Swift bindings](#kotlin-and-swift-adapter-example) |
| The command line | [Update reader flags](#cli-reader) or [migrate evaluation scripts](#evaluation-scripts) |
| npm | [Update the client, worker and WASM together](#browser-client) |

## Store compatibility and recovery

| Symptom | Cause | Action |
|---|---|---|
| Existing 1.x dictionary directory opens normally | `SCHEMA_VERSION` did not change | Reuse the directory directly; no reimport required. |
| `UnsupportedContractVersion` (host or browser tab) | Client sent schema/RPC v1 to a v2 host or vice versa | Upgrade the client, worker bundle, and native binary together. Keep the dictionary directory. |
| `SchemaVersion` | Incompatible SQLite schema | Reimport source Yomitan ZIPs into a fresh directory. |
| Rust `InvalidStore` or host `CorruptData` | Wrong installation path, missing catalog or damaged data | Check the directory and restore a matching backup. See [storage recovery](storage.md#open-or-verify-an-installation). |
| `StaleResolution` or `ForeignResolution` | Handle used after release, session close, or worker restart | Call `resolve` again on the current session; never reuse handles across sessions or worker generations. |

## Rust API changes

Keep importing `Engine`, `Catalog`, `LookupSession` and the reader types from the crate root.
This includes queries, prepared text, resolutions, words, dictionary sections and metadata,
typed offsets and spans, `ContextAnalyzer`, errors and `CancellationToken`.

Move low-level options, hits, normalization rules, deinflection steps, context ranking
metadata and FormOf traversal types to `tachibana::search`. The glossary type
`tachibana::FormOf` stays at the root.

Enable `eval` if your experiments use `ContextPolicies::normalized_spelling`,
`ContextPolicies::split_pairs` or `NormalizationOptions::hiragana_to_katakana_min_chars`.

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

## CLI reader

Replace `reader --profile` with `--context-mode automatic`, `disabled` or `required`.
Remove the old policy overrides. To limit what the reader displays, pass
`--max-words <N>`. The old `--limit` and `--word-hits` flags counted hits before grouping,
so the same number can give a different result.

For JSON output, read `result.response` for the words and `result.budgets` for limits.
Add `--explain` for `result.diagnostics`. The [CLI guide](cli.md#reader-lookup-and-sudachi)
shows how to pass a tap position.

## Evaluation scripts

Rename `eval-cards` to `eval-words`. In the `reader_taps` example, replace `--cards`
with `--words`. The new report uses `schema: "reader-words-v1"` and
`measured_call: "HostSession::lookup_words"`. Read the results from `variants`.

| Input or report | Old field | New field |
|---|---|---|
| Dataset | `card_labels` | `reader_labels` |
| Dataset | `tap_span` | `position_span` |
| Report | `card_top_1`, `card_top_3` | `shown_top_1`, `shown_top_3` |
| Report | `card_recall`, `card_span`, `card_rank` | `shown_recall`, `shown_span`, `shown_rank` |
| Report | `cards`, `taps` | `shown`, `positions` |
| Report comparison | `all_taps_top_1` | `all_positions_top_1` |

Tachibana reads both sets of names and writes only the new ones. You can still
compare against `reader-cards-v1` through `reader-cards-v3` with `--compare-with`.

## Browser client

Deploy `@ilyankin/tachibana` 0.3.0 with its worker and `tachibana-wasm` 0.3.0.
Reload older tabs. The client uses UTF-16 positions by default and accepts camelCase
input fields. It sets `schema_version: 2` for you.

- Replace `lookupReaderCards` with `lookupWords` to get definitions immediately.
- Replace `lookupReader` with `resolve`, then call `loadSelected` for the words you
  need. Always call `releaseResolution` in a `finally` block, even for an empty list.

Tabs still share the OPFS lock `tachibana:leader:<directory>`. They check RPC and
host contract versions before sharing a worker. A mismatch raises `UnsupportedContractVersion`.
If the worker restarts or another tab takes over, call `resolve` again. Each
`ResolutionId` belongs to one `workerGeneration`, so the client never replays
`loadSelected` or `releaseResolution` on a replacement worker.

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
