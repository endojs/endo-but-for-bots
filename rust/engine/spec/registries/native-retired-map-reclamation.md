---
id: native-retired-map-reclamation
kind: registry
target: rust
depends: [native-physical-reclamation]
affects: [IH-RECLAIM-SLICE-1, IH-RECLAIM-EQUIVALENCE-1, IH-RECLAIM-ATOMIC-1, IH-MAP-TRACE-1, IH-MAP-PUBLISH-1, IH-MAP-FORMAT-1, IH-WAKE-ACCOUNTING-1]
---

# Bounded physical reclamation of retired Map rows

Admit a fresh, distinguishable SQLite storage format M6P1 using the
[M6G1 guest profile](native-collection-trial.md).
The ordinary opener and the existing collection format keep their respective identities.
The M6A1 allocator profile and the M4A1 Array profile reuse this maintenance operation
with their own publication signatures and SQLite format identifiers.
The [shared-child vector](native-combined-release-vector.md#physical-pruning-with-a-retained-child)
compares deferred and eager pruning after a guest Map clear.
Use the established store transaction and exclusive writer.
An attached guest session, a different format, a wrong profile or a displaced publication
head must refuse the operation before any deletion.

The consumer chooses when to request a slice and supplies a bound from 1 through 1,024 rows.
The upper bound initially limits one transaction to half of the existing 2,048-row edit
cap while allowing tests to compare one-row slices with batches.
Return the number of rows removed in this transaction.
A zero result means no eligible rows at this head.
Seek by the stored namespace and generation and select at most the requested number of keys.
With a live owner, earlier generations are eligible, as are permanently retired namespaces.
With no live owner, rows through the last allocated namespace are eligible.
Keep the current generation and any identifiers beyond the known allocation boundary.
Use the authoritative directory to select eligibility, independently of slot reuse.
Measure query work with a large live generation and with no eligible records.

The slice is atomic, runs outside guest execution and invokes no guest code.
Preserve the published heap, free list, counters, frontier, proof, ordered output,
current Map, allocator watermark and guest charge exactly.
No maintenance cursor or caller-supplied recovery journal is needed.
After interruption, reopening and requesting another slice must resume from the eligible
rows still present. A lost reply can affect the reported row count for that call only.

Treat the retained-history row and byte counters as logical quantities for guest admission.
Only the existing charged edit transitions advance or release these quantities.
Physical deletion leaves both counters untouched even when the logical quota is full.
Compare deferred and immediate pruning on copies of one closed history.
Exercise a quota refusal, a current-row delete and replacement, exact and one-short fuel,
rollback and reopen, weak transitions and ordered notification outputs.
A comparison arm that refunds physical rows must diverge at quota admission.
Use either a disposable scaled quota or an explicitly labeled near-limit counter fixture.
Exercise owner retirement and actual reuse of an old slot as a second history.
Record rows deleted and work at the SQLite boundary, distinguishing space available for
reuse from file truncation.
