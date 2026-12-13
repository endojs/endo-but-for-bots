---
id: worker-recovery-power-loss
kind: hole
about: [IH-RECOVERY-INPUT-1, IH-RECOVERY-EFFECT-1, IH-RECOVERY-HEAP-1, IH-RECOVERY-CUT-1, IH-RECOVERY-REPLAY-1, IH-RECOVERY-STORAGE-1, IH-RECOVERY-RESYNC-1]
found-by: spec-author
class: check-gap
status: open
---

# Storage failure coverage

Use the [storage fault vectors](../registries/worker-storage-fault-vectors.md)
to distinguish returned I/O errors, reconstructed database images and faults at a
real storage boundary.

Process death can exercise a lost reply or interrupted promotion.
It cannot establish power-loss behavior during WAL flush, checkpoint folding or directory
sync, or exercise every torn-write interleaving.
Inject storage faults at those boundaries and compare with the two admissible recovery
records before claiming complete coverage.

## Current evidence and remaining checks

The worker check exercises ten returned host filesystem errors and a refused WAL
write in a separate worker process.
It also reopens reconstructed images with a missing WAL suffix, a partial commit
frame and an interrupted copy of a changed page into the main database.

The [SQLite sync cases](../registries/worker-storage-fault-vectors.md#returning-a-sync-error-through-sqlite)
pin a separate executable for the entire test, including recovery.
Only the targeted child activates the VFS wrapper.
The cases check the transport's recovery after SQLite refuses a WAL sync or the first
close's main file sync, and after the worker exits just before WAL sync.
The Rust checks separately refuse each sync on resume before the ready reply.

These checks use a counting bootstrap for the transport and model hub deduplication.
The multi-frame checks exercise the actual hub independently.
The VFS rejects the selected request before issuing the underlying sync.
It cannot model a device that loses dirty data during asynchronous writeback.
The reconstructed images use bytes captured from successful commits.
They do not establish which writes had reached storage when a sync or close failed.
The [journal append cases](../registries/worker-journal-append-vectors.md) inject
returned errors and choose which tail bytes survive.
A device-level test must also interrupt a destination append and recovery sync before
the hub can remove its queued copy.
Verify that either the hub retains the numbered frame or the destination has it
durably, with exactly one guest delivery after replay.
The [two-vat daemon](worker-effect-replay.md) now exercises process death after
a complete destination write and an injected append error before sync.
The kernel retains the unsynced line during that experiment.
Device-level interruption and the remaining full-daemon storage faults are open.
Record the tested storage configuration with any power-loss result.
