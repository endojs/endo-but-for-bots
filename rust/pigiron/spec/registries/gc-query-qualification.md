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
