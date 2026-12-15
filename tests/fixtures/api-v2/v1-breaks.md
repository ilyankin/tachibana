# Deliberate 1.x to 2.0.0 breaks

This list separates intentional `1.x -> 2.0.0` breaking changes from the frozen 2.0 SemVer baseline in this directory.
Full migration instructions live in [docs/migration-v2.md](../../../docs/migration-v2.md) and the contract rationale in
[docs/decisions/0011-host-contract-v2.md](../../../docs/decisions/0011-host-contract-v2.md).

## Rust crate (`tachibana` 2.0.0)

| Removed or changed 1.x surface | 2.0.0 replacement |
|---|---|
| Root re-exports of low-level search/morphology/normalization/`FormOf` types (`LookupHit`, `JapaneseLookupOptions`, `ContextPolicies`, `NormalizationOptions`, `FormOfOptions`, `Inflection`, etc.) | Exported under `tachibana::search::*`; `LookupSession` low-level methods remain |
| Public fields `ContextPolicies::{normalized_spelling, split_pairs}` and `NormalizationOptions::hiragana_to_katakana_min_chars` | Hidden behind `#[cfg(feature = "eval")] #[doc(hidden)]` |
| `tachibana::Importer`, `tachibana::contract::HostInstaller`, `tachibana::Metadata`, `tachibana::contract::Metadata` | `tachibana::Catalog`, `tachibana::contract::HostCatalog`, `tachibana::DictionaryMetadata`, `tachibana::contract::DictionaryMetadata` |
| `tachibana::search::*::truncated()` | `is_truncated()` (matches `Resolution`, `OwnedResolution`, `CandidateSet`, `LoadedResolution`) |
| `tachibana::contract` v1 reader methods (`HostSession::lookup_reader`, `HostSession::lookup_reader_cards`, `HostSession::reader_options`, `HostSession::articles`) | `HostSession::resolve`, `HostSession::load_selected`, `HostSession::release_resolution`, `HostSession::lookup_words`, `HostSession::load_articles` |
| `tachibana::contract` v1 reader DTOs (`ReaderLookupProfile`, `ReaderLookupOptions`, `ReaderLookupRequest`, `ReaderLookupResponse`, `ReaderCardsResponse`, `ReaderCard`, `ReaderSection`, `ReaderWord`) | `ResolveRequest`, `LoadSelectedRequest`, `ResolveResponse`, `LoadSelectedResponse`, `LookupWordsResponse`, `LookupDecision`, `SelectedWord`, `SelectedWordId`, `ResolutionId`, `LoadedWord`, `WordDetails`, `DictionarySection` |
| `CONTRACT_SCHEMA_VERSION = 1` and request-ID cancellation for reader calls | `CONTRACT_SCHEMA_VERSION = 2` and explicit `&CancellationToken` on v2 lookup calls |
| Duplicate articles within one word or repeated across loaded words | Deduplicated per resolution and per dictionary section; `WordId` / `SelectedWordId` scoped to issuing session |

## Clients and tooling

| Component | Deliberate 2.0 / 0.3.0 break |
|---|---|
| `@ilyankin/tachibana` (`0.3.0`) | `RPC_PROTOCOL_VERSION = 2`, `HOST_CONTRACT_SCHEMA_VERSION = 2`; removed `lookupReader` / `lookupReaderCards`; added `resolve`, `loadSelected`, `releaseResolution`, `lookupWords`; camelCase hand-written `*Input` options (`ResolveInput`, `LoadSelectedInput`, etc.); handle-dependent calls fail fast with `ForeignResolution` / `StaleResolution` on worker replacement instead of silent replay |
| `tachibana-wasm` (`0.3.0`) | Removed `lookup_reader` / `lookup_reader_cards`; added `resolve`, `load_selected`, `release_resolution`, `lookup_words`, `load_articles`; generated `tachibana_wasm.d.ts` drops all v1 reader DTOs and eval-only option fields |
| `tachibana-cli` (`2.0.0`) | `tachibana lookup` defaults to v2 reader selection/words; `tachibana eval-cards` is now `tachibana eval-words` and writes `reader-words-v1` (retains `--compare-with` read support for `reader-cards-v1` to `-v3` baselines) |
| Native bindings (`uniffi = "=0.32.0"`) | Generated Kotlin/Swift types reflect v2 contract records and enums; `ContractErrorCode` adds `UnsupportedContractVersion`, `InvalidWordId`, `ForeignResolution`, `StaleResolution`, `ResolutionCapacity`, `ResponseTooLarge` |
