# Calling a closure in a million-entry Map after restart

The native M6P1 SQLite fixture published one million distinct Map values. Key 1 held a
callable from a child compartment. Key 2 held a cold sentinel object. Each remaining
key held a distinct guest object with its own numeric `marker` property.
Two fresh processes each fetched key 1 once and invoked the result.
The guest saw the counter advance from 1 to 2 and then 3 through the same captured cell.
Its isolated counter stayed at zero, the child reported home 7, and the retrieved
callable compared equal to the prior alias. The child retained its suspended async frame.

| Per cold point, including the following publication where specified | 1,024 distinct values | 1,000,000 distinct values |
| --- | ---: | ---: |
| Map key lookups / Map body rows, through close | 1 / 1 | 1 / 1 |
| Guest point operation, logical store bytes | 107 | 107 |
| Raw fuel / whole credits / dispatches | 8,114,305 / 123 / 112 | 8,114,305 / 123 / 112 |
| Slot records read during attach, first / second wake | 3,391 / 3,394 | 3,391 / 3,394 |
| Cold sentinel owner / property records fetched on attach | 1 / 0 | 1 / 0 |
| Distinct filler owners / properties fetched directly, through close | 0 / 0 | 0 / 0 |
| Whole slot pages read during publication | 2 | 2 |
| Distinct filler objects with bytes in those pages | 126 | 62 |

The [object fixture](../../fixtures/native-aot-indexed-closure-objects/run.py) builds the
population with bounded, verified, straight-line fill Scripts before publishing the seed.
The million-entry seed took 15,625 private fill deliveries. An independent read-only
[SQLite check](../../fixtures/native-aot-indexed-closure-objects/store_shape.py) scanned
the closed database after both point processes exited. It verified each key, one million
distinct stored reference IDs, and each of the 999,998 filler objects' own marker values.
The checker intersected those owners and properties with the slot records and pages
observed by each point process. The full scan belongs to inspection of the fixture.
The guest and its process performed only the measured work.

The [scalar control](../../fixtures/native-aot-indexed-closure/run.py) uses the same
callable and sentinel with numeric filler. At two entries the memory and uninterrupted
SQLite controls matched the cold pair. The scalar and object runs at both M4 scales
produced the same effects, dispatch counts and fuel receipts.

Run from the repository root.

```sh
python3 -B rust/engine/targets/native/fixtures/native-aot-indexed-closure/run.py
python3 -B rust/engine/targets/native/fixtures/native-aot-indexed-closure-objects/run.py
```

## Earlier full-page publication

The guest point loaded one selected Map row at both sizes. Publication originally assembled
old canonical slot pages to apply its dirty records. This fetched bytes belonging to
unrelated objects in those pages. The two-page regression bound comes from the two
measured wakes at both sizes. The [sparse publication result](#sparse-publication-result)
records the replacement and its zero unrelated filler body reads.
Logical store observations begin when the SQLite handle opens successfully.
The [paired pager trial](indexed-closure-pager/README.md) separately measures native SQLite
pager counters and VFS requests at both populations.

### Temporary arrays change the wake cost

The [array construction control](../../fixtures/native-aot-indexed-closure/cold_owner_ab.py)
uses the same mapped child and selected closure. Constructing the original two-entry
Map with pair arrays left a reference to the sentinel in stored array items. Setting
both entries directly removed that reference. An empty wake then avoided the sentinel
owner read. Both variants still retrieved the same closure on the following input.

At 1,024 entries a second control grouped the same filler objects into temporary
arrays of up to eight while inserting them. Both guests emitted `[2,2,0,7,1]` and
both point operations read one Map row. The extra 128 array records caused attachment
to read their 128 owners and **all 1,022 referenced filler owners**. Attachment rose
from 3,391 to 4,541 slot records before guest execution. The number of directly
fetched filler properties stayed zero. No collection had run before the checkpoint.

The existing array restore walks the stored items and checks each referenced owner's
kind against the slot arena. The million-object direct-insertion result establishes
selective Map access for that history. Bounded wake after temporary arrays survive
publication remains an open requirement.

The unused trusted root artifact occupied 133 bytes and was read on each process start.
The separately granted mapped probe also has an [eager open dependency](indexed-child.md#cold-artifact-dependency).
Exact tracing after dropping the Map edge, integrated collection and recovery, and
deferred cold code admission remain open under the combined profile.

## Sparse canonical publication review packet

The object witness now checks the `IH-WAKE-POINT-1` same-page ownership case independently
by intersecting the consumer's slot and page read bitmaps with the complete durable filler
inventory.
Both wakes must read zero filler owner and property records and zero canonical full pages.
The two fresh processes must still use one Map key lookup and one selected Map row each and
emit the frozen closure effects.
The slot check applies from successful SQLite open through close and includes publication.
Raw SQLite page, WAL and device traffic remain outside this evidence.

The strict witness failed on base `4c50e6dc0` using the 1,024-entry preparation.
Both wakes read zero filler owners or properties directly and fetched two full pages each.
Those pages held 126 unrelated filler owners or properties for each wake.
The first failing tuple was `(1024, 1, 126, 2)` for size, frontier, overlapping filler
objects and full-page reads.
The baseline read result is from the production SQLite commit path in fresh consumer
processes, with the independent inventory check after the database closes.

The implementation may update the existing canonical BLOB in place inside its matched
SQLite transaction.
Sparse admission must require exact dirty indices and complete coverage for new slots,
derive exactly the page-edge union over old projections and touched records, and preserve
ordinary full-page batch admission and full export.
The patch must bind to the expected committed head and advance canonical bytes, the
indexed slot projection, edge summaries and publication metadata atomically.

### Sparse publication result

Both sizes passed the strict object witness through the SQLite combined restart
consumer with Rust 1.91.1.
Each fresh wake used one Map key lookup and one selected Map row.
The `closureObserve` result used 8,114,305 raw units, 123 whole units and 112
dispatches at both sizes and matched the frozen effects.

| Through close | 1,024 values, first / second | 1,000,000 values, first / second |
| --- | ---: | ---: |
| Canonical full slot pages transferred | 0 / 0 | 0 / 0 |
| Filler owners or properties acquired | 0 / 0 | 0 / 0 |
| Slot records transferred | 3,424 / 3,427 | 3,424 / 3,427 |
| Old records verified during the page patch (included above) | 1 / 1 | 1 / 1 |
| Indexed slot projection rows transferred | 418 / 421 | 290 / 293 |
| Chunk extents transferred | 4 / 4 | 4 / 4 |
| Measured SQLite full-scan steps | 0 / 0 | 0 / 0 |

Sparse admission validates each dirty page's exact old edge summary from its indexed
per-slot projections.
It derives the replacement from that metadata and the new touched records.
The transaction reads only the old canonical records it replaces to verify their
projections against the matched baseline.
Fixed-size pages use incremental BLOB writes, and newly allocated pages are written
as complete canonical rows.
When a retained tail grows, SQLite may relocate or copy the canonical BLOB internally
while resizing it, without transferring that body to Rust.
A live slot arena reuses freed slots and never decreases its high-water mark.
The sparse SQLite commit rejects slot-count shrink while ordinary full-page batches
retain their existing shrink behavior.
The store schema and canonical page encoding are unchanged.
The counters cover logical column transfer after open, and do not measure the resize's
SQLite-internal copy, physical pager or WAL traffic.

The non-Array indexed-publication control grows a partial tail across a page boundary,
injects failures on either side of commit and reopens after each.
It compares every canonical slot byte with the independently persisted record table
and re-derives each page summary from the canonical bytes.
A deterministic full-page MemoryStore replay supplies the expected canonical pages
before publication and after the successful SQLite commit.
The precommit arm recovers exactly the original manifest and pages and the postcommit
arm recovers the advanced manifest, frontier and effect batch under the replacement ID.

At 1,024 values, the `4c50e6dc0` consumer seeded a store, the patch consumer
published the first wake, and the original consumer reopened and published the
second wake.
The inverse writer/reader order also passed.
Both runs used the same verified artifact packet and checked the durable effects.
The ordinary SQLite engine lifecycle and seven-way canonical export checks also passed.

```sh
python3 -B rust/engine/targets/native/fixtures/native-aot-indexed-closure-objects/run.py \
  --sizes 1024 1000000
cargo test --offline --locked -p ironhorse-store-sqlite \
  --features ironhorse-vm/consensus,publication-test-hooks --test indexed_publication
```
