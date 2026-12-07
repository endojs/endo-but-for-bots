# Array owner restore and publication

This note traces M4A1 and proposes a first implementation slice for the
[end-to-end owner-selection contract](../../../../spec/registries/native-selective-arrays.md#end-to-end-owner-selection).
The [M4A1 evidence](selective-arrays.md) measured fewer cold object body reads and
still recorded reads of the canonical Array payload.

## Current eager work

| Boundary | Code and work |
| --- | --- |
| Read and decode | [`open_indexed_publication_state`](../../../../ironhorse-snapshot/src/store.rs#L2949) reads the whole framed small state. Canonical validation still decodes and re-encodes the payload. |
| Admit ordinary owners | [`partition_indexed_arrays`](../../../../ironhorse-snapshot/src/machine.rs#L2433) compares all stored headers and page counts with the decoded `ARRY` items. [`restore_headers`](../../../../../endo/ironhorse-store-sqlite/src/indexed_array.rs#L410) scans the header and reference-summary tables. [`install_indexed_arrays`](../../../../ironhorse-vm/src/interp/restore.rs#L792) validates every owner instance and installs an `ArrayData` per header. |
| Read a point | [`StorePageSource::item`](../../../../ironhorse-snapshot/src/machine.rs#L2185) compares the keyed record or absence with the retained canonical owner row. [`check_value`](../../../../../endo/ironhorse-store-sqlite/src/array_projection.rs#L106) checks selected value shape, live target kind, and chunk coordinates. |
| Publish a changed Array | [`checkpoint_to_store`](../../../../ironhorse-snapshot/src/machine.rs#L1673) selects dirty sections. [`arrays_snapshot`](../../../../ironhorse-vm/src/interp/persist.rs#L550) enumerates every owner when the Array section is extracted. [`array_projection::update`](../../../../../endo/ironhorse-store-sqlite/src/array_projection.rs#L63) compares the admitted predecessor rows with the successor rows. |

## Implemented size-accounting reduction

Mutable publication now takes its initial size accounting from the admitted frame's
section boundaries. It previously serialized every decoded section again for its byte
length. The indexed-resume regression uses a committed 1,024-item Array and counts one
Array encode for canonical validation, down from two with the previous accounting.
The canonical payload transfer and ordinary owner directory scan still occur on M4A1.
[`decode_open_state`](../../../../ironhorse-snapshot/src/store.rs#L2994)
[`attach_lazy_store`](../../../../ironhorse-snapshot/src/machine.rs#L2480)

## Implemented publication read reduction

The paired M4A1 snapshot session shares the admitted ordinary Array rows with its
point reader. It passes the predecessor rows and the ordinary rows from the
successor extraction into the verified publication write.
The SQLite writer checks the projection generation under the transaction and
uses those rows to update the projection.
The session replaces its shared baseline after a successful commit.
Bootstrap and raw-batch writes retain their canonical decode path.

The [construction scale trial](array-construction-scale.md) confirmed that dirty
publications stopped rereading 184, 26,248 and 1,026,664 bytes of predecessor
`ARRY` at 2, 1,024 and 40,256 entries, respectively.
The [sparse Array trial](selective-arrays.md) also measured zero publication
`ARRY` read bytes across nine deliveries, including edit, truncation and growth.
M4A1 still extracts and serializes the complete successor Array section when
it is dirty, and the projection updater walks the predecessor and successor lists.
The session retains one decoded canonical ordinary Array inventory between commits.
That inventory can duplicate items in materialized VM owners.
During a dirty publication, the decoded predecessor, decoded successor and encoded
successor can coexist with the VM's live Array storage.
The transfer counters do not measure these live allocations or the cost of walking them.
Attachment still transfers the canonical section and visits every ordinary owner.

The SQLite library test for a mixed history bootstraps an ordinary Array and a branded
Arguments object, reopens the M4A1 store, edits both and publishes.
It checks both committed canonical rows and the ordinary-only projection at each head.
The setup uses the bytecode interpreter because the combined AOT driver rejects
the Arguments instruction.

## First VM implementation slice

Introduce a VM owner lookup that can resolve and cache a selected ordinary Array header.
Exercise it first with the already admitted M4A1 rows as a test source and retain the
existing store format and its admission checks for that slice.
Keep branded Arguments eager so mapped cells still use the bulk restore path.
Keep guest reads and cache fills separate from mutation tracking.
Pass guest lookups and restore checks through the same owner view, including Array
identity, length, index access, enumeration, and write paths.
Keep an explicit distinction between an absent owner, an empty owner, and a failed read.
The existing Array constructor creates an ordinary instance and inserts a side row.
The presence of the side row remains significant even when the instance's prototype changes.
[`Interp::arrays`](../../../../ironhorse-vm/src/interp/state.rs#L1749)
[`array_from_slots`](../../../../ironhorse-vm/src/interp/property/object.rs#L597)

Keep the Array prototype's boot row and its persisted override in the same owner view.
The canonical writer omits the empty boot row.
The indexed restore now lets a persisted override replace that implicit boot row.
The regression checks the default length and a sparse persisted override, including
Array identity, a hole, the stored item, and lookup through the prototype.
An Array row explicitly restored with the eager bulk tables still collides with an
indexed row for the same owner.
Cover the Promise result length gate, iterator helper holders and the
`Array.fromAsync` target flag before removing eager header registration.
These consumers need point membership or length during restore.
[`arrays_snapshot`](../../../../ironhorse-vm/src/interp/persist.rs#L550)
[Promise result gate](../../../../ironhorse-snapshot/src/snapshot_roster.rs#L2447)
[VM Promise restore](../../../../ironhorse-vm/src/interp/persist.rs#L3317)
[Iterator restore](../../../../ironhorse-vm/src/interp/persist.rs#L4263)
[`Array.fromAsync` validation](../../../../ironhorse-vm/src/interp/persist.rs#L3890)

## Prerequisites for a selective store profile

- Give the selected owner and item a checked durable source tied to the record lease and
  head. The M4A1 generation check alone cannot distinguish a missing committed item from
  a legitimate hole. Preserve the deletion witness when the canonical payload leaves the
  wake path. [`array_projection`](../../../../../endo/ironhorse-store-sqlite/src/array_projection.rs)
- Represent the charge of unvisited owners in the VM's side-storage ledger.
  The current charge is a sum of capacity-class charges calculated per owner.
  Account for edits and retirement exactly once, including after a cache fill.
  If using page-based collection, preserve the existing counted page-root invariant.
  The mutable Map profile currently returns a conservative all-pages result from that
  function. Full collection still needs exact edges from marked owners and visits
  surviving item values for chunk remapping.
  [Side-storage ledger](../../../../ironhorse-vm/src/interp/side_ledger.rs)
  [Page roots](../../../../ironhorse-vm/src/interp/gc.rs#L697)
  [Full owner tracing and sweep](../../../../ironhorse-vm/src/interp/gc_tables.rs)
  [Chunk remap](../../../../ironhorse-vm/src/bulk.rs#L552)
- Send touched owner changes and retirements through checkpoint admission and commit
  them atomically with the head, frontier and outbox.
  Prepare any fallible VM-side source reads before taking the writer borrow, or perform
  keyed reads within the writer transaction. The current snapshot adapter retains
  decoded canonical baseline rows to avoid reborrowing the writer.
  Keep complete ordered Array reconstruction on explicit canonical export and conversion
  paths. [`IndexedArraySource`](../../../../ironhorse-vm/src/indexed_array.rs)
  [Store export](../../../../ironhorse-snapshot/src/store.rs)

## Frozen Array registration control

The bounded registration control changes unrelated ordinary owner count from 8 to
257 at fixed selected item count of 1, then changes selected item count from 1 to
257 at fixed unrelated owner count of 8.
A chain of ordinary named properties retains the unrelated owners without making
them inputs to the existing eager indexed-property bulk restore.
Cold attachment must preserve the exact multiset of slot-body locators, canonical
Array inventory, Array identities, and side-storage ledger.
The guest edit also changes a branded Arguments item and reopens the result.
The 257-owner history requires at least 240 fewer slot-body statements than returned
slot bodies, with no full-scan steps.
The statement counter measures actual SQLite executions separately from row counts
and logical transferred bytes.

The strict control failed on base `541abc303` with 1,300 statements for 1,300 exact slot
bodies when 257 unrelated ordinary Arrays were live.
Those statements executed 10,400 SQLite virtual-machine steps and returned 26,000
slot-body bytes.
Both 8-owner histories executed 1,051 statements for 1,051 records and 8,408
steps, returning 21,020 slot-body bytes.
Multiplying the selected item count alone did not change the addressed slot bodies.
All measured attaches read zero full slot pages and zero Array item rows from the
SQLite projection.
The baseline still performs canonical Array section admission and verifies all owner
headers and reference summaries.

### Bounded exact owner admission

The M4A1 restore registers ordinary Arrays in groups of at most 64.
The VM checks owner liveness and reads only missing owner slots from its committed
backing.
SQLite uses a compound statement of independent primary-key seeks and verifies each
returned locator against the requested set.
The VM uses the same slot decoder, reference bounds checks, and instance-shape check
as the point path.
Branded Arguments still use the eager bulk restore.
M4A1 still admits the canonical Array section and scans the Array directory.

| Unrelated owners / selected items | Exact slot rows | Slot statements, before / after | SQLite VM steps, before / after | Body bytes | Added locator bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| 8 / 1 | 1,051 | 1,051 / 1,043 | 8,408 / 8,394 | 21,020 | 36 |
| 8 / 257 | 1,051 | 1,051 / 1,043 | 8,408 / 8,394 | 21,020 | 36 |
| 257 / 1 | 1,300 | 1,300 / 1,047 | 10,400 / 9,904 | 26,000 | 1,032 |

The three histories issued one, one, and five batched statements for 9, 9, and 258
owner records respectively.
The slot locator multiset matched the frozen baseline exactly at each size.
The batched seeks recorded zero SQLite full-scan steps and transferred zero canonical
slot pages or projected Array item rows.
The published guest edits and resource charges match the frozen control.
Deleting a cold owner record, replacing its payload with an unsupported tag, and
replacing its kind with a non-instance each refused attachment inside the existing
validation boundary.
Those separate copies preserved the publication head, frontier, and outbox.

The results measure fewer SQL statements and SQLite instructions.
Sublinear owner work remains open.
The new locator column adds four logical bytes per returned batch row and the
existing owner validations, VM registration, and side-storage totals still visit
every ordinary owner.
End-to-end owner selection needs a committed, head-bound witness that checks the
presence and value of a selected owner header and item independently of the decoded
canonical Array section.
That witness must expose the charge and page-reference summary of untouched owners
without registering them, and must follow selected owners through edits and retirement.
Successor publication must update the touched proof and charge without extracting
and encoding the complete ordinary Array section.
The batched slot reader can then serve the bounded set of owners required by retained
roots and dependent records at attach time.
