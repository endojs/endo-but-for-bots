---
id: native-logical-inventory
kind: registry
target: rust
depends: [sqlite, native-inventory-bookmarks, native-reclamation-checks, array-prototype-to-string]
affects: [RECLAIM-BOUNDS-1, RECLAIM-RACE-1, RECLAIM-COMPAT-1]
---

# Bounded logical inventory of current native checkpoints

This opt-in read-only inventory admits native SQLite physical layout 3, checkpoint format
`56` and `56+consumer-invoke-1`.
It exposes authoritative logical point keys and opaque values, including Set mask slots.
The existing format 16 inventory, bookmark and projection workspace retain their contracts.
Ordinary opening, delivery, exact reads, transfer and publication need no enumeration or scan state.

## Source and result

A step takes the host's `InventorySourceId`, the expected complete `Head`,
an optional exclusive continuation, and an `InventoryBudget`.
Start with no continuation.
The host allocates distinct source identifiers for different storage lineages and replaces
the identifier when replacing the database, even if the replacement reuses a path or head.
This is the same trusted binding as the historical bookmark.
The consumer enrollment stored in the guest checkpoint is a separate concept.
Current consumer pin or lineage roots are logical points returned under the selected format.

An admitted step validates the absolute open path, source binding and layout where applicable,
compares the complete head, and checks the existing native current-tuple proof in the same read
transaction as the selected probes.
The in-memory continuation binds to the open path, source identifier, physical layout and all
four head fields.
A later call rechecks that boundary even when it only advances a range or reaches exhaustion.
One admitted transaction has one snapshot while a writer can publish a successor through WAL.
Subsequent calls under an older expected head either observe its coherent still-current view
or report stale before issuing any selected point probe.
A different source, path, layout or complete head on resumption is stale.
Keep the SQLite path and layout bound to the same physical database while using the open handle.
The external source identity prevents accidentally treating another lineage as the same source;
it supplies no cryptographic authentication or inode identity.
An initially unsupported native layout or tuple yields the existing unsupported-format outcome.
Schema admission and the normal exact-head proof still apply.
Malformed continuation framing and locally discovered physical representation violations yield
corruption. Database contention and storage errors use existing store outcomes.

The result carries both the outcome and actual `InventoryWork`, including failures.
Outcomes are:

- `Deferred` when the grant cannot cover the next quantum. Retry with the same input continuation.
- `Point` with one original `PointKey`, its full value and a new exclusive continuation.
  A point with an empty body still counts as a point.
- `Advanced` with a new continuation after crossing a range or checking a routed spill.
  This consumes storage position without emitting a logical point.
- `Exhausted` when no further storage remains after the supplied continuation.

Every successful nonterminal outcome advances.
A finite stable valid database reaches exhaustion using the sufficient grant conditions below.
Starting from the beginning and retaining every successful continuation yields every logical
point exactly once.
Resubmitting an earlier continuation may repeat its subsequent point or progress.
Exhaustion describes the suffix of the supplied continuation.
Complete coverage can only be inferred by a trusted consumer that retained an unbroken walk
from its beginning under one exact boundary.
The inventory establishes physical framing and route agreement for the visited ranges.
It makes no claim about application record meaning, references, liveness, reachability,
validity of any guest replay, or authority to remove records.
Retained output, history, SQLite metadata and validation journals remain separate interfaces.

## Exclusive physical traversal

Use ordered primary-key successor probes over these ranges in fixed order:

1. The ordinary record table in ascending namespace and then unsigned blob-key order.
2. The collection table in ascending key order.
3. The Set mask pack table in ascending representative-key order and ascending occupied slot
   number within each representative.

Each physical range begins without an exclusive lower key.
Empty keys are real keys, with a distinct encoding from the range start.
Use the native physical routing predicate and validate the returned row's namespace and route.
A range boundary crosses to the next range or ends the walk.
This order is independent of SQLite page or insertion order.
It is a logical enumeration order, with storage partition boundaries.
It does not promise a single global ordering of logical keys, particularly for a zero-prefix
representative whose slots cross depths.

Ordinary rows and collection rows outside the existing packable key domain emit their original
logical key and value byte for byte.
A malformed mask-shaped key outside that domain still follows the existing plain routing rules.
It is not parsed as a valid Set key by the inventory.

An enumerable collection row at a packable key is a potential spill.
Read its key and encoded width without materializing its body.
Seek its exact representative and validate the representative and bitmap.
Require the corresponding escaped bit and a value width other than two bytes.
An absent representative or bit is an orphan.
An inline bit paired with a collection row is contradictory.
Return corruption for either, and for a two-byte spill.
After a valid routed spill, return `Advanced` without returning its logical value.
The pack range emits that value once.

During the pack range, validate the exact physical key and canonical representative
using the reversible [packing rule](../decisions/sqlite-collection-layout.md).
Validate the fixed 36-byte body, disjoint presence bits, zero padding,
reserved slots and omission of an all-absent row.
After a previous slot, re-probe the same representative if the continuation is within it.
A continuation after its last occupied slot advances to the next representative.
A nonterminal in-pack continuation must refer to an occupied bit and have a subsequent
occupied bit in that same row. Inconsistent in-pack state is corruption.
Slot selection examines at most sixteen bits and does not seek unoccupied slots.

For the selected inline bit, decode the original logical key, probe the collection key for
absence and return the exact two inline bytes, including two zero bytes.
The existence check uses only the exact key and length and never materializes a duplicate body.
For an escaped bit, seek the exact logical spill key, reject a missing row or a two-byte body,
and return its guarded original body.
An unadmitted body defers the entire quantum.
Never read a sibling spill body or hold a collection of visited representatives.
The collection pass and pack pass jointly detect orphan spills, collisions, noncanonical
representatives and missing spills, without an auxiliary scratch index or a global expansion.
Only encountered storage is checked; resuming after skipped prefix data may skip its faults.
Full traversal does not interpret a valid packed slot's opaque value as a Set bitmap.

## Allowance

Admit all variable field widths before inspection or copying, and charge issued attempts,
including misses, retries, revisits and cache-served reads.
An absent or insufficient initial grant performs zero source work.
After a partial grant has funded a probe, a deferral reports that charge with no new position.
The caller retries the same step with larger allowances.
Snapshot admission uses the existing exact-head lengths and current RegExp proof, eight
operations for the admitted tuples.
Charge a one-operation layout marker probe of eight bytes and one operation for
source/continuation binding.
The binding charge includes its 32-byte source token, fixed layout and position fields,
and eight-byte lengths plus admitted bytes for variable path, head and position fields.
Retain the same schema instrumentation split as the exact reader: catalog steps are measured
separately from point and journal scans.

A successor seek charges one operation plus 16 bytes for key and body length framing,
the namespace and any exclusive bound bytes.
It may return only a key or key and guarded fixed-width pack.
Charge every admitted key and body inspected.
An exact pack probe or exact ordinary/spill body probe charges one operation,
its namespace and key bytes, and eight length bytes, including a miss.
A duplicate-presence probe is an exact probe without body materialization.
Reserve the returned logical key/value bytes, the binding inspected or copied, and the new
continuation bytes before emitting them. Charge bytes once when a returned key or value is
the same admitted allocation as the selected field. Separately charge derived keys, copied
fields and emitted bookmark bytes when they are newly materialized.
Use overflow-safe length arithmetic.
A SQL guard reads lengths before issuing a key or body to Rust and avoids materialization
on an insufficient byte grant, including large plain records and arbitrarily large spill bodies.
The selected record may exceed a normal working grant. Its encoded width must not be
artificially narrowed by this inventory.

At most twelve record operations suffice for one in-process step: eight head/proof,
one layout, one binding, and at most two selected storage probes.
Two probes cover a key-only successor plus one exact body or representative, or a pack
successor/exact pack plus one exact spill or duplicate-presence probe.
A single ordered successor may return fixed pack bytes in addition to its admitted key.
The required byte grant is bounded by the exact reader's documented head/proof allowance,
the fixed layout and binding widths, the source/path/head and continuation bytes inspected or
copied, two probe framings and their keys, one fixed-width pack when applicable, and the full
selected logical value and continuation.
For caller sizing, budget on the largest key and value in the snapshot and conservative
bounds for one old and new position, or retry a deferred quantum with increasing bytes.
Sources established by the runtime can contain oversized opaque values; no graph size,
row count, ordering search or proportional preflight is required to attempt a known quantum.
The byte grant may need to cover an indivisible selected body, independent of the size of
unselected bodies, including skipped spills.
Bound native point work by a fixed number of primary index traversals and admitted field
widths. Verify successor query plans and SQLite counters for no linear visits, sort or
automatic index on point tables. Record pager and transaction work separately.

## Fresh-process continuation

Provide a separate bookmark version for the current inventory.
The historical format-16 bookmark never restores into this walk, and the new bookmark never
restores into the historical walk.
The new encoding binds the trusted source identifier, exact raw path bytes, physical layout,
full expected head, phase and exclusive position.
Use explicit variants for range start, ordinary/collection after-key, pack after-row and
within-pack after-slot.
Require canonical framing, full input consumption and valid variant/phase combinations.
A within-pack key has exact representative width, and its slot fits the fixed packing domain.
Validate live representative and slot consistency when the restored cursor next probes the
pack, within that step's grant.
Copy no variable cursor field before admission by the bookmark grant.
Capture and restore must validate the same head/proof and current layout, then charge one
operation plus the complete encoded bookmark width before retention or parsing.
One bookmark operation and enough bytes for the complete blob and binding suffice in addition
to the documented admission costs.
Bookmark restoration is a trusted positional hint and does not prove any prefix coverage.
Restoring the same bytes twice repeats the same suffix. A malformed encoding, stale head,
replaced lineage, absent path, different path or incompatible layout cannot produce a cursor.
No bookmark or cursor owns an open SQLite transaction, file lock, or watcher.

## Qualification vectors

| Native fixture or fault | Expected observation |
| --- | --- |
| Reopen genuine layout-3 `56` and `56+consumer-invoke-1` with physical records, collection keys, inline zero bytes, special zero-prefix slots at several depths, sibling representatives, zero-width and non-two-byte escapes | Compare the complete keyed output to native logical transfer export or an independent logical snapshot. Every key appears once, no physical representative leaks, and exact reads return the same bytes for selected emitted points. |
| Empty user ranges, single item, empty key and coupled table/range transitions | Each advance changes position, stops at a finite exhaustion and preserves the distinct empty key. |
| Fixed working grant, growth in untouched Set/Map/heap points and unrelated oversized spill body | Each sufficient selected step has bounded seek, decode, memory and counter deltas. An unselected sibling body is never materialized. |
| Zero and one-short operation or byte grants at head, bind, successor, pack width, spill check and return | Respect both allowances, expose no partial point or consumed position on deferral, and resume from the same input. |
| Corrupt or noncanonical representative, reserved bit, conflicting bitmap, nonzero padding, missing escape, orphan escaped row, inline collision and two-byte spill | A walk from the beginning fails before declaring exhaustion, with the metered fault and no implied record meaning. |
| Restart between phases, within a representative and immediately after its last slot | Resume the same suffix in a fresh process. A trusted complete chain contains no duplicates. An arbitrarily selected valid position does not certify its omitted prefix. |
| WAL publish after admission and before the selected probe; publish between steps; wrong token, path, layout, current head fields or bookmark version | One step observes a coherent admitted view. Obsolete continuations or expected heads fail stale, malformed encodings fail corrupt, and initially unsupported layouts or tuples refuse without changing foreground behavior. |

## Implementation units

1. Introduce current-only admission, opaque progress, physical key-only successors and plain
   bounded materialization. Exercise one head/proof check per step and prove index plans.
   Enable the API for the supported tuple only with both physical pack routes implemented.
2. Reuse the packing address/inverse and framing helpers for the collection spill audit and
   occupied-slot walk. Verify independent full transfer parity and localized corruption cases.
3. Add the versioned bookmark codec and restart/fault tests after the live cursor is usable.
   Keep bookmark candidates severable from any claims about completeness or reclamation.

The first usable increment is live bounded enumeration under the same open source, with all
three ranges and no durable cursor.
Durable continuation can follow without changing its ordering or corruption rules.

### Native evidence for live enumeration

The [native inventory fixture](../../tests/current_logical_inventory.rs) compares the full
base and consumer walks with logical transfer exports and independently supplied point values.
It exercises empty keys and values, budget boundaries, changes to the head and source,
and malformed packed records and spills.
The [growth fixture](../../tests/logical_inventory_growth.rs) adds 4,096 unrelated small
records, a one-MiB ordinary value and a one-MiB Set spill.
Every step through the first Heap key has identical record, byte and SQLite statement
counters before and after the additions.
When the large ordinary value itself is selected, a 64 KiB grant defers and a larger
grant produces the complete value from the same position.
