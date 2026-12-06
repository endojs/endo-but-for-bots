---
id: native-recovery-admission-work
kind: registry
target: rust
depends: [native-delivery, native-delivery-accounting, native-reconstruction-failure]
affects: [IH-DLV-STAGE-1, IH-DLV-ROLLBACK-1, IH-DLV-WORK-1]
---

# Separate standalone admission work from private replay work

The [M3 logical recovery reserve](../../targets/native/evidence/m3/README.md#recovery-model)
attaches or restores the committed seed, replays each staged input under its original
allowance and checks the outcomes.
It accounts for recovery separately from guest fuel.
This vector isolates the host-endowment admission check within one successful resident
delivery, one fuel-refused resident delivery, and one privately replayed delivery.

## Paired histories

Compile one catalog and use its same entries and allowances on the memory and SQLite stores.
At ordinal 1 publish a seed with 0, 32 or 512 ordinary guest closures.
Keep the closures reachable through a global array.
Use the same seed source shape and vary only the loop bound.
Reattach the memory store and close and reopen SQLite before measuring input A.

At ordinal 2, A writes a global marker of 41 and emits a one-byte view containing 41 with
the fixed tag 7.
Verify the funded receipt and verify that staging leaves the durable head at ordinal 1
with no pending output.
At ordinal 3, B writes 99 to the marker and enters a backwards branch with an allowance
of 20 whole fuel.
Require a fuel refusal and exactly one private replay of A.
Compare A's original receipt and effects against replay, and require equality across
closure counts and across stores.
Publish A alone, require frontier 2 and exactly one occurrence of tag 7 with byte 41,
then use a separate ordinal 3 probe to read the marker and emit 41 again.

## Phase counts

Instrument the authoritative standalone host-endowment admission predicate in
`ironhorse-vm/src/interp/delivery.rs`.
For each of A, B, and replayed A, count invocations, ordinary function metadata entries
visited, and entries whose host callback metadata is present.
The baseline `functions.values()` path inspects each ordinary function, so adding
32 or 512 unrelated retained closures predicts the same increment in all three admissions.
The count of inspected host callbacks should remain one for each admission.
The guest receipts are predicted to agree across the matrix.

Record durable heap geometry and the private attach boundary separately.
Identify the relink call and its code and symbol input sizes before the admission probe.
Keep those sizes distinct from actual symbol-table work.
Record guest dispatch and receipt totals separately from the output validation phase,
with replay attempts, reserve spend, compared effect count, and compared payload size.
Treat observed elapsed time as a descriptive measurement.
Even when the logical reserve and replay outcomes agree, counts from one phase
cannot bound the work of another.

A candidate that changes the admission metadata path should preserve the functional
observations and eliminate the admission count's dependence on unrelated ordinary
closures.
The matrix exercises an ordinary standalone catalog with one fixed-tag emitter,
resident backing on each store, and restoration of its private prefix.
Indexed attachment, complete host-owner index lifecycle and worst-case restore or
relink work require separate controls.


The archived observation packet binds its inputs with the contract manifest SHA-256
`2d24df02cef3e97172fe4d7989e48c7c900571e76052b64ab914cac01de43463`.
