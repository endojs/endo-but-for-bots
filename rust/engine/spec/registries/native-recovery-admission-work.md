---
id: native-recovery-admission-work
kind: registry
target: rust
depends: [native-delivery, native-delivery-accounting, native-reconstruction-failure]
affects: [IH-DLV-STAGE-1, IH-DLV-IDENTITY-1, IH-DLV-ROLLBACK-1, IH-DLV-WORK-1]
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

## Trial of repeated retained function body validation

Measure whether ordinary eager restore can walk a retained bytecode body once per
validation pass when many closures share that body. The closure seeds in the
[archived restore comparison](../../targets/native/evidence/m3/README.md#restore-and-relink-work)
retain instances of a single function expression. Count the distinct stored body ranges
to confirm that sharing in the measured history.

The ordinary `resume_store_core` route runs both checks. `store_to_image_at` calls
`check_machine_image_bounds`, whose Functions roster gate walks each retained body.
`image_to_interp` restores the side tables through `RestoreSession::restore_function_state`,
which walks those bodies again while validating and installing the VM function rows.
Both walkers currently collect referenced segment IDs to check dense use of the segment
table. Each still walks the instructions of every function row with a body.
Suspended cursor validation has a separate cache scoped to the current function owner
and checks a different condition. Keep its checks and report its work separately.

### Candidate and refusal controls

- Within each validation pass, the candidate may reuse a completed instruction walk
  only for the same segment entry and exact start and length in that pass's immutable
  function state. Validate the segment index and checked end within the segment before
  reuse. Two entries in the same segment table, two ranges with different endpoints,
  and ranges that overlap or share an endpoint are independent. Start each pass and
  each restore with empty validation state. Preserve both validation passes.
- Keep every per-row check, including owner and captured environment, body/segment
  presence, bound target, constructor and deleted metadata, and dense segment use.
  Each body walk must still accept exactly the instruction sequence permitted under
  the current range check, including the instruction ending at the declared boundary.
  Keep existing check order and error categories. On an otherwise valid history, a
  malformed body must fail restore even if the next input never calls it.
- Cover shared valid bodies with distinct captures, distinct and nested ranges in one
  segment, coincident offsets in different segments, a missing segment, arithmetic
  overflow, a range past the segment, a malformed instruction, an instruction crossing
  the range end, a bad later owner or capture using an already checked range, and a
  bodyless bound row. Keep the existing suspended generator and async cursor controls.
- Keep the ordinary eager reads and attach-time refusals for cold heap pages, chunk
  extents, and side tables, as well as compatibility, signature, cost-table, publication
  head and checkpoint gates. The lazy store APIs can defer corrupt arena row detection
  until fault and still decode the small state eagerly. This trial measures duplicate
  instruction decoding within eager restore. It leaves read selection, stored layout,
  public entry points, and recovery pricing as they are.

### Paired measurement

Pin the eager baseline revision and run the candidate in disposable source archives.
Use the frozen six memory and reopened SQLite cases and the same compiled inputs for
the paired observations. Measure ordinary start, abort and private restore separately.
Count function rows with a body, distinct range keys, and actual instruction visits for
both validation passes. Also count any auxiliary validation entries and allocations.
Require the candidate's repeated walks for one shared range to disappear while every
row check still runs. For instructions, compare the actual visits to the sum across
distinct ranges within each pass. Keep the distinct-body control to expose added cost
when bodies cannot share a walk.

Compare the A/B raw receipts, rollback and replay counts, exact reserve and spend,
admission boundaries, committed metadata and pending output on both versions.
In a separate observation, invoke the first and last retained closures after reopen and
compare their captured values and receipts. Report existing backend row and byte counts
beside instruction visits so a reduction in decoding cannot stand in for a read saving.
Elapsed time is descriptive. A useful result needs measured savings on the shared-body
history and an account of the additional work on distinct bodies before any rollout.

## Restoring an empty evaluator table

A standalone checkpoint with a host emitter can include the shared-machine envelope
without any guest evaluator rows.
Restoring that table should construct zero reference machines for evaluator recipes.
Continue restoring the other fields of the envelope, including the host emitter.
For nonempty evaluator tables, preserve the existing owner, kind and value checks,
the selected evaluator and its original constructor prototype.
Independent validation of the shared realm's saved primordial roots still applies.

Count evaluator rows presented and reference machines built at the recipe lookup site,
including cold attachment, abort and private replay on memory and SQLite.
Compare original fuel, emitted bytes, input frontier and repeat access after publication.
Restore nonempty evaluator tables in an actual shared machine, exercise the restored
functions, and verify that a malformed kind still refuses restoration.
