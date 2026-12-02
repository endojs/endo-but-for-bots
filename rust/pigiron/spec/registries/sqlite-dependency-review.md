# Native SQLite dependency review

The optional native adapter uses crates.io `rusqlite` 0.31.0 with `bundled` and
`backup`. The resulting stack uses `libsqlite3-sys` 0.28.0 with its shipped generated
bindings and C amalgamation, SQLite 3.45.0, source ID
`2024-01-15 17:01:13 1066602b2b1976fe58b5150777cced894af17c803e068f5918390d6915b46e1d`.
The `bundled` feature selects `modern_sqlite` in rusqlite and `bundled_bindings` and
`bundled` in libsqlite3-sys. The build compiles and statically links the amalgamation
with `cc`. This profile assumes the default bundled build, without environment overrides that
select another library or change its compile flags. Native SQLite is absent with
`native-sqlite` disabled.

## Reviewed boundary

The review used the pinned sources from the local Cargo registry. The rusqlite connection
and statement wrappers mediate all native handle ownership. PigIron supplies no callbacks,
user-defined SQL functions, virtual tables, extension loading, raw handles, or FFI.

- `inner_connection.rs` opens the default SQLite VFS through `sqlite3_open_v2`, enables
  extended result codes, wraps the handle, and closes it when the Rust owner drops.
  The adapter disables the default busy wait and uses separate handles for reads and writes.
  Connections are private to the adapter. The Rust connection wrapper is not `Sync`.
- `statement.rs`, `row.rs` and `raw_statement.rs` mediate prepare, typed text/blob bindings,
  step, results, statement counters and finalization. Values use bind parameters.
  The adapter decodes owned bytes from rows before releasing the cursor and uses static SQL.
  `trusted_schema=OFF` limits invocation from schema objects. The embedding controls the
  database and recovery files. The adapter provides no arbitrary SQL entry point.
- The connection wrapper calls `sqlite3_get_autocommit` to distinguish an active transaction
  after an unsuccessful commit. An active writer connection is dropped before returning a
  known failure. Autocommit alone does not prove whether a failed commit published.
  Reconciliation uses a new authoritative read transaction when the original attempt has
  settled. See [SQLite autocommit](https://sqlite.org/c3ref/get_autocommit.html).
- `backup.rs` wraps `sqlite3_backup_init`, `sqlite3_backup_step` and `sqlite3_backup_finish`.
  Its borrow ties the source and destination lifetimes to the backup handle and keeps the
  destination exclusive. The adapter steps once to completion or reports contention or
  failure, and requires a new destination filename. See the
  [SQLite Backup API](https://sqlite.org/backup.html).

Required native operations are ordinary file-backed SQLite opens, pragmas, typed statements,
local WAL and sync operations, savepoints, transactions, and backup. They depend on SQLite's
default VFS and same-host filesystem locking and sync guarantees. This review covers the
called Rust wrapper paths and the native integration assumptions. It is not a review of all
SQLite C code, the compiler toolchain, or other crates' implementation.

## WAL and index evidence

SQLite 3.45.0 predates the WAL-reset fix. The failure requires two connections to checkpoint
or write the same database concurrently. The adapter disables automatic checkpointing on
writer connections and relies on SQLite's exclusive last-connection cleanup. Explicit WAL
maintenance, if provided by the embedding, must hold the same exclusive lineage ownership
used by the publisher, including across processes. Concurrent external checkpointing or
writing is outside this adapter's guarantee. See the
[SQLite WAL-reset notice](https://sqlite.org/wal.html#the_wal_reset_bug).

Version 1 uses the pair of namespace number and opaque BLOB key as the primary key of the
`WITHOUT ROWID` point table. The outbox uses a `WITHOUT ROWID` primary key on the publishing
revision and nonnegative ordinal. A point query addresses the primary B-tree directly and
does not traverse the outbox. The outbox query uses one revision range ordered by ordinal.
The head is the single fixed integer key in the metadata table. The frontier uses
canonical unsigned decimal text, and the output tag supports all unsigned 32-bit values.
Only format-1 metadata is supported.

`SqliteStore::work` measures SQLite VM and full-scan steps on record statements and
adapter-level record counts and payload bytes. It does not measure all internal B-tree
page visits, overflow pages, or WAL maintenance. These counters and query shape are
insufficient by themselves to close the cold-reopen work requirement. Independent page or
key observations, or a checked bound that includes these events, are still required.
