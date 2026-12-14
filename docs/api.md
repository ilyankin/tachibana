# Lookup API

- [Cargo features](#cargo-features)
- [Compatibility](#compatibility)
- [Sessions and exact lookup](#sessions-and-exact-lookup)
- [Japanese lookup](#japanese-lookup)
- [Load reader cards in Rust](#load-reader-cards-in-rust)
- [Context ranking](#context-ranking)
- [Frequency dictionaries](#frequency-dictionaries)
- [Limits and cancellation](#limits-and-cancellation)
- [Host contract](#host-contract)
- [Source data](#source-data)

## Cargo features

The default features are `import` and `zstd-c`.

| Feature | Enables |
|---|---|
| `import` | Yomitan and frequency ZIP import, and `HostInstaller` |
| `zstd-c` | Native encoding with C libzstd. Enables `import`. |
| `uniffi` | UniFFI derives for Kotlin and Swift |
| `typescript` | TypeScript declarations for contract types |
| `eval` | Corpus evaluation. Enables `import`. |

Disable default features to read existing installations, including installed
frequency dictionaries, without import support. See [browser builds](platforms.md) for
WebAssembly dependencies.

## Compatibility

| Interface | Versioning |
|---|---|
| Rust library | The documented public Rust API and supported Cargo features follow [Cargo SemVer](https://doc.rust-lang.org/cargo/reference/semver.html) from `1.0.0`. The `eval` feature serves repository tooling and can change between releases. |
| Host bindings | Keep the serialized contract version for additive changes. Increment `CONTRACT_SCHEMA_VERSION` for incompatible wire changes. The UniFFI and TypeScript integrations follow the public host contract and their documented representations. |
| Dictionary installations | SQLite has a separate schema version. If it differs from the version supported by the engine, reimport the source ZIPs into a fresh directory. See [installation errors](storage.md#open-or-verify-an-installation). |

## Sessions and exact lookup

`Engine::open` checks an existing SQLite catalog. Clone the engine handle to share its
configuration. Each `LookupSession` opens read-only connections to the active snapshots in
installation order and keeps them across updates. A session is not `Sync`. Use separate
sessions for independent requests or `HostSession` to serialize access with a mutex.

| Method | Matches |
|---|---|
| `lookup_exact(query, limit)` | Exact term or effective reading. An empty source reading means the term. |
| `lookup_at(text, position, options, cancellation)` | Exact spans that contain the tapped Unicode scalar, including spans that start before it. |
| `load_article(&EntryRef)` | The article body for a hit. The reference identifies a snapshot and row in this session. |

Exact matches follow bank and row order. A row that matches both keys appears once.
The limit must be positive. Check `truncated` for omitted matches. See
[`LookupSession`](../src/engine.rs) and [exact lookup](../src/lookup.rs).

```rust,no_run
use tachibana::{CancellationToken, Engine, LookupAtOptions, Utf8Span};

fn main() -> Result<(), tachibana::Error> {
    let session = Engine::open("data/dictionaries")?.session()?;
    let text = "🍡猫と猫";
    let (_, last_cat) = text.split_once('と').unwrap();
    let position = Utf8Span::of(text, last_cat).unwrap().start();
    let cancel = CancellationToken::default();
    let result = session.lookup_at(text, position, &LookupAtOptions::default(), &cancel)?;
    for found in &result.hits {
        println!("{} → {}", &text[found.span.range()], found.hit.term);
    }
    println!("Limits: {:?}", result.limits_reached);
    Ok(())
}
```

Use [`Utf8Span::of(text, part)`](../src/text.rs) when you already have a slice of the input.
It identifies the exact occurrence. In the example, the second 猫 starts at byte 10
and UTF-16 unit 4. Empty slices and separately allocated copies return `None`.
Use `Utf8Span::new(text, start..end)` for explicit ranges, including empty ones.

`lookup_at` and `lookup_japanese_at` accept `Utf8Offset`, `Utf16Offset` or `TextPosition`.
Each call checks the offset against the supplied text before analysis. A tap must start
a Unicode scalar. The end of the text is a valid span boundary and an invalid tap.
Invalid UTF-8 taps return `InvalidPosition`. Invalid UTF-16 taps, including positions
inside surrogate pairs, return `InvalidUtf16Position`. `TextCoordinateMap` indexes
scalar boundaries in both units and converts offsets in logarithmic time.

Exact tap lookup counts Unicode scalars, including combining accents U+0300–U+036F
and variation selectors. Letters, numbers, and Japanese voicing marks form candidates.
Whitespace, punctuation, and ordinary emoji split them. Lookup orders matches by
longest span, earliest start, then dictionary and row order. The same entry can appear
on multiple spans. See [limits](#limits-and-cancellation).

## Japanese lookup

`lookup_japanese` searches the whole query. `lookup_japanese_at` applies the same
rules to the fragments that contain the selected position. Each hit carries its source
span, normalization and inflection steps, and any requested FormOf paths. The match
kind describes the final lookup key. Article bodies load separately.

```rust,no_run
use tachibana::{CancellationToken, Engine, JapaneseLookupOptions, Utf8Offset};

fn main() -> Result<(), tachibana::Error> {
    let session = Engine::open("data/dictionaries")?.session()?;
    let text = "🍡食べました。";
    let result = session.lookup_japanese_at(
        text,
        Utf8Offset::new(text, 7)?,
        &JapaneseLookupOptions::default(),
        &CancellationToken::default(),
    )?;
    for found in &result.hits {
        println!("{} → {}: {:?}", &text[found.span.range()], found.hit.term, found.transformations);
    }
    println!("Limits: {:?}", result.limits_reached);
    Ok(())
}
```

Rust defaults leave `normalization` and `form_of` unset. The CLI enables both for
`search` and `search-at`. Use `NormalizationOptions::default()` for the following rules.

| Rule | Effect |
|---|---|
| Kana and width | Expand half-width katakana and combining voicing marks. Convert kana across scripts with boundary checks. Full hiragana spans such as `こーひー` can match `コーヒー`. |
| Repetition and emphasis | Expand iteration marks. Collapse repeated `っ` and `ー`, and treat a tilde after kana as `ー` when enabled. |
| Long vowels | Expand forms such as `きれー → きれい` and `おーきい → おおきい`. Variants share the candidate budget. Disable with `prolonged_sound = false`. |
| NFKC and kanji variants | Normalize full-width Latin characters, CJK compatibility forms such as `㍿`, and variants such as `國 → 国`. Include the [mapping data licenses](../third_party/kanji-variants) in app notices. |
| Variation selectors | Strip U+FE00–FE0F and U+E0100–E01EF from lookup keys. Keep them in the source span. Exact spelling wins on an otherwise equal match. |

`hiragana_to_katakana` skips mixed-script spans and never reverses a
katakana-to-hiragana conversion. It defaults to true in Rust normalization options
and false when omitted from older JSON. `kana_script_boundary` protects spans such as
`急いで|ﾀｸｼｰ`. Direct and deinflected readings on the same span outrank reverse kana
conversion. `hiragana_to_katakana_min_chars` defaults to 0 and is outside the reader
profiles. See [normalization rules](../src/language/normalize.rs).

### Deinflection

Deinflected candidates require an exact source rule token (`v1`, `v5`, `vs`,
`vz`, `vk`, or `adj-i`). Lookup checks the class before the SQL row limit, including
reading matches. Direct lookup still matches entries with empty or unknown rules.
For example, `vz` maps `論じました` and `論ぜず` to `論ずる`.

Each step checks its conjugation class and which forms can occur inside it.
For example, `食べさせられている → 食べさせられる → 食べさせる → 食べる`
is allowed. A FormOf target does not lend its class to an untagged source.
The [deinflector](../src/language/deinflect.rs) and [form cases](../tests/cases/forms.md)
list supported chains and exceptions.

| Morphology group | Default | Examples |
|---|---|---|
| `extended` | On | `-たがる`, `-だろう`, `-でしょう` |
| `stem` | On | 連用形, adjective `-く` and `-き`, `-ず`, `-そう`, short causative |
| `connective` | On | `-ば`, `-たら`, `-ながら`, `-すぎる`, and contracted forms such as `見りゃ` |
| `auxiliary` | On | `-なさい`, `-ぬ`, `-てみる`, `-てくる`, and contractions such as `分かんない` |
| `kansai` | Off | `-へん`, `-ひん`, `買うて`, `買うた` |

### FormOf links

`resolve_form_of` follows exact term or reading keys within the source snapshot.
It makes a depth-first traversal in source link and target row order. Paths and
branches stay distinct. Cycle detection applies to each path. Each step includes
the source link, its zero-based ordinal, source rules, and target header.

```rust,no_run
use tachibana::{CancellationToken, Engine, FormOfOptions, FormOfOutcome};

fn main() -> Result<(), tachibana::Error> {
    let session = Engine::open("data/dictionaries")?.session()?;
    let cancel = CancellationToken::default();
    for source in session.lookup_exact("喰べる", 20)?.hits {
        let result = session.resolve_form_of(&source.entry, &FormOfOptions::default(), &cancel)?;
        for path in &result.paths {
            if matches!(path.outcome, FormOfOutcome::Terminal) {
                if let Some(last) = path.steps.last() {
                    let article = session.load_article(&last.target.entry)?;
                    println!("{}: {:?}", article.term(), article.meanings());
                }
            }
        }
        println!("Limits: {:?}", result.limits_reached);
    }
    Ok(())
}
```

| Outcome | Meaning |
|---|---|
| `Terminal` | The entry has no further links. It may have no translation. A source with no links yields an empty path. |
| `MissingTarget`, `Cycle` | A path ended normally because its target was absent or repeated an ancestor. |
| `DepthLimit`, `LinkLimit`, `TargetLimit` | The call reached a budget. It returns partial paths and reports truncation. |

Defaults are depth 8, 64 links, and 128 targets. Depth ranges from 0 to 64.
Link and target budgets are positive and shared across the call. The counters exclude
probe rows beyond the budgets. Paths preserve source and intermediate entries. The tap
span still refers to the input text. See [FormOf resolution](../src/form_of.rs).

### Hit order

Within one span, lexical ranking starts with dictionary installation order.
It then compares spelling preferences, term versus reading-only matches, exact
score in descending order, and transformation cost. Spelling preferences include
reverse kana conversion, polite prefixes, emphatic sequences, and middle dots.
Across spans, the default order starts with length and uses path length and
position to break ties. Ranked modes keep
the best path per entry and span before applying the hit limit. `SourceOrder`
keeps every path in source order.

Set `diversify_spans = true` to take the best hit from each span before taking second
hits. The selected hits keep their original relative order and the first hit stays
first. This shares the existing budgets and is incompatible with `SourceOrder`.
The CLI flag is `search-at --diverse-spans`. See [ranking code](../src/japanese_lookup.rs).

## Load reader cards in Rust

In the 2.0 working tree, use [`session.search(text)`](../src/query/text.rs) for the entire
input or [`session.at(text, position)`](../src/query/tap.rs) for a word under a tap.
Use `at_utf8(text, byte)` or `at_utf16(text, unit)` for an integer offset at the start of a scalar.
Ruby bases always use UTF-8 spans. Whole-text search skips analysis and reports `ContextStatus::Disabled`.

| Whole-text query | Matches |
|---|---|
| `session.search("食べる").exact()` | Exact headword or reading in dictionary order |
| `session.search("食べました").matching(MatchMode::Inflected)` | Direct matches and standard deinflection |
| `session.search("ﾈｺ")` | The default extended profile, including normalization and FormOf traversal |

Choose one operation per query. `candidates()?` returns ranked hits before grouping, ruby
adjustment and lemma recovery. `resolve()?` selects words. Both leave article bodies unread.
`load_cards()?` selects words and loads their articles under one cancellation token.
Use [`explain()?`](#explain-a-selection) for the selection and its decision history.

```rust
use tachibana::{Cards, Error, LookupSession, Resolution};

fn search(session: &LookupSession) -> Result<Resolution<'_>, Error> {
    session.search("食べました").max_words(3).resolve()
}

fn popup(session: &LookupSession) -> Result<Cards, Error> {
    session.at_utf16("🍡食べました", 2).max_words(1).load_cards()
}

fn repeated(session: &LookupSession) -> Result<[Resolution<'_>; 2], Error> {
    let document = session.prepare("🍡生と生")?;
    let first = document.at_utf16(2).resolve()?;
    let second = document.at_utf8(10).resolve()?;
    Ok([first, second])
}
```

`max_words(n)` keeps the first `n` selected words and all their retained entries.
Omit it to keep every word within the retrieval budgets. Zero returns `Error::InvalidLimit`.
A positive cap leaves `candidates()` unchanged. Check `limits_reached()` even on an empty result.
`LimitReason::MaxWords` means at least one word was omitted. `Lookup(…)` and `LemmaHits` report
earlier cuts and can coexist with the display limit. Both builders enforce the
[same input bounds](../src/query/limits.rs) as the [host contract](#host-contract).

[`result.outcome()`](../src/result.rs) distinguishes `Found`, `TokenOnly` and `NoMatch`.
Use `result.highlight()` for the original selection and `word.span()` for each alternative.
`result.load_cards()?` loads all words. For a later load, pass a separate
cancellation token to `load_card_with_cancellation`, `load_cards_with_cancellation` or
`load_selected_with_cancellation`.

Pass IDs from `word.id()` to [`result.load_selected(&ids)?`](../src/cards.rs).
The batch reads each selected row once and returns cards in resolution order. An empty
selection retains the original highlight. A failed load leaves the decision available for retry.

A resolution borrows its session and can outlive its input text. Call `result.into_owned()`
to detach it, then `session.load_selected(&saved, &ids)?` to load cards later.
IDs from another resolution return `Error::InvalidWordId`. A change to the ordered
dictionary or metadata snapshots, titles, frequency profile or selected rows returns
`Error::StaleResolution`. Resolve again against the new installation in that case.

### Reuse text across taps

Use [`session.prepare(text)?`](../src/query/prepared.rs) when a reader revisits a passage.
Preparation checks the byte limit and indexes scalar boundaries once. It borrows the text
and session. Each `at(position)`, `at_utf8(byte)` or `at_utf16(unit)` starts a fresh query
with its own ruby, context mode, word cap and cancellation token. A resolution only borrows
the session, so you can drop the document before loading cards.

The first successful tap with context supplies both primary tokens and any nested units.
Call `document.tokens()?` to borrow the primary tokens. Calling it first requests only
primary tokens. The analyzer may then tokenize again on the first contextual tap to get
nested units. Both calls must agree on the primary tokens. A failed or cancelled analysis
can be retried. Without an analyzer, `tokens()` returns `Error::ContextUnavailable` and
automatic taps still use dictionary lookup. Drop the document to release its index and analysis.

### Explain a selection

Call `explain()?` once on a tap, prepared tap or whole-text query. The
[`Explanation`](../src/diagnostics.rs) owns the selection and the evidence from that execution.
A later query can return a different answer if the analyzer recovers from a failure.

```rust
use tachibana::{Error, LoadedCards, LookupSession};

fn inspect(session: &LookupSession) -> Result<LoadedCards, Error> {
    let trace = session.at_utf8("来ました", 3).explain()?;
    for event in trace.events() {
        println!("{} {:?} {:?}", event.reason.as_str(), event.old_rank, event.new_rank);
    }
    let selected = trace.resolution();
    let ids: Vec<_> = selected.words().iter().take(1).map(|word| word.id()).collect();
    session.load_selected(selected, &ids)
}
```

Inspect `direct_hits()` for ranked retrieval and `pre_filter_groups()` for groups after ruby.
For example, a polite auxiliary can enter the selection during recovery even when no direct group
matched its dictionary form. Follow `candidate` and `parents` within the same explanation.
Event ranks start at zero within a stage. Spans use UTF-8 bytes. Use `reason.as_str()` for stable
reason codes. Event order and detail may change. Ordinary queries collect no trace.

## Context ranking

Set `context.rerank = true` with a `ContextAnalyzer`. The engine ranks hits that fit the
token or a supported auxiliary chain. For example, `支えておいた` can match the full span
with a path to `支える`. The [guards](../src/context/guards.rs) can restore the original
order. Reranking preserves the hit set, spans, and transformations. The
[design decision](decisions/0010-context-reranking.md) describes the boundary between
reranking and adding hits.

`context.filter_katakana_names` is a separate retrieval filter. It drops
katakana-to-hiragana candidates for a whole katakana person-name token with a known
analysis and no canonical kanji spelling. Direct matches, place names, and other
paths remain. It is off by default and requires a tap position and an analyzer.
The result reports `katakana_name_candidates_filtered`.

### Inspect tokens in native Rust

In the 2.0 working tree, call [`session.analyze(text)?`](../src/engine.rs) to get a validated
[`Analysis`](../src/query.rs). Use `tokens()` for the primary stream and `units()` for optional
nested splits. `token_at(position)` takes a `Utf8Offset` in the original text. It can return
punctuation and unknown words. Gaps, zero-width insertions and the end of the text have no token.

Explicit analysis returns `Error::ContextUnavailable` when the session has no analyzer.
`Error::ContextAnalysis` retains the analyzer's failure. A later call retries failed analysis.
The session checks token order, source slices and nested partitions before caching a result.
Cloning an analysis shares its data, which stays valid when the session analyzes another text.

Use [`context(ContextMode::Required)`](../src/query/tap.rs) to require analysis or
`Disabled` to skip it. The default `Automatic` preserves the failure or absence in
`context_status()` and selects words as in `Disabled`. The v1 host retains its reader profiles.

### Attach Sudachi

Add [`tachibana-sudachi`](../crates/tachibana-sudachi/) as a Git or path dependency.
When using Git, take `tachibana` from the same Git tag or revision so Cargo resolves one
`tachibana` crate instance and `SudachiAnalyzer` satisfies `ContextAnalyzer`:

```toml
[dependencies]
tachibana = { git = "https://github.com/ilyankin/tachibana", tag = "v1.1.0" }
tachibana-sudachi = { git = "https://github.com/ilyankin/tachibana", tag = "v1.1.0" }
```

If another dependency pulls `tachibana` from crates.io, unify it with `[patch.crates-io]`:

```toml
[patch.crates-io]
tachibana = { git = "https://github.com/ilyankin/tachibana", tag = "v1.1.0" }
```

Supply a Sudachi system dictionary through `SudachiAnalyzer::open` or
`SudachiAnalyzer::from_bytes`. The byte constructor retains the dictionary in memory
and can read from OPFS. Tests use SudachiDict small in Mode C and
[compare both constructors](../crates/tachibana-sudachi/tests/sudachi_bytes.rs).
The crate builds the [vendored Sudachi](../third_party/sudachi-rs/README.md).

```rust,no_run
use tachibana::{
    CancellationToken, Engine, FrequencyDictionary, FrequencySource, JapaneseLookupOptions, Utf8Offset,
};
use tachibana_sudachi::SudachiAnalyzer;
use std::sync::Arc;

fn main() -> Result<(), tachibana::Error> {
    let frequency = FrequencyDictionary::open("frequency.zip", None)?
        .expect("the archive declares frequencyMode");
    let engine = Engine::open("data/dictionaries")?
        .with_frequency(FrequencySource::Archive(Arc::new(frequency)))
        .with_context_analyzer(Arc::new(SudachiAnalyzer::open("system.dic")?));
    let session = engine.session()?;
    let text = "押したくなかった";
    let found = session.lookup_japanese_at(
        text,
        Utf8Offset::new(text, 0)?,
        &JapaneseLookupOptions::contextual(),
        &CancellationToken::default(),
    )?;
    println!("{:?}", found.context); // Some(ContextRanking { reordered, fallbacks, promotions })
    Ok(())
}
```

`contextual()` enables normalization, FormOf, `FrequencyGuarded`, span diversification,
and context ranking with a 20-hit limit. Configure both an analyzer and frequencies.
Read `context` for reordering, the guards that restored the original order, and
promotions such as `DictionaryExpressionAtStart`. For example, a tap on the first
token of `見に行く` can bring the dictionary expression to the front.

When the analyzer returns `Error::ContextAnalysis`, low-level lookup keeps the chosen
profile and leaves `context` empty. A later request retries analysis. Use a sentence
or paragraph for context. Sudachi limits input to 49,149 UTF-8 bytes and normalized
text to 65,535 bytes. Calling the analyzer directly reports an error if either limit
is exceeded.

## Frequency dictionaries

A Yomitan v3 frequency ZIP can supply ranks (lower is better) or occurrences
(higher is better) by term and reading. Pass an explicit mode to override
`frequencyMode`. If neither supplies a mode, `FrequencyDictionary::open` returns
`Ok(None)`. An explicit rank mode skips zero values. Missing values have no rank.

| Ranking | Order within the ranked pool |
|---|---|
| `Frequency` | Dictionary score, frequency, then path complexity |
| `FrequencyGuarded` | Dictionary score, auxiliary transformation cost, frequency, then path complexity |

The guard keeps `入れました → 入れる` ahead of a longer analysis to `入る` when the
dictionary scores tie. Tense and politeness do not add auxiliary cost. Both modes
apply frequency to SQL row selection before its limit. Both require a profile.

```rust,no_run
use tachibana::{
    CancellationToken, Engine, FrequencyDictionary, FrequencySource, JapaneseLookupOptions, JapaneseRanking,
};
use std::sync::Arc;

fn main() -> Result<(), tachibana::Error> {
    let frequency = FrequencyDictionary::open("frequency.zip", None)?
        .expect("the archive declares frequencyMode");
    let engine = Engine::open("data/dictionaries")?
        .with_frequency(FrequencySource::Archive(Arc::new(frequency)));
    let session = engine.session()?;
    let mut options = JapaneseLookupOptions::default();
    options.ranking = JapaneseRanking::FrequencyGuarded;
    let found = session.lookup_japanese("みました", &options, &CancellationToken::default())?;
    println!("{:?}", found.hits);
    Ok(())
}
```

Share an archive profile through an `Arc`. To use installed frequencies, set
`FrequencySource::Installed { preferred, mode }`. The session selects the first
suitable enabled dictionary in installation order unless a suitable preferred
ID is set. The mode override applies to that preferred dictionary and a fallback
uses its own mode. Entries without usable numeric values contribute no key.
The engine reads `term_meta` from SQLite and reuses the profile for the same snapshot.
Check `session.frequency_dictionary()` before choosing a frequency ranking.

`Engine::open_frequency_archive` hashes the ZIP and reuses an installed index with
the same SHA-256, even for a disabled dictionary. Otherwise it reads the ZIP.
The CLI `--frequency` uses this path and selects `FrequencyGuarded` for `search`
and `search-at`. See [installed frequency tests](../tests/installed_frequency.rs)
and the [evaluation guide](evaluation/README.md).

## Limits and cancellation

| Budget | Exact tap lookup | Japanese lookup |
|---|---:|---:|
| Results | 20 | 20 |
| Word length in scalars | 32 | 32 |
| Source fragments | 1,024 | 1,024 |
| Total generated candidates | — | 4,096 |
| Inflection depth | — | 6 |

Word length ranges from 1 to 256 and Japanese candidate budgets from 1 to 65,536.
Inflection depth ranges from 0 to 8. Depth 0 keeps direct keys and reports `Depth`
if it skips a transformation. Use `lookup_exact` for exact keys longer than
the Japanese lookup limit. Exact tap lookup orders spans by length, start
position, then dictionary and row order. Its candidate text uses letters, digits,
voicing and combining marks, and variation selectors. Spaces, punctuation, and
ordinary emoji split candidates.

The Japanese candidate budget covers source and generated keys. In ranked modes,
it also caps cached headers and ranked paths separately. The final result limit
applies after ranking. Read `limits_reached` or `truncated()` even on an empty result.
FormOf link and target budgets are shared across hits in a request. See the
[limit definitions](../src/japanese_lookup.rs).

Share a `CancellationToken` between related calls. The engine checks it between
candidates, batches, and stages. An individual SQL call runs to completion.
Import checks cancellation between reads, rows, and before commit. Configure file,
byte, row, and metadata budgets through [`ImportLimits`](../src/installation.rs).

## Host contract

The [`contract`](../src/contract.rs) module provides owned DTOs for native bindings,
WebAssembly, and CLI. Native `HostEngine` and `HostSession` implement `Send + Sync`.
Use the [v2 requests](../tests/fixtures/contract-v2.json), [codes](../tests/fixtures/contract-codes-v2.json)
and [presets](../tests/fixtures/option-presets-v2.json) for the new reader operations.

### Load selected cards

1. Create a `ResolveRequest` with schema version 2 and a fresh `CancellationToken`. The tap
   defaults to automatic context. `max_words` limits displayed words after grouping and recovery.
   For all cards in one call, use `lookup_cards`. It retains no handle.
2. For lazy loading call `resolve`. Keep the issuing session, the returned `resolution_id`
   and each selected word's `id`. A decision can be `Found`, `TokenOnly` or `NoMatch`.
   Preserve unfamiliar outcome, context status, origin and limit strings.
3. Pass a `LoadSelectedRequest` to `load_selected`. Duplicate IDs collapse in display order.
   An empty subset preserves the original highlight. The session rejects any foreign word
   before article reads. A failed load leaves the selection intact.
4. Call `release_resolution` even for an empty result. Repeating release on the owner succeeds.
   An admitted load may finish. Future loads fail with `StaleResolution`. A replacement
   session rejects the handle with `ForeignResolution`. Drop the session to release all handles.

Use `request_id` for correlation. Share a token only for operations that should cancel together.
The legacy `cancel(request_id)` applies only to earlier operations. Use a new token for retries.
Each session retains up to 32 resolutions and 4 MiB of serialized selections in total.
Pass at most 1,024 IDs per request, including duplicates. Each response is limited to 16 MiB
of uncompressed JSON. See the [host limits](../src/contract/v2/registry.rs).
On `ResolutionCapacity`, release an unused handle. On `ResponseTooLarge`, try a smaller subset.
A single oversized word fails as a unit.

### Shared wire rules

- Select `Utf8Bytes` or `Utf16CodeUnits`. Positional responses return `DualOffset`
  and hits use `DualSpan`. The text and combined ruby readings are each limited to
  1 MiB UTF-8, and there are at most 65,536 ruby entries. Oversized requests return
  `LimitExceeded` before allocating the coordinate map.
- Errors carry `code`, `message`, and `request_id`. Read enum wire names from
  `as_str()` or Serde. Clients must accept unfamiliar response enum values in
  schema v1. `GlossaryItem` and `FormOfOutcome` use a `type` discriminator.
- Build Rust options from defaults or a profile, then set fields.
  `#[non_exhaustive]` permits new fields. Serde and UniFFI share input defaults.
  The required enum fields are `ranking`, `transformation_ranking`,
  `ReaderLookupOptions.profile`, and `HostEngineOptions.frequency`.
- `Article::score` is the exact number as a string. `score_f64` is approximate.
  Article content is in `glossary`. Frequency, pitch, and IPA use `MetaSource`.

With the `typescript` feature, host DTO fields of type `i64` or `u64` use
JavaScript `bigint` across the entire range, including small values. Text offsets
and other `u32` fields use `number`. Use `Tsify::into_js` and `Tsify::from_js` for
DTOs crossing the WASM boundary. For collections serialized with `serde_wasm_bindgen`,
enable `serialize_large_number_types_as_bigints(true)` to match the declarations.
The JSON wire schema encodes these fields as integer literals.

### Reader profiles

The [v1 fixture](../tests/fixtures/contract-v1.json) and [option presets](../tests/fixtures/option-presets.json)
cover the temporary legacy reader and the evaluation reference.

| Profile | Lookup behavior |
|---|---|
| `Automatic` | Use context with an analyzer and extended morphology otherwise. |
| `Extended` | Use extended morphology without context ranking. |
| `Contextual` | Require an analyzer and apply context policies. |
| `Recall` | Keep morphological paths in source order. Context and extra word hits are off by default. |

Outside `Recall`, reader profiles use `FrequencyGuarded` and diversify spans when
frequencies are available. Otherwise they use `Lexical`. Configure installed frequencies with
`HostFrequency::Installed { preferred, mode }` in `HostEngineOptions.frequency`.
The default is `Off`. Check `HostSession::has_frequency_dictionary()`. Attach the
analyzer with `HostEngine::with_context_analyzer` or pass a configured Rust engine
through `HostEngine::from`. A direct Japanese lookup with `context.rerank` and no
analyzer, or `FrequencyGuarded` and no frequency profile, returns `InvalidLookupOptions`.

The default reader request selects up to 16 hits before grouping. The engine can
then add hits from dictionaries without a selected hit for that word and span.
The default per-word budget is 16, including hits already selected. The engine takes
each eligible dictionary's best hit before its second hit and keeps the initial
order. Set `word_hits = Some(0)` to disable additions or `None` to follow the
profile. The response marks `WordHits` when the budget excludes eligible hits.

The contextual profile enables katakana person-name filtering, nested units,
reading ranking, particle pairs, kana expressions, particle capture, and dropping
particle homophones.
It also brings exact `かな` and `よね` matches to the front when tapping the
first of two adjacent final particles. Articles in the card follow the normal
dictionary order. See the [final-particle evaluation](evaluation/horizon-3/final-particle-pair-v1/README.md).
The non-Recall reader profiles use `WeightedTieBreak`. The Rust default Japanese
lookup leaves these policies off. Reader request overrides are optional and follow the
profile when absent. See the [profile experiments](evaluation/horizon-3/promotion.md)
and the [evaluation guide](evaluation/README.md).

### Reader results

| Call | Returns |
|---|---|
| `lookup_reader` | Words grouped by term and reading. `highlight` follows the first word. Fetch articles separately with `articles`. |
| `lookup_reader_cards` | Cards with articles grouped by dictionary, term tags, frequencies, pitch, and IPA. |
| `analyze_text` | All tokens, readings, and spans in both units. Returns an empty list without an analyzer and `ContextAnalysis` on analyzer failure. |

Pass book ruby in the request. A match supported by the ruby ranks ahead of a
conflicting reading. The span can include okurigana following the ruby base.
For example, ruby `みん` over `皆` followed by `な` can support the reading `みんな`.

Dictionary tag metadata comes from the dictionary's `tag_bank`. Identical term
tag names and categories merge with the lowest order and highest score. Definition
tags are resolved by name once per dictionary section. Unknown tags keep their
names with empty metadata. The host chooses styles and localized labels.

For context-enabled cards, the engine drops transformed-only matches on certain
function words. If no card covers the analyzer token, it can place the analyzer's
lemma or normalized form first and retain card fragments that match nested A/B units.
Only full-token cards get analyzer tags, and dictionary categories take precedence.
`token` reports the analyzer's span, lemma, UniDic tags, and OOV status even when
no dictionary card matched. With no cards, the token span can supply the highlight.
Analyzer failure still allows dictionary cards with an empty `token`.

A tap on a particle or an auxiliary that no installed dictionary lists returns no
cards under `Contextual` (`drop_particle_homophones`): the cards would be homophones
such as `蛾` for `が`. `highlight` and `token` still name the word, so show the
token's `lemma`, `reading`, and part-of-speech `tags` instead of an empty result.
Set `drop_particle_homophones = Some(false)` to keep the homophones. See the
[evaluation](evaluation/horizon-3/particle-homophones/README.md).
`Extended` and `Recall` skip tap analysis. `analyze_text` can reuse the same analysis
as a tap. See the [reader implementation](../src/contract/reader.rs).

## Source data

`TermEntry` preserves the eight Yomitan term fields, including exact JSON score
and the original glossary. Repeated sequence numbers remain separate rows.
JSON whitespace outside the glossary and escaping in headers can change.

`Glossary` stores raw JSON and identifies text, structured content, images,
FormOf, and unknown objects. `raw_json()` returns the saved fragment. `json()`
parses it on demand. `Metadata::raw_json()` preserves the source `index.json`.
`Entry::record()` returns the entry and `source()` identifies the one-based bank and row.

Use `Entry::meanings()` for translations marked by Jitendex-compatible dictionaries.
An empty list only means no marked translations were found. Use
`Entry::glossary_text()` for a general text projection, including ruby bases, block
boundaries, and image alt text. The host contract delivers the original glossary.

`DictionaryInfo` includes input SHA-256, counts, and uninterpreted banks.
Use `metadata(snapshot)` for source metadata and `load_resource(snapshot, path)`
for original resource bytes. Missing resources return `None`. The engine stores
resources as data. Sanitize HTML and CSS before rendering them.

The host contract loads the original glossary. Call `Entry::meanings()` to
extract marked translations from Jitendex-style dictionaries. An empty result
means the projection found no marked translations. For general text, use
`Entry::glossary_text()`, which keeps ruby bases, block boundaries, and image alt
text. `Entry::source()` reports the one-based bank and row.
