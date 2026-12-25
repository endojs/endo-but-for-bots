---
id: worker-recovery-power-loss
kind: hole
about: [IH-RECOVERY-INPUT-1, IH-RECOVERY-EFFECT-1, IH-RECOVERY-HEAP-1, IH-RECOVERY-CUT-1, IH-RECOVERY-REPLAY-1, IH-RECOVERY-STORAGE-1, IH-RECOVERY-FOLD-1, IH-RECOVERY-RESYNC-1]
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
The [native open checks](../registries/worker-storage-fault-vectors.md#wal-creation-on-reopen)
separately refuse the file and directory syncs, compare the surviving main file and WAL
after cleanup, then recover the token and guest value on retry.
They exercise an empty or previously absent WAL and failure before schema initialization.
They apply to the current worker and cannot qualify older executables pinned to a vat.

These checks use a counting bootstrap for the transport and model hub deduplication.
The multi-frame checks exercise the actual hub independently.
The VFS rejects the selected request before issuing the underlying sync.
It cannot model a device that loses dirty data during asynchronous writeback.
The reconstructed images use bytes captured from successful commits.
They do not establish which writes had reached storage when a sync or close failed.
The [journal append cases](../registries/worker-journal-append-vectors.md) inject
returned errors and choose which tail bytes survive.

The [private publication experiment](../../targets/native/device-writes.md#recovery-of-the-experimental-first-checkpoint)
checks process exits, a refused close and I/O errors on the candidate's journal
transitions and publication path.
The guest suite exercised both survival and loss of an unpublished rename.
The [journal transition suite](../../targets/native/virtual-power.md#private-journal-transitions)
also interrupted the guest on both sides of the main file sync during each
mode change.
Recovery replayed every retained input from an unpublished state, independently
of which private database pages survived.

The [two-vat daemon](worker-effect-replay.md) retained a complete unsynced line
after process death.
In the [virtual machine run](../../targets/native/virtual-power.md#december-13-2026-observations)
the same line disappeared on remount.
The hub retained the numbered frame through a second interruption during journal recovery.
Replay delivered the three markers once, in order.
The [virtual power vectors](../registries/worker-virtual-power-vectors.md) also
exercise checkpoint selection before and after the commit reply, an unsynced
promotion rename and an interrupted restart after recording the selection.

The [separate SQLite probe](../../targets/native/evidence/virtual-power-sqlite.json)
stopped the VM after a complete WAL commit frame on either side of the native sync.
Recovery chose the predecessor before sync and the successor after sync.
Both selections survived another interruption before pruning.
The probe also stopped during the first fold, after one main page write.
The [ordinary worker](../../targets/native/evidence/virtual-power.json) stopped after
the initial heap rename before directory sync.
Both first-publication cases replayed the complete six-input journal and then
resumed a new checkpoint without replay on the next boot.

The [published fold](../registries/worker-virtual-power-vectors.md#fold-after-journal-trimming)
stopped after the first main page write with the successor published at cut 6.
The journal had already been trimmed to that cut.
The first restart resumed the successor directly and a second restart confirmed the
count of one without replay.
This establishes recovery at a whole page call boundary.
The reconstructed images separately exercise an incomplete main page.

The [background writeback trials](../../targets/native/virtual-power.md#background-writeback)
kept the daemon stopped at the same pre-sync boundaries before killing the VM.
The unpublished heap survived with the same file digest.
Recovery selected no heap, replayed all six inputs and published a different heap.
The complete destination line survived both remounts, including a second interruption
between file and directory sync during recovery.
The hub retained the same queued frame and the recorder accepted each marker once.

The [short append trials](../../targets/native/virtual-power.md#short-destination-appends)
injected a missing newline and an incomplete object separately.
Each short image survived a guest stop, as did the original queue.
A second stop after the repair rename but before directory sync restored the short
image in both trials.
The recovered journals matched the uninterrupted control byte for byte.
The [repair refusal checks](../registries/worker-journal-append-vectors.md#refusal-during-journal-repair)
also cover failed file and directory syncs on reopening.

The [pending WAL flush trial](../../targets/native/virtual-power.md#pending-wal-flush)
interrupted a guest while the SQLite writer waited for the ext4 journal commit.
The kernel trace connects the WAL descriptor and inode to the transaction and its
outstanding preflush on the same virtual device.
The interrupted guest needed two inputs from the predecessor.
The released control resumed the successor without replay.
Both returned one after a second interruption and again on ordinary restart.

The [delayed repair trials](../../targets/native/virtual-power.md#survival-of-a-repaired-journal)
kept the daemon stopped for at least 45 seconds after the repair rename and
before directory sync.
Both second remounts retained the exact replacement bytes before daemon startup.
With the immediate trials this covers recovery from both allowed rename outcomes
on this guest.

The [partial fold](../../targets/native/virtual-power.md#partial-main-page-after-trimming)
forced a prefix of a non-header page to storage while leaving the committed WAL intact.
The recovery guest read the exact mixed page on remount before opening SQLite.
The published successor resumed with no replay on two successive boots.

The [repeat after the open change](../../targets/native/virtual-power.md#repeat-after-checking-the-wal-name-on-reopen)
covered 55 boots and 20 abrupt stops across four suites.
The tests on failed open check storage errors separately from these guest interruptions.

## Still open

The [recovery argument](../decisions/worker-crash-consistency.md) assumes durable storage
directories and a complete journal from its absolute base through every accepted input.
Keep these limits visible when choosing further tests.

- Interrupt creation of a parent directory before its own parent is synced.
  Restart, reuse that directory and interrupt power again after a child is published.
  The [synchronous](../../../../packages/thixotrope/src/platform/node/sync-files.js)
  and [asynchronous](../../../../packages/thixotrope/src/platform/node/files.js)
  helpers currently return on an existing directory.
  A prior process may have created its name without making it durable.
- Check diagnostics for externally inconsistent images with a selected cut below the
  journal base or beyond its end.
  The [filesystem reader](../../../../packages/thixotrope/src/store/store-fs.js)
  can return a shorter suffix by slicing at that offset.
  Ordinary ordered interruption should never produce these images.
  No replay algorithm can regenerate a lost accepted input from its position alone.
- Qualify the entire flush chain for each deployment.
  On Darwin, SQLite synchronous FULL and a regular file sync do not by themselves
  request a full hardware cache flush.
  Include the journal, metadata, hub and directory operations as well as SQLite
  when testing device behavior.

A fixture that shortens an append cannot identify device-level torn writes.
The partial fold covers one injected split and requires an intact committed WAL.
It cannot determine the survival of writes still in flight at a physical interruption.
Compare the surviving records on a fresh mount with the applicable recovery vectors.
The controller killed the guest while the host and its caches remained powered.
Qualifying a physical storage stack requires a separate device test and its own record
of the storage configuration, interruption point and recovery outcome.
