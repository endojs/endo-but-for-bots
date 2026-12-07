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

## Remaining reads

The guest point loaded one selected Map row at both sizes. Publication still assembled
old canonical slot pages to apply its dirty records. This fetched bytes belonging to
unrelated objects in those pages. The two-page regression bound comes from the two
measured wakes at both sizes. The release target still calls for zero unrelated body
fetches. Logical store observations begin when the SQLite handle opens successfully.
Physical pager traffic, WAL operations and device reads need separate measurement.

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
