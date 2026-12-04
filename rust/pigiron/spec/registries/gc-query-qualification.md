---
id: gc-query-qualification
kind: registry
target: rust
depends: [gc-store-queries, weak-incidence-projection]
affects: [GCQUERY-ACCESS-1, GCQUERY-BOUND-1, GCQUERY-CONTINUE-1, GCQUERY-SQLITE-1]
---

# Native GC query measurements

These fixtures exercise the first indexed paths in the
[GC storage contract](../nodes/gc-store-queries.md).
Each table entry reports SQLite virtual-machine instructions for **one lookup**.
The tests measure the executed statements on the connection performing the query.

| Query | 1,024 unrelated rows or pairs | 1,000,000 unrelated rows or pairs |
| --- | ---: | ---: |
| Committed source, late WeakMap membership and its exact value | 80 | 80 |
| Committed source, terminal miss | 17 | 17 |
| Same late membership key selected by OFFSET, control | 3,089 | 3,000,017 |
| Private incidence index, first matching guard | 14 | 14 |
| Private incidence index, next match after a registration-independent incidence ordinal | 17 | 17 |
| Private incidence index, terminal miss | 12 | 12 |
| Same reverse match found by scanning in owner order, control | 4,110 | 4,000,014 |

The [source fixture](../../tests/weak_incidence_sqlite_seek_workload.rs) opens the committed
layout-4 database in a fresh process for each lookup.
The late hit returns nine payload bytes in two logical operations charged at 74 bytes.
The miss costs one operation and 16 bytes. Both report zero full-scan steps, sorts and
automatic-index rows. Building the fixture, opening the connection and authenticating
the pin take place outside the measured lookup.

The instrumented bundled SQLite build counted the following pager acquisitions on the
same production lookup. Each child opened a fresh connection and established its pin
before measurement. An independent parent used `dbstat` to identify each B-tree page
and its tree's height.

| Unrelated WeakMap pairs | Membership/value tree heights | Late hit, membership/value acquisitions | Terminal miss, membership/value acquisitions |
| ---: | --- | --- | --- |
| 1,024 | 2 / 2 | 2 / 2 | 2 / 0 |
| 1,000,000 | 3 / 3 | 3 / 3 | 3 / 0 |

The extra tree level cost one acquisition per searched tree.
The probe counts cache-served acquisitions and checks that every acquired page during
this lookup belongs to one of the two selected trees. These figures exclude pin creation
and describe SQLite pager work. Device I/O depends on the filesystem cache.

The [reverse lookup fixture](../../src/sqlite/weak_incidence_index/tests.rs) uses
file-backed private scratch and the compound primary key `(guard, ordinal)`.
It verifies lookup through either the owner or the weak key and single membership when
the two guards coincide. The fixture supplies a test seal. Reverse-index pager work
and completeness of a production index still need qualification.

The [backend tests](../../tests/gc_query_backends.rs) issue the same ordered source
queries through the Rust interface on both memory and SQLite.
SQLite also supports a group-scoped view at a quiescent delivery boundary.
It sees earlier staged entries and deletions while an independent connection sees the
committed checkpoint. Rolling back a later delivery preserves the earlier staged set.
After masking 64 and 4,096 additional committed entries, the late-survivor and terminal
queries each use identical SQLite instruction counts at both scales.

```sh
cargo test --locked -p pigiron --features gc-queries --test gc_query_backends
cargo test --locked -p pigiron --features native-sqlite,conformance-cli \
  --test gc_query_backends --test weak_incidence_sqlite_seek_workload
cargo test --locked -p pigiron --features native-sqlite,gc-queries \
  --lib weak_incidence_index -- --nocapture
python3 rust/pigiron/tests/support/sqlite-page-probe.py --gc-weak-seek
```

Complete backend qualification still requires the root inventory, strong edges,
finalization and safe-removal queries, and production certification of reverse indexes.
It also requires the cold page or key visit and maintenance cost evidence specified by
GCQUERY-SQLITE-1.

## Layout 5 registration token trial

The [SQLite fixture](../../src/sqlite/finalization/tests.rs) exercises the exact
owner/token range with 1,024 and 1,000,000 unrelated cell and index pairs.
Half share the selected owner and half share the selected token.
The first and resumed seeks both use the layout-5 cell table's composite primary key.
Each seek returns at most one bounded key and marker.
The delivery savepoint places staged inserts and deletes in the same seek tree.
Rolling it back restores the deleted rows and the selected held value's overflow chain.

| Measured operation | VM steps at 1,024 | VM steps at 1,000,000 |
| --- | ---: | ---: |
| Stage two registration triples and allocator edit | 341 | 341 |
| Empty token range | 19 | 19 |
| Two matches, companion validation, deletes, terminal seek and masked-range recheck | 444 | 444 |
| Same owner/token filter using only the indexed space, control | 12,327 | 12,000,039 |

The two-delete run visits 16 returned records and accounts for 336 bytes at the
store boundary, including point keys and selected identity checks.
The empty range returns no record bytes.
SQL checks the exact key and marker lengths before returning either BLOB and bounds
the cell frame before returning it.
The held companion query returns its length only.
The maximal selected held value occupies 32 overflow pages, all reclaimable during
the two-delete run.

The [page probe](../../src/sqlite/finalization/tests/pages.rs) measures each phase on a
fresh process and database connection against a separate, out-of-band page census.
It uses two maximal unrelated held values and one maximal selected held value.
The following counts are pager acquisitions, including repeated acquisitions of a
single page, cache hits and SQLite's direct overflow reads.

| Cold phase | Cell index / table at 1,024 | Cell index / table at 1,000,000 | Held index / table at 1,024 | Held index / table at 1,000,000 | Overflow acquisitions at both sizes |
| --- | ---: | ---: | ---: | ---: | --- |
| Two hits and terminal token seek | 6 / 4 | 12 / 6 | 0 / 0 | 0 / 0 | 0 |
| Empty token range | 2 / 0 | 4 / 0 | 0 / 0 | 0 / 0 | 0 |
| Exact held-length probe | 0 / 0 | 0 / 0 | 2 / 2 | 3 / 3 | 0 |
| Delete one cell and both companions | 4 / 7 | 8 / 9 | 2 / 2 | 3 / 3 | 62 selected held |
| Seek with oversized selected marker | 2 / 2 | 4 / 3 | 0 / 0 | 0 / 0 | 0 |
| Seek with injected oversized key | 2 / 2 | 4 / 3 | 0 / 0 | 0 / 0 | 128 malformed cell index and table |

The held-length and deletion statements materialize zero VDBE column bytes.
The separate composite indexes keep held BLOBs out of key comparisons.
The earlier WITHOUT ROWID experiment measured 32 selected and 32 unrelated held
overflow acquisitions for the length probe, and 95 selected and 32 unrelated held
overflow acquisitions for deletion at both sizes.
It used the same three large held values with a smaller held table.
That layout also acquired malformed marker overflow pages 64 times during the seek.
The checked rowid layout eliminates those marker acquisitions and unrelated held
payload acquisitions.
The table CHECKs reject keys over 148 bytes in the cell table and over 17 bytes in the
held table during normal writes.
The corruption fixture temporarily ignores CHECK constraints on a separate connection
to inject the oversized key, then re-enables constraints before opening the reader.
An oversized stored key can still overflow the primary-key index and require SQLite
overflow work to encounter it.
The seek transfers no bytes of the oversized key or marker to the runtime and returns
corruption.
The phase counts begin after opening the writer and end before rollback or close.
These fixtures qualify development storage access for the measured records and phases.

```sh
cargo test --locked -p pigiron --features native-sqlite --lib sqlite::finalization
python3 rust/pigiron/tests/support/sqlite-page-probe.py --finalization-token
```

### Layout 5 guest delivery and publication

The [native Script workload](../../tests/finalization_registry_workload.rs) provisions two
registries and their weak endpoints through ordinary guest Script.
Script creates the first selected cell with a 131,073-byte encoded held string.
Bulk SQL adds unrelated canonical cell, held and index triples under those owners and
advances the issued ordinal.
Half the unrelated cells share the selected owner and have a different token.
The other half share the selected token and have a different owner.
Each row has a unique vat-wide ordinal and an issued target and token.

Each operation starts in a reopened store and publishes a fresh checkpoint.
The delivery sample begins after the writer opens and includes Code and grant reads;
the commit sample includes dirty-record revalidation and head publication.
Seeding, reopening and opening the writer are outside the samples.
The counts below are identical for the fixtures with 1,024 and 1,000,000 unrelated cells.
Both phases report zero SQLite full-scan steps at both sizes.
Fuel is charged during Script delivery.

| Operation | Fuel | Phase | Records read | Bytes read | Records written | Bytes written | SQLite VM steps |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: |
| Register another matching cell | 23 | Delivery | 27 | 897 | 4 | 113 | 770 |
| Register another matching cell | | Commit | 10 | 215 | 2 | 23 | 286 |
| Unregister absent token | 16 | Delivery | 17 | 636 | 0 | 0 | 344 |
| Unregister absent token | | Commit | 1 | 11 | 2 | 15 | 118 |
| Unregister two matching cells | 28 | Delivery | 33 | 969 | 6 | 122 | 750 |
| Unregister two matching cells | | Commit | 7 | 299 | 2 | 24 | 298 |

These are store-boundary record and byte observations and SQLite statement steps.
The pager acquisitions above measure physical access separately.

```sh
cargo test --locked -p pigiron --features native-sqlite,conformance-cli \
  --test finalization_registry_workload -- --nocapture
```

### Private finalization indexes

The [target fixture](../../src/store/finalization_projection/sqlite.rs) bulk-loads unrelated
locators into a file-backed temporary database and installs two matching addresses through
the projection's normal cursor transaction.
The [eligibility fixture](../../src/sqlite/finalization_eligibility/tests.rs) supplies ordered
locators and removes 1,023 intervening cells of the selected owner before querying.
The late owner and the resumed owner have different keys.
Each indexed statement has zero SQLite full-scan steps and zero sorts at both sizes.

| SQLite VM instructions per statement | 1,024 unrelated rows | 1,000,000 unrelated rows |
| --- | ---: | ---: |
| Target first, resumed, terminal | 11, 14, 12 | 11, 14, 12 |
| Target comparison through a substring, control | 4,119 | 4,000,023 |
| Eligible vat first, late owner first, resumed owner, terminal | 13, 15, 17, 15 | 13, 15, 17, 15 |
| Late owner comparison through a substring, control | 5,149 | 5,000,029 |

These measurements cover locator seeks only.
Both tests compare the two sizes directly and require the scan controls to grow.
The format-68 source diagnostic still performs separate whole-image verification, including
held values, before building its by-target projection.
The eligibility fixture receives supplied rows without proving liveness.
Neither measurement includes preparation, pager acquisitions, or guest cleanup.

```sh
cargo test --locked -p pigiron --all-features --lib finalization -- --nocapture
```

### Quiescent format-68 logical inventory

The [shared inventory](../../src/store/finalization_inventory.rs) binds a cursor to one
immutable borrow of the native writer.
Each successful successor returns one logical point in namespace and unsigned key order.
The [cross-backend fixture](../../tests/finalization_inventory.rs) compares the entire
sequence for ordinary guest registrations, weak entries and a packed Set, then repeats
after publication, reopen, staged changes and an exhausted delivery.
A later borrow rejects the first borrow's cursor even if the writer is unchanged.

For a view with keys bounded by K bytes and a selected body bounded by V bytes, set
K to at least 26 to include physical Set representatives.
The shared advancing grant covers 16 operations and `511 + 19K + V` logical bytes.
One operation and byte authenticate the cursor.
At most eight ordered seeks each use 17 framing bytes and two keys.
Five exact pack probes each use nine framing bytes, a 26-byte key and 36 bytes of pack data.
A gap probe uses ten framing bytes and two keys.
The selected exact read reserves nine framing bytes, one key and the body.
A returned inline mask fits that allowance.
The fixture derives K and V from the materialized memory image and repeats both walks with
that grant.
This grant assumes those width bounds hold.
It does not certify the input or discharge typed role validation.

The [SQLite fixture](../../src/sqlite/finalization_inventory/tests.rs) checks a 65,536-byte
held record in an otherwise empty image.
After cursor authentication, seven metadata probes cost 136 bytes.
One additional probe costs 26 bytes of framing and key plus the selected body.
One fewer byte or operation defers before fetching the body.
The [memory fixture](../../src/store/memory/finalization_inventory.rs) masks 4,095
adjacent committed keys in interleaved edits and verifies that one indexed interval
covers them while staged inserts and replacements inside the interval remain visible.
Source acquisition, catalog checks and edit-time maintenance are outside the successor
grant.
This diagnostic performs no clearing or callback selection.
