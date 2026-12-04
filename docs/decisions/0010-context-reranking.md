# 0010. Rank context matches in the SDK

Active. Consolidates decision 0010 and later changes to context lookup.

## Context

Dictionary lookup finds candidates for a position in the source text. An analyzer can
help identify the word under the tap. The options were to use context in each client,
filter candidates during lookup, or reorder the engine's hits.

## Decision

Accept an optional `ContextAnalyzer`. The Sudachi implementation lives in a separate
crate. Rerank the existing hits without changing their article references, spans, or
transformations. Restore dictionary order when the analysis conflicts with the hits.
Use `word_hits` separately to fill in hits for selected words.

## Consequences

Clients can perform lookup and render cards without an analyzer. With an analyzer,
order may change and still use the same set of hits.

See [context tests](../../tests/context_ranking.rs), [tap cases](../../tests/cases/tap.md),
and the [evaluation guide](../evaluation/README.md).
