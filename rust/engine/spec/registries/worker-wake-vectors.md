---
affects:
  - IH-NATIVE-CHECKPOINT-1
  - IH-RECOVERY-FAULT-1
  - IH-RECOVERY-OBJECTS-1
  - IH-RECOVERY-WAKE-1
---

# Supervised wake and deferred heap reads

[IH-RECOVERY-WAKE-1 and IH-RECOVERY-FAULT-1](../nodes/worker-checkpoint-recovery.md)
apply to the single-writer worker and its trusted local SQLite store.
Use the same heap format, boot signature, token discipline, resource limits and guest
program in both restore modes.
Keep the [WAL recovery barrier](worker-storage-fault-vectors.md#writer-exit-before-wal-sync)
in front of the ready reply.

## Cost of opening one retained buffer

Use a fresh worker to commit a heap with a single retained 16 or 100 MiB Uint8Array.
Place distinct values at selected offsets and close the database.
Use a new process for every wake.
Observe bytes requested through SQLite's file interface, starting before database open.
Run a standalone eager control reading at least the payload length.
The supervised case must issue nonzero reads, yet request less than one eighth of the
payload through readiness and idle shutdown combined.
This provisional regression threshold allows 2 MiB at the smaller size, enough for
32 full 64 KiB extents including the small test heap, SQLite metadata and arena tails.
It separates working-set reads from a scan at both sizes.
It is neither a general heap limit nor a measurement of physical device traffic.

Report each phase separately, including the first delivery with its normal collection,
a bounded edit and checkpoint, and a subsequent reopen.
Check untouched neighbors, the changed byte and the published token.
Detect deferral of a full read to an otherwise idle close or a small update.
For this one-buffer fixture apply the same one-eighth limit to each complete cycle,
including sparse delivery, checkpoint and close or the verification delivery after reopen.
Inspect VM extent residency independently of the SQLite page cache.
Account separately for small state, free segments, side tables and the logical size of
the arena allocation.
A sparse buffer result makes no claim about arbitrary object graphs or general GC work.

## Cost of opening a linked object graph

For [IH-RECOVERY-OBJECTS-1](../nodes/worker-checkpoint-recovery.md), retain 100,000
ordinary objects, each with its own integer marker and a link to the previous object.
Use two shapes with the same chain length.
One keeps only the head and the other retains every object in an array.
This size yields thousands of SQLite pages while fitting the native fixture limits.

For each shape, compare standalone and supervised startup on copies of one closed
checkpoint and check the token.
Request only the head marker and check the result.
Measure SQLite reads separately through readiness, the first request and close.
The supervised request must use the real delivery path including collection.
Do not publish a successor.
Report the database size alongside the request counts and bytes.
The comparison should reveal when a full scan has simply moved from startup into
delivery.
Neither shape has a read ceiling yet.
A reduction in read volume must preserve validation of stored references, reachability
and the ordered cleanup effects of delivery.

## Manifest lookups

For IH-RECOVERY-OBJECTS-1, count executed SQLite queries for the manifest,
slot pages, chunk extents and free segments separately from file reads.
Use the two object graphs above and include a retained buffer with a sparse edit.
Measure before readiness and during the first delivery independently.
Exercise the same baseline and candidate on identical closed heaps.
Compare uninstrumented release workers in alternating order with warm file caches.
Report medians for readiness and through the first reply, including process launch.
Check the recovered token, marker and unchanged database after each object run.
Wall time is diagnostic and the query counts are the regression check.
For these fixtures allow up to four manifest queries before supervised readiness.
They cover file open, session identity, small state and the first point read.
Allow one more at standalone startup for migration.
Require a positive manifest count and actual slot and extent reads at readiness.
Require no further manifest query during the marker delivery, the sparse edit
or reading back its bytes on a new connection.
Checkpoint work includes independent transaction checks and is counted separately.

For IH-NATIVE-CHECKPOINT-1 the store may reuse a successful manifest check
for row reads while the same exclusive connection holds unchanged state.
Open still validates the durable manifest.
Check the stored predecessor inside each write transaction.
Invalidate any reused check before attempting migration or commit, even if the
attempt later fails, and revalidate durable state before reusing it.
Never reuse an absent or malformed manifest as evidence of a committed heap.
An empty store still reports an empty store, a missing row in a committed store
still identifies the row, and a damaged manifest still fails validation.
These observations do not change the heap format, guest meter or journal protocol.

## Bounded buffer access

For [IH-NATIVE-CHECKPOINT-1](../nodes/native-checkpoint-primitives.md), read an
element through a nonzero-offset TypedArray or DataView on a lazy backing.
Include numeric and BigInt values and a multi-byte read crossing a 64 KiB boundary.
Check guest values and the extent requests independently.
Exercise a small copy from an interior range, including overlap where supported.
Require that unrelated interior extents stay unread.
An operation asking for the complete buffer may still fetch it all.

## Execution and recovery

Compare the eager and supervised readers from the same closed seed in fresh processes.
Check ordered output from a synchronous call and runnable Promise jobs, and retain
the existing finalization and cleanup checks.
At a measured successful budget and one below it compare the actual result or halt.
A failed execution must leave the original token and guest state intact.
Publish a successful successor and verify the new state and token after reopening.

In a disposable copy, remove an interior chunk extent without changing the manifest.
The eager reader must refuse that heap.
The supervised worker can become ready while the absent extent remains unneeded.
Access the missing bytes after a speculative edit.
Require process exit without a result or guest-fatal reply and no committed successor.
A deferred read failure must preserve the journaled input and allow the consumer to retry.
Exercise the consumer separately from the worker protocol.
A successful wake does not certify the contents of every deferred row.
