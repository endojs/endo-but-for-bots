---
id: weak-collections-scaling
kind: registry
target: rust
depends: [weak-native67, vat-wake]
affects: [WEAK67-LAYOUT-1, WEAK67-QUALIFY-1]
---

# Native weak collections foreground scaling

The [native workload](../../tests/weak_collection_workload.rs) compared layout 4 at
1,024 and 1,000,000 entries in each of one WeakMap and one WeakSet.
Both sizes used the same profile-67 guest code, live wrappers, object and fresh Symbol
operands, and allocation frontier.
Guest provisioning installed the selected entries.
Each selected WeakMap value was an 8,193-byte encoded String.
A trusted fixture writer extended both collections with valid, distinct ordinary
object keys and one-byte Undefined values in the WeakMap.
It placed the ordinary Heap headers, exact membership frames and map companions in
their native tables from an independent prepared-statement transaction.
Provisioning and file copies occurred outside the measured process.

Each operation ran in its own child against a copy of the seed database.
Cold starts with a new process and no intentional warm-up.
The operating system cache may still contain database pages.
Warm opens the same file, executes the target probe in a private group and rolls it
back before opening the measured group on the same store handle.
The warm reader and operating system cache can survive the rollback.
The adapter opens a separate writer connection per group.
Every measured group commits, and committed weak edits are verified after the
measured store closes.

## Results

Darwin arm64, Rust 1.91.1, unoptimized Rust test build with bundled SQLite.
Each row matched at both sizes for fuel, logical point calls and transferred bytes,
SQLite statements' VM steps, SQLite row counts and retained WAL size.
Logical counts were equal between cold and warm runs.
Cold adapter counts include opening and taking the initial snapshot.
Warm adapter counts start after the initial scan-free probe and rollback.

| Operation | Selected key | Fuel | Guest point reads | Staged weak edits | Guest bytes returned¹ | Adapter rows read cold/warm | Adapter rows written | SQLite VM steps cold/warm | WAL bytes after commit |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Map get hit | Object | 96 | 48 | 0 | 8,595 | 47 / 45 | 2 | 1,839 / 1,219 | 8,272 |
| Map get miss | Fresh Symbol | 27 | 57 | 0 | 403 | 54 / 52 | 2 | 1,982 / 1,362 | 8,272 |
| Map has hit | Object | 24 | 47 | 0 | 363 | 46 / 44 | 2 | 1,822 / 1,202 | 8,272 |
| Map first insertion | Object | 34 | 70 | 2 | 435 | 69 / 67 | 4 | 2,310 / 1,690 | 16,512 |
| Map replace hit | Object | 34 | 70 | 2 | 437 | 70 / 68 | 4 | 2,339 / 1,719 | 24,752 |
| Map delete hit | Fresh Symbol | 27 | 48 | 2 | 374 | 47 / 45 | 4 | 1,869 / 1,249 | 24,752 |
| Map delete miss | Fresh Symbol | 28 | 48 | 0 | 374 | 46 / 44 | 2 | 1,834 / 1,214 | 8,272 |
| Set has hit | Fresh Symbol | 25 | 48 | 0 | 365 | 47 / 45 | 2 | 1,839 / 1,219 | 8,272 |
| Set has miss | Object | 25 | 47 | 0 | 363 | 45 / 43 | 2 | 1,817 / 1,197 | 8,272 |
| Set duplicate add | Object | 32 | 61 | 0 | 399 | 59 / 57 | 2 | 2,055 / 1,435 | 8,272 |
| Set add miss | Fresh Symbol | 33 | 62 | 1 | 405 | 63 / 61 | 3 | 2,170 / 1,550 | 12,392 |
| Set delete hit | Object | 26 | 47 | 1 | 366 | 46 / 44 | 3 | 1,837 / 1,217 | 12,392 |
| Set delete miss | Object | 27 | 47 | 0 | 369 | 45 / 43 | 2 | 1,817 / 1,197 | 8,272 |

¹ Bytes returned from observed StoreGroup reads, including non-entry records.
This counts copied record bodies and does not instrument individual codec operations.

Every vector probed exactly one weak membership.
Map get hit alone returned the selected companion, a single 8,193-byte body.
Each fresh Symbol operation returned one five-byte metadata record.
No ordinary selected key's body was loaded.
The test caps non-entry probes and bytes by namespace and independently caps the
adapter's total returned rows and bytes, writes and WAL growth.
The two extra rows written in each vector are checkpoint bookkeeping.
All measured runs had zero data full-scan steps and a zero-length or absent WAL
before commit and after closing the last store connection.

## Physical SQLite qualification

The optional [pinned amalgamation probe](../../tests/support/sqlite-page-probe.py)
ran all 52 cold and warm cases on Darwin arm64 with Rust 1.91.1 and
`libsqlite3-sys` 0.28.0.
An external `dbstat` census assigned pager and WAL page numbers to the membership
tree, value tree, and the two selected value chains.
It matched each chain to its owning index cell using SQLite's record offset and the
fixture's index-page format.
Each selected 8,193-byte value occupied two overflow pages.
Pager counts include ordinary gets served by SQLite's page cache, direct cache
lookups, and successful direct overflow accesses.
The probe separately counted index comparisons, cursor advances, B-tree payload
requests, VDBE record processing, WAL work, and Unix VFS transfers.
Cold measurements span open, delivery, commit, and last close.
Warm-up and rollback have their own trace and are excluded from the warm foreground
totals.
Edit verification and negative controls use separate processes after last close.

| Operation | Membership visits¹ | Value-tree visits¹ | Object/Symbol overflow visits² | Membership/value comparisons¹ | WAL frames / close checkpoint pages³ |
| --- | ---: | ---: | ---: | ---: | ---: |
| Map get hit | 2 / 4 | 2 / 3 | 4 / 0 | 10+9 / 19+17 | 2 / 2 |
| Map get miss | 2 / 4 | 0 / 0 | 0 / 0 | 11+0 / 21+0 | 2 / 2 |
| Map has hit | 2 / 4 | 0 / 0 | 0 / 0 | 10+0 / 19+0 | 2 / 2 |
| Map insert miss | 4 / 8 | 2 / 3 | 2 / 0 | 20+10 / 38+18 | 4 / 4 |
| Map replace hit | 5 / 11 | 3 / 5 | 7 / 0 | 30+18 / 57+34 | 6 / 6 |
| Map delete hit | 4 / 8 | 2 / 3 | 0 / 5 | 22+10 / 42+21 | 6 / 6 |
| Map delete miss | 2 / 4 | 0 / 0 | 0 / 0 | 11+0 / 21+0 | 2 / 2 |
| Set has hit | 2 / 4 | 0 / 0 | 0 / 0 | 12+0 / 23+0 | 2 / 2 |
| Set has miss | 2 / 4 | 0 / 0 | 0 / 0 | 11+0 / 21+0 | 2 / 2 |
| Set duplicate add | 2 / 4 | 0 / 0 | 0 / 0 | 11+0 / 21+0 | 2 / 2 |
| Set add miss | 4 / 8 | 0 / 0 | 0 / 0 | 24+0 / 46+0 | 3 / 3 |
| Set delete hit | 4 / 8 | 0 / 0 | 0 / 0 | 22+0 / 42+0 | 3 / 3 |
| Set delete miss | 2 / 4 | 0 / 0 | 0 / 0 | 11+0 / 21+0 | 2 / 2 |

¹ The first number is for 1,024 entries and the second for 1,000,000.
The recorded weak-tree counts matched between cold and warm foreground runs.
² Both sizes touched the same overflow page counts.
Map insert probed an existing neighboring object's overflow record during a
SQLite index comparison even though its own guest probe missed.
Map replacement and deletion reached their old overflow chains during native
work, while their guest traces returned no previous value.
³ Every frame appeared at commit and every checkpoint page appeared at last close.
Read and no-op cases wrote only the two checkpoint bookkeeping pages.
Map insertion added one membership page and one value-tree page.
Replacement and deletion each added one membership page, one value-tree page,
one old overflow page, and one page outside the weak trees.
Set mutations added one membership page.
The largest commit wrote 24,752 WAL bytes, and the largest close read 24,576 WAL
bytes and wrote 24,576 database bytes.
Each commit issued two WAL syncs, and each close issued one WAL and one database sync.
No seed WAL frames were recovered.

The inherited [wake budget](../nodes/vat-wake.md#provisional-engineering-budget-for-the-sqlite-fixture)
permits 48 and 84 index visits at the two sizes, or 196,608 and 344,064 bytes.
Observed maxima were 8 and 16 weak-tree visits and 91,670 and 125,637 charged bytes.
The charge conservatively adds 4,096 bytes per weak-tree acquisition, examined
record bytes, attributed WAL frames, and checkpoint read/write bytes.
The selected-value allowance is separate.
A hit acquired both overflow pages twice and materialized 8,193 VDBE column bytes.
The fixed ceiling allows six acquisitions per overflow page (12 total per
foreground phase) for a worst observed seven acquisitions on replacement.
Membership phases require a point comparison and allow up to 24 acquisitions
and 128 comparisons, compared with delivery maxima of 11 and 57.
The `get` companion window similarly allows up to 24 value-tree acquisitions
compared with an observed maximum of three.

The following fixed phase limits round up maxima across both sizes, including
the tagged warm-up phase.
They cover unrelated pages and control activity that share SQLite connections
with the weak operations.
The logical trace gives the independent per-namespace bounds above.

| Phase counter | Observed maximum | Fixed ceiling |
| --- | ---: | ---: |
| Pager acquisitions, all owners | 341 | 512 |
| Index comparisons, all roots | 1,397 | 2,048 |
| Recorded bytes examined, all roots | 293,104 | 384 KiB |
| Cursor advances outside weak trees | 220 | 256 |
| Cursor advances in weak trees | 2 | 4 |
| Unix VFS requests | 61 | 128 |
| Unix VFS requested bytes and mapping extents | 234,639 | 512 KiB |
| Instrumented WAL index processing bytes | 480 | 1 KiB |
| WAL frame events, including overwrites | 6 | 8 |
| Checkpointed pages | 6 | 8 |

The independent scan control made 1,024 cursor advances at each size.
The repeated-seek control made 64 more searches on the same weak membership.
It raised cache-served membership acquisitions to 128 at 1,024 entries and
256 at 1,000,000, exceeding each visit budget with zero weak cursor advances.

## Measurement boundary and reproduction

The attribution uses the freshly checkpointed seed's page ownership.
It covers the fixture's small edits at its tested tree geometries.
Different insertion positions, page splits or page reuse require tracking
allocation-time ownership.
The probe observes logical pager and instrumented VFS work, including returned
transfer bytes and mapping extents.
It does not measure device traffic, page faults, every OS operation during
connection close, or every SQLite instruction or codec operation.
A preexisting or recovering WAL, alternate SQLite builds and platform VFSes,
and arbitrary value lengths remain outside this fixture qualification.

Run the logical workload from `rust/pigiron`.

```sh
cargo +1.91.1 test --offline --features native-sqlite,conformance-cli \
  --test weak_collection_workload -- --nocapture
```

Run the physical probe from the repository root.

```sh
RUSTUP_TOOLCHAIN=1.91.1 CARGO_NET_OFFLINE=true \
  rust/pigiron/tests/support/sqlite-page-probe.py --weak-collections
```
