# Architecture decisions

| Decision | Status | Applies to |
|---|---|---|
| [0002. Immutable SQLite snapshots](0002-sqlite-snapshots.md) | Active | Imports, catalog, cleanup, schema changes |
| [0006. Versioned host contract](0006-host-contract.md) | Superseded by [0011](0011-host-contract-v2.md) | Legacy v1 DTOs and request-ID cancellation |
| [0010. Context ranking in the SDK](0010-context-reranking.md) | Active | Analyzers, word boundaries, hit order |
| [0011. Host contract v2](0011-host-contract-v2.md) | Active | Native reader queries, v2 DTOs, scoped handles, Kotlin, Swift, TypeScript |

For a new decision, record its date and status, the problem and options, the choice, its
costs, and how it was verified. When replacing a decision, link the two records and mark
the older one superseded.

See the [evaluation archive](../evaluation/README.md#archive) for closed experiments.
