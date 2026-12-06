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
