# 0002. Publish immutable snapshots through the SQLite catalog

Active. Decided on 2026-10-20.

## Context

Readers need the previous version of a dictionary while an import runs. The options
were to update the database in place or publish a separate database for each version.

## Decision

The importer writes a snapshot to a UUID directory and switches the active version in
one catalog transaction. Open sessions keep their original snapshots. Native sessions
retain access through open file handles. The host file adapter defers deletion until
the last session closes.

## Consequences

An interruption between writing the snapshot and committing the catalog can leave an
inactive snapshot for garbage collection. A schema change can require a fresh import.

See [installation tests](../../tests/installation.rs), [integrity tests](../../tests/storage_integrity.rs),
and the [storage format](../storage.md).
