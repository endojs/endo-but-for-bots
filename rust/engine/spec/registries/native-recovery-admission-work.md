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

## Ordinary startup and reset reserve

The [eager restore measurements](../../targets/native/evidence/m3/README.md#restore-and-relink-work)
counted one additional read of the framed small state during ordinary startup.
Restore had already read and validated a frame for the same checkpoint.
Use the exact byte length of that input frame for reserve accounting, including its
framing and any bytes present only in its stored encoding.
Bind the length to the successful restore of that checkpoint.
An ordinary resume or reset that adopts a restored session must issue exactly one
`read_small_state` call. This includes abort and a reset after a failed recovery.
Fresh creation can price its bootstrap checkpoint with one read when no restore supplies
a frame length. Each subsequent adoption takes its length from its own restore.

Preserve the final publication head check in restore and the adapter's subsequent
manifest read and heap-token check against the publication metadata before adoption.
Propagate a final manifest read failure or a mismatched token through the existing store
error path. A malformed or unreadable first frame must still fail restore.
If recovery and the ensuing reset both fail, keep both errors and require a new resume
before further delivery. A failed reset must never install its candidate session.
During private replay, retain the head check before any heap body read and the existing
reserve spend on each attempt, including failed attempts.
Indexed attachment keeps its existing reads and geometry-based reserve.

For each ordinary adoption, preserve the exact logical baseline reserve:

```text
encoded = 1 + chunk_len + slot_count * slot_width + 4 * free_len + frame_bytes
reserve = 2 * encoded + arena_units + 2 * (transaction_bytes + 512)
```

Use the same manifest geometry, profile arena units, and committed transaction length as
the existing price. Keep staged-prefix increments and guest execution receipts exact.
The number of logical passes charged by this price stays fixed.

### Startup and reset controls

- Run the 0, 32 and 512 retained-closure histories on memory and reopened SQLite.
  At ordinary resume and abort, count small-state calls and returned bytes around the
  operation itself. Require one call and compare the returned frame length and reserve
  with the prior frame length and an independently calculated price for that checkpoint.
  Verify the durable head and frontier, pending outputs and the next guest observation.
- At each fixture size and on both stores, test capacities one unit below, equal to and
  one unit above the applicable reserve at both checks. The baseline check uses the
  committed seed reserve before execution. The extended check uses the reserve after
  tentative success of A. Verify the distinct capacity errors, unchanged committed data,
  A's receipt when admitted, and exact reconstruction spend when A or B triggers replay.
- Exercise a store double that fails or changes the manifest token after the restore's
  final publication head check. Require ordinary adoption to fail even though the frame
  was valid. Separately exercise a changed publication head before private replay and
  count zero heap body reads for that replay attempt, separately from any ensuing reset.
- Report backend calls and returned bytes separately from SQLite pager or disk traffic.
  The archived observations establish the redundant read at startup; qualifying a
  candidate requires measurements of the new path and the paired refusal boundaries.
