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
