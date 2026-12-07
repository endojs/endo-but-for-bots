---
id: native-large-collection
kind: registry
target: rust
depends: [native-collection-trial, native-collection-publication, native-combined-release-vector]
affects: [IH-MAP-TRACE-1, IH-DLV-STAGE-1, IH-DLV-ROLLBACK-1, IH-PUB-ATOMIC-1, IH-RECLAIM-EQUIVALENCE-1]
---

# Native collection on a million-entry indexed Map

Qualify a successor catalog under the distinct domain `IH-M6G-2` on fresh histories.
Use the existing exact collector, indexed publication format and explicit notification
operation. The consumer selects the catalog when compiling its program. Bind collection
geometry and recovery accounting to the catalog's identity. Keep M6G1's existing
constructor, limits, admission precedence, fuel receipts and recovery accounting.
Opening the same store under the wrong catalog must refuse before changing its head.
Historical trial builds remain the readers for their build-bound catalog identities.

Use an indexed-row ceiling of 1,000,000 for the specified workload and an allocated-slot
ceiling of 4,194,304, the next power of two above the measured 4,003,279-slot seed.
Retain the 4 MiB chunk ceiling. Keep existing checkpoint and host default limits.
Exercise an over-limit case independently of any fuel or publication limit.
Use the same charge at collection entry, on first mark and when expanding the marked Map
as in M6G1. Preserve refusal at the same guest debit on mutually admitted inputs.
Check live and dropped owners, late reachability through a WeakMap and separate cleanup.

## Host recovery allowance

The collector drains a worklist of newly marked slots. An owner can enter that list
only on its first successful mark, even if an ephemeron makes it reachable in a later
round. A clean indexed owner therefore has at most one complete ordered row traversal
in each collection attempt. Account for that traversal, its terminal query, key and
value validation and edge ordering. Charge per-attempt recovery work again on replay.
Keep a separate conservative bound for the repeatedly scanned weak and symbol tables.
The upper bound must apply before any mark or row read, including to corrupt inputs
that stop at the first unexpected extra row. Verify arithmetic at both geometry limits.
Keep guest fuel, the modeled host recovery allowance and measured physical work distinct.

For the retained slot width of 20 bytes and the existing 1 MiB small-state bound, use
the following independent upper-bound components for one attempted large collection.
The slot and row caps are `S` and `R`, and `B` and `C` are the small-state and chunk
byte caps. Use wide exact arithmetic.

| Component | Model | Work units at the stated caps |
| --- | --- | ---: |
| Nonindexed scans, including weak-key passes | `(S + 1) × (B + C + 20 × S)` | 373,834,042,572,800 |
| Ordered row lookup and key/value checks | `(R + 1) × 5 × 512` | 2,560,002,560 |
| Ordering the indexed owner's edges | `4 × E + 4 × (44 × E + 24 × 256)` | 1,303,743,336 |

For edge ordering allow `E = 2 × (R + 1) + S + B` entries, including ordinary outgoing
edges in the owner's list. The final bounded traversal orders all four bytes of each
unsigned slot ID, keeping the same ascending order as the earlier exact collector.
The ordering term models four bytes to initialize each scratch entry. Each of four
byte passes counts and scatters every entry, and initializes and prefixes 256 counters
using eight-byte counter units even on a smaller host.
The existing point-work unit of 512 covers one modeled projection or row operation.
The resulting collection component is 373,837,906,318,696 work units. The live group's
reserve also covers attachment and staging. Check the last allowance that refuses and
the first that succeeds, and compare the reserve spent on replay against a funded control.

## Acceptance through the consumer

On both native stores exercise a population newly admitted above 4,096 rows and verify
quiescence, exact and one-short fuel, private replay, publication and reopen.
Keep the single-writer and clean committed collection boundary.
On SQLite use the full combined million-entry history with default host limits.
Read one selected entry in isolation, then stage the two deliveries, exhaust and retry
the second, publish and recover its complete ordered batch after losing the reply.
Collect, publish, reopen and separately notify. Compare the strongly retained object,
weak transition, aliased bytes, captured cell, Promise reactions and receipts with an
uninterrupted run. Repeat the notification to check that no callback is duplicated.
Compare retained and reclaimed physical histories using the same catalog.

Record indexed rows and slot reads during the point separately from deliberate GC,
the charged collection work, the recovery allowance and actual checkpoint writes.
Show that an over-limit write set cannot partially publish and that the preceding
head remains usable. Successful qualification of a mostly live million-entry Map
leaves different death rates, larger write sets, retained child compartments,
verified artifact admission and browser restart as separate release requirements.

## Property lookup in a finalizer after collection

A notification may call guest code that reads a property on a live object.
For a fixed set of indexed names, owners and chain nodes, the transient host property
index should need space for the touched locations even when the store has assigned
high slot numbers.
Changing the slot numbers alone must preserve the lookup, newest duplicate precedence,
mutation invalidation, reuse after collection, guest fuel and ordered effects.
The cache is derived state and may be rebuilt after publication.

Use two disjoint placements of the same owner and named chain in a sparse reader.
Compare repeated hits, a miss, edits, node retirement and reuse with a linear walk.
Include owners and watched nodes in separate, widely spaced ranges and exercise a shared
tail so dropping one owner's cache leaves the other owner's observations correct.
Measure the storage used to identify cached owners and watched nodes.
Then run the [public maintenance histories](../../targets/native/evidence/m6/public-maintenance-allocations/README.md)
at both sizes on MemoryStore and SQLite.
Check collection, notification, publication and the later point lookup against their
existing public receipts and effects.
Record any extra storage or update cost on ordinary dense workloads.
