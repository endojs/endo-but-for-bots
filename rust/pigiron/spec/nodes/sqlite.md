---
id: sqlite
kind: behaviour
depends: [store]
---

# SQLite adapter

## Contract

A SQLite database holds one engine lineage using separate logical records for checkpoint metadata,
roots, mutable heap objects, immutable code artifacts, and execution state.
The database also holds committed outbound batches and consumer metadata.
Each logical record has a stable, indexed key and an encoding covered by the format version.
The native adapter may use a reviewed in-process SQLite binding within the
[dependency safety boundary](../decisions/dependency-safety.md).
The browser WebAssembly core uses the logical store contract without a native SQLite dependency.

```ts
export interface SqliteStoreLocation {
  readonly databasePath: string;
}

export type SqliteStoreOpenError =
  | 'contention'
  | 'unsupported-format'
  | 'corrupt'
  | 'storage-error';
```

## Requirements

- **SQLITE-LAYOUT-1** — Keep dedicated version and head metadata, keyed roots, keyed heap records,
  keyed code and execution records, the input frontier, and outbound records keyed by stable ID.
  Specify each key's scope and encoding, preserving the full range of supported identities.
  Use indexed point lookups and write sets proportional to the changes staged for a checkpoint.
  Detect a malformed or unsupported PigIron database distinctly from a new database.
  Validate the physical layout independently from the logical checkpoint format.
  Open a historical layout in place without scanning or migrating records.
  Isolate new collection point records in their own covering B-tree so that unrelated point
  lookups do not navigate pages populated by collection entries.
- **SQLITE-TRANSACTIONS-1** — Check the snapshot head and retrieve each requested record within one
  SQLite read transaction.
  Report a stale revision explicitly when the read transaction observes a newer checkpoint.
  Compare the expected head and publish the staged records, input frontier, ordered
  outbound batch and consumer metadata as one SQLite transaction.
  An implementation may stream dirty rows into that uncommitted transaction or prepare
  private versions and install the complete checkpoint with an atomic head update.
  Private writes and their references remain unreachable through the committed head.
  Streaming during a delivery must permit rollback to that delivery's entry state without
  removing any retained earlier deliveries from the group.
  Ensure error paths release transactions and distinguish stale revisions, lock contention
  and invalid data.
- **SQLITE-DURABILITY-1** — Configure SQLite for the documented crash-recovery guarantee and fail
  initialization when WAL mode with `synchronous=FULL` cannot be established.
  Establish the required synchronous setting on each connection that can publish.
  Successful acknowledgement follows the durable SQLite transaction commit.
  WAL maintenance may transfer committed pages to the database file later.
  Require same-host access on a local filesystem providing SQLite's locking and sync guarantees.
  For reopen, keep the WAL with its database.
  Create a consistent backup using SQLite's backup facilities.
  [SQLite WAL](https://sqlite.org/wal.html),
  [SQLite synchronous modes](https://sqlite.org/pragma.html#pragma_synchronous),
  [SQLite Backup API](https://sqlite.org/backup.html)
- **SQLITE-ERRORS-1** — Report contention, unsupported format, malformed data, and I/O or database
  failure using store-level outcomes.
  Surface lock contention without hidden retries and preserve relevant SQLite diagnostics for hosts.
  Treat outcomes with an uncertain commit result according to the store reconciliation contract.
  Once the original attempt cannot publish, reconciliation uses a fresh read transaction to
  inspect the authoritative head and marker.
  Report a known publication failure only when the adapter can establish that the attempted
  transaction did not publish.
- **SQLITE-POINT-LOOKUP-1** — Store independently indexed collection sub-records.
  A cold point lookup seeks the committed entry index without scanning entries, decoding a
  map-sized blob, or reconstructing an index or application cache.
  Measure work from open through commit, including root and pin reads and outbound publication.
  Instrument SQLite row visits and execution steps, index keys or pages visited, and bytes
  transferred and decoded at the record boundary.
  A point lookup reads a bounded number of entry and object records and payload bytes for
  fixed-size inputs and results.
  Native index traversal and index maintenance may scale with index depth.
  A single SQL statement or one returned row is insufficient evidence of bounded work.

- **SQLITE-GC-QUERIES-1** — Meet [STORE-GC-QUERIES-1](store.md#requirements) with
  bounded native seeks in each admitted GC-enabled layout. Qualify the production query
  shapes, their logical and native costs, and their transactional visibility through
  the [SQLite GC qualification](gc-store-queries.md#sqlite-qualification).

## Vectors

- **SQLITE-LAYOUT-1** — Store distinct identities and code keys across close and reopen, including
  boundary values of the chosen encoding.
  Only requested or changed identities and required bookkeeping are accessed for a small read and
  write set within a large database.
  An empty database initializes, while intentionally damaged metadata produces a corruption error.
  Exercise reads, writes, rollback and backup on the historical shared layout and both
  generations of the split layout. Verify the physical location of each Set record family.
  Reject unknown markers and schema objects from incompatible layouts.
- **SQLITE-TRANSACTIONS-1** — Use two connections and interleave snapshot reads with a publication by the exclusive writer.
  An in-progress read can return the old revision, and a read begun after publication
  returns stale for that revision.
  Stage rows for a quiescent delivery, then stage more rows in a later delivery that exhausts
  fuel. A separate reader never observes the private rows. The earlier delivery remains
  eligible for publication and the failed delivery contributes no rows or output.
  Inject a transaction failure during publication and verify that the write transaction
  releases and leaves the old checkpoint complete. Repeat with successful publication and
  observe the new frontier, outbound batch and consumer marker together.
- **SQLITE-DURABILITY-1** — Terminate a subprocess before and after publication and reopen the same
  database with its recovery files.
  A crash before publication recovers the previous checkpoint.
  A crash after durable publication recovers the new checkpoint and original ordered output
  IDs, even when acknowledgement was lost.
- **SQLITE-ERRORS-1** — Induce write lock contention, an unsupported version, a malformed record,
  and a storage failure.
  Verify the caller can distinguish each outcome and receives the diagnostic cause.
  Exercise reconciliation if a simulated adapter failure loses the publication result.
- **SQLITE-POINT-LOOKUP-1** — Seed small and million-entry stores, close the writers cleanly,
  and start each measurement in a fresh process with empty application caches.
  Run the same pinned-map hit and outbound publication, then repeat with a one-entry update.
  Capture loop visits and VM steps from SQLite statement counters or equivalent native
  instrumentation, index page or key accesses, and record payload bytes read and written.
  The million-entry run visits only the seek path and selected records, decodes no unrelated
  objects, and performs no entry scan, automatic index rebuild, or bulk validation.
  Entry and object record counts and payload bytes stay bounded independent of entry count,
  with native index work allowed to grow with tree depth.
  [SQLite scan status](https://www.sqlite.org/c3ref/stmt_scanstatus.html),
  [SQLite statement counters](https://www.sqlite.org/c3ref/c_stmtstatus_counter.html)

- **SQLITE-GC-QUERIES-1** — Run the [SQLite GC scale and negative-control vectors](gc-store-queries.md#sqlite-qualification)
  using the production adapter. Verify bounded query work and complete transactional
  recovery including overlays and any authoritative indexes.

## Decisions

- [Commit boundary](../decisions/commit-boundary.md)
- [SQLite collection B-tree isolation](../decisions/sqlite-collection-layout.md)

## Open questions

- Which SQLite binding, VFS, and failure-injection evidence qualify the first native adapter?
  Treat unproven publication outcomes as indeterminate.
