# Ordinary Array references on a cold SQLite wake

M4A1 adds an index on Array owner and item index.
SQLite updates this index in the transaction that publishes the heap, input frontier and outbox.
The native reader uses it to fetch the value of a selected own index.
The interpreter handles holes, prototype lookup and object identity.
[Contract](../../../../spec/registries/native-selective-arrays.md)

## An unrelated object per Map entry

The two readers ran the same guest programs against separate fresh SQLite stores.
The setup made a 1,024-entry closure-valued Map using temporary Arrays.
Its checkpoint contained 132 Array owners with item references to 1,022 filler objects.
One input selected and invoked the closure.
The table records the measurements before sparse slot publication.
The [later sparse run](array-construction-scale.md) recorded zero overlapping filler
objects through publication and close.

| Observation | M6P1 | M4A1 |
| --- | ---: | ---: |
| Exact slot records read during attachment | 4,541 | 3,518 |
| Distinct filler object records read through release | 1,022 | 0 |
| Distinct filler property records read through release | 0 | 0 |
| Filler objects whose owner or property overlapped a transferred slot page | 59 | 59 |
| Selected Map rows read by the point operation | 1 | 1 |
| Raw fuel / guest dispatches | 8,114,305 / 112 | 8,114,305 / 112 |

Both readers emitted `[2, 2, 0, 7, 1]`.
The [comparison](../../fixtures/native-aot-indexed-closure/cold_owner_ab.py) includes a
sequential-fill control and keeps exact-record reads separate from overlapping pages.
The million-entry result in the [prior trial](../m5/indexed-closure.md) used sequential
fill and the older reader.

## Sparse Array through publication and restart

The [guest fixture](../../fixtures/native-selective-arrays/run.py) compares nine deliveries
in a continuing process and with a fresh process at every committed input position.
The resident, M6P1 and M4A1 paths agreed on ordered outputs, raw and whole fuel, remaining
fuel and dispatch counts.
The fixture checks two references to the same object, a hole, an inherited value, an edit
through an alias, truncation and growth.
Index 6 holds the only guest reference to another object.

M6P1 read that object's record on first attachment.
M4A1 deferred the read through the first observation and publication, until a later
delivery explicitly accessed index 6.
Initial attachment transferred 88 canonical Array bytes on both indexed paths and read
3,195 exact slot records on M6P1 or 3,193 on M4A1.
Both paths transferred 364 canonical Array bytes at the next fresh attachment.
The [baseline](../../fixtures/native-selective-arrays/baseline.json) records each frontier.

The SQLite row counters distinguish attaching a directory, reading selected items, and
visiting an owner during a change.
The first attachment returned one header and one reference-page summary.
It decoded zero projected items and separately transferred 88 canonical Array bytes.
The first guest observation issued ten scalar queries, returning ten header lengths and
four item records across repeated selected accesses. SQLite reported 200 VM steps and
zero full-scan steps for those queries.
The explicit index 6 input issued two queries, returned two projected item records, and
read the cold object's own property.
Truncation visited its selected owner.
The subsequent publication used two aggregate queries, each processing the same three
removed items.
The paired M4A1 writer transferred zero canonical Array bytes in all nine restarted
publications, including the edit and the truncation.
The [scale control](array-construction-scale.md) measures the predecessor section
transfer saved as the unrelated Array population increases.

Three separate stores exercised a missing indexed item, an unsupported stored value tag
and a reference outside the live heap, each at index 6.
The unrelated delivery committed in all three stores.
First use of index 6 failed before publication and preserved all committed tables.
The [publication control](../../fixtures/native-selective-arrays/publication.py) checks
reader pairing, a stale index generation, and a failure injected after the new item
became visible inside the transaction.
After rollback all committed rows matched their prior contents.
Retry produced the same receipt and ordered outputs as the reference history.

## Costs that remain

The reader still transfers and decodes the complete canonical `ARRY` section and visits
all ordinary Array headers and their reference-page summaries on attachment.
Mutation can materialize the selected owner.
Updating a changed canonical section compares the old and new item lists before writing
changed rows.
Arguments objects use their existing restore path.
The SQLite point-query control covers 50,000 unrelated owners, but that result measures
the keyed query alone.
End-to-end wake bounds still need a reader independent of the full Array inventory,
measurement of pager and device reads, and integrated collection on the child history.
The [restore design and size-accounting test](array-owner-restore.md) identify the current
work and the consistency requirements for keyed owner lookup.
