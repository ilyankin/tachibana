# Dictionary installations

Open your existing 1.x dictionary directory with `Engine::open`. Tachibana 2.0
uses the same SQLite schema (`SCHEMA_VERSION`). To check an installation, run
`tachibana verify <store>` and see [recovery steps](#open-or-verify-an-installation).

| Path | Purpose |
|---|---|
| `catalog.sqlite3` | Active dictionary versions. Uses WAL on native directory installations. |
| `snapshots/<uuid>/dictionary.sqlite3` | Immutable dictionary version. Uses DELETE journaling. |
| `.import.lock` | Coordinates imports with garbage collection. |
| `.snapshots.lock` | Coordinates reader opens with snapshot removal. |

Snapshots store entry headers, article bodies, FormOf links, and resources separately.
Keep the catalog's SQLite `-wal` and `-shm` files under SQLite's control.

On 64-bit native targets a snapshot reader maps up to 256 MiB of its file (`mmap_size`). The mapped pages count toward
the resident set. Do not truncate or rewrite a snapshot file while a session is open: a read of a lost page ends the
process with `SIGBUS`.

## Article bodies

`bodies` holds one zstd frame per entry, compressed with the dictionary in the `codec` table.
The `bodies_codec` row of `metadata` names the format inside the frames:

| `bodies_codec` | Written by | Contents |
|---|---|---|
| `zstd-split-1` | Imports after 2.0.0 | Field lengths, then the fields and the original JSON of each glossary item. Each frame has a checksum. See the [layout](../src/storage/body.rs). |
| `zstd-dict-1` | Imports up to 2.0.0 | The term-bank row as JSON. |

The reader supports both, so an existing installation needs no reimport. Reimport a dictionary to load its articles
faster. Tachibana 2.0.0 and older return `InvalidStore` for a `zstd-split-1` snapshot.

Loading an article checks the frame checksum and the field lengths. It does not parse the glossary JSON.
`verify_integrity` parses every item.

## Read headers in a pinned session

The internal [header batch](../src/engine.rs) groups references by snapshot and fetches each
entry ID once. The caller retains the original order and any repeated matches. A foreign
snapshot returns `SnapshotUnavailable`. A missing row returns `EntryNotFound`. Either error
or cancellation discards the entire batch.

The [SQLite reader](../src/storage/sqlite/headers.rs) selects the source location, term,
reading, rules and tag names from `entries`. It looks up only the referenced categories in
the same snapshot's `tags` table. An unknown name keeps its place with no category.
Both queries use existing primary keys. Reading headers requires no access to `bodies`
and no schema migration.

## Open or verify an installation

`Catalog::open` creates `.snapshots.lock` before catalog publication. The reader opens
the file read-only and takes a shared lock. Keep it when copying an installation.
If an older installation lacks the file, open it once with `Catalog::open` while it
is writable. The reader returns an I/O error until the lock file exists.

Before moving a copy to read-only media, close the hosts and switch the catalog to
`journal_mode=DELETE`. See [SQLite on read-only WAL databases](https://sqlite.org/wal.html#read_only_databases).

| Rust error | Meaning and recovery |
|---|---|
| `InvalidStore` | Check the directory, SQLite header, page lengths and `application_id`. If snapshots remain without a catalog, restore a matching backup. Opening `Catalog` preserves those snapshots. Without a backup, reimport the ZIPs into a fresh installation. |
| `SchemaVersion` | The SQLite `user_version` differs from [`SCHEMA_VERSION`](../src/storage.rs). Reimport the ZIP. |

Directory opens return `InvalidStore` for a partial page or snapshot page-count mismatch.
The [host contract](../src/contract/error.rs) reports `InvalidStore` as `CorruptData`.

To scan all pages, call `Engine::verify_integrity`
or `HostEngine::verify_integrity`, or run `tachibana verify <store>`. The scan covers the
catalog and active snapshots, including disabled dictionaries. It checks SQLite integrity,
foreign keys, article bodies, filters, and manifest counts. It reports the number of
snapshots checked. The CLI exits with a nonzero status on failure. Valid changes to
values or unused bytes can pass these checks.

The scan holds a shared snapshot lock until it completes. Dictionary removal, garbage
collection, and `HostCatalog::open` wait for it. `FileStore` supports the same scan.
With `FileStore`, Tachibana checks file existence and relies on SQLite and the host VFS
to detect truncation. The adapter cannot compare physical file length with the header.

## Publish and collect snapshots

Imports can build snapshots in parallel. Each import takes a shared `.import.lock`
from staging through commit. The final catalog transaction switches the active
version. A competing writer can time out. If the process stops before commit, the
previous version stays active and unused directories can remain.

`HostCatalog::collect_garbage` removes unused directories and snapshots outside
the active set. `HostCatalog::open` also runs cleanup. Cleanup takes an exclusive
`.import.lock` and skips its pass while an import holds the lock, including imports
in other processes. Readers hold a shared `.snapshots.lock` while opening files.
Removal and cleanup take it exclusively. On Unix, open sessions can still read
files after unlink. Windows can keep the files of an open snapshot on disk until
the session closes and cleanup runs again. Power-loss recovery and network
filesystem locking are untested.

See the [snapshot decision](decisions/0002-sqlite-snapshots.md).

## Store files through a host adapter

Implement `FileStore` over the SQLite VFS with `path`, `exists`, `remove`, and `list`.
Wrap it with `HostStore::new`. Share clones of that store between
`Catalog::open_store`, `Engine::open_store`, `HostCatalog::open_store`, and
`HostEngine::open_store`.

Pass a `Read + Seek` ZIP source to `Catalog::import_reader` or
`HostCatalog::import(source, &request, &job, observe)`. The progress observer
runs on the import thread. Native imports parse and compress term banks on up to three
more threads and read up to 16 MiB of JSON ahead. WebAssembly imports use one thread;
the npm package adds [import workers](../packages/tachibana/README.md#import-workers).
Set `ImportRequest::replace` to the installed dictionary ID to publish a new version.
The host adapter writes directly to the UUID path, uses a catalog without WAL, and
exposes the snapshot after commit. Cleanup defers file removal until the last session
releases its snapshot. In-progress imports pin their snapshots.

Run the [browser adapter](platforms.md) in a dedicated worker. On single-threaded
`wasm32-unknown-unknown`, `FileStore` can hold JavaScript objects. Native and
WebAssembly with atomics require `Send + Sync`.

## Read a ZIP directly

`YomitanArchive::open` loads a ZIP into memory. See the [lookup example](../examples/lookup.rs).
For persistent lookup, import the ZIP and open the installation with `Engine`.
Check the dictionary source for license and attribution terms.
