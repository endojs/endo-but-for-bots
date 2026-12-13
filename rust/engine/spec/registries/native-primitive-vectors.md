---
affects:
  - IH-NATIVE-CHECKPOINT-1
  - IH-NATIVE-INPUT-1
  - IH-NATIVE-OUTCOME-1
  - IH-NATIVE-OUTPUT-1
  - IH-NATIVE-ROLLBACK-1
---

# Native IronHorse primitive vectors

Record the binary, platform, feature profile, boot and meter identity, and configured fuel,
output and operational limits.
Use trusted linked strict Script with deterministic native Math and U1.
Keep limits other than fuel fixed in matched fuel trials.

- **INPUT** — Run a Script whose synchronous calls and Promise jobs write ordered markers.
  A job enqueues another job and an unresolved promise remains pending.
  Compare two runs from equivalent seeds, including task order, state, output and receipt.
  Use a positive whole receipt, then run from the same seed at that budget and one below it.
  Confirm that the low-budget run is classified as fuel exhaustion.
- **OUTPUT** — Emit an empty view and subviews of a mutable backing with distinct offsets.
  Mutate the original bytes after an emit and emit again from a runnable job.
  Compare ordered tag and byte values, including the original copy.
  Check guest TypeError for an invalid argument and zero added records.
  Force fuel and quota aborts after an earlier emit and require no returned records.
- **OUTCOME** — Compare a normal return, an uncaught Script throw with runnable jobs, fuel
  exhaustion, output quota refusal and a separately triggered operational stop.
  The throw preserves the writes before it and the job changes, and returns the successful
  input's ordered records with the throw status.
  For a fuel abort inside a protected region, check that guest catch and finally did not run
  in the attempted execution.
  For an operational stop after an emit, require no returned records.
- **CHECKPOINT** — Commit an ordinary native SQLite seed and reopen it in a fresh process.
  Check that native execution alone leaves that store at the seed.
  Exercise a failure before an ordinary checkpoint commits and reopen the prior heap.
  Commit a compatible successor explicitly, reopen it in another process and check the new
  state and its native service identity.
  Exercise ordinary compatible U1 reading and incompatible meter refusal.
- **ROLLBACK** — From a known good checkpoint, attempt an input that writes guest state,
  schedules work and aborts.
  Discard the affected interpreter, reopen the known good checkpoint and check that the
  write and work are absent.
  Resubmit with sufficient budget and compare with a successful run from the same seed.
  Explicitly checkpoint when the caller chooses and verify the resumed state.
- **CHECKPOINT / reserved successor** — A single writer reserves a fresh commit token for
  the next explicit checkpoint with the ordinary session token source.
  Interrupt execution before that request, then interrupt a separate run after SQLite
  commits but before the caller sees success.
  Reopen with the same profile and compare both the token and guest state against the
  predecessor and the reserved successor respectively.
  The caller can use this choice to select independently durable application metadata.
  No application data or policy enters the heap schema.
  See the [consumer recovery protocol](../../../../packages/thixotrope/designs/ironhorse-incremental-checkpoints.md).

- **CHECKPOINT / sparse edit** — Reopen a retained buffer and change its final byte.
  Compare the submitted chunk rows against the intersecting extents independently of WAL size.
  Repeat with a view spanning an extent boundary, check the unmodified neighbors, and
  verify the bytes after another commit and restore.
- **CHECKPOINT / owned restore** — Move validated vectors into the runtime while preserving
  invalid free-list rejection.
  Compare a cold restore and first delivery at several payload sizes.
  Distinguish transient memory copies from SQLite reads and host file copies.
