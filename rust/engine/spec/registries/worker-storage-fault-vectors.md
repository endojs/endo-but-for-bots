---
affects:
  - IH-RECOVERY-COPY-1
  - IH-RECOVERY-CUT-1
  - IH-RECOVERY-HEAP-1
  - IH-RECOVERY-REPLAY-1
  - IH-RECOVERY-RESYNC-1
  - IH-RECOVERY-STORAGE-1
---

# Storage faults during worker checkpoint recovery

These vectors exercise [IH-RECOVERY-STORAGE-1, IH-RECOVERY-RESYNC-1, IH-RECOVERY-HEAP-1,
IH-RECOVERY-CUT-1 and IH-RECOVERY-REPLAY-1](../nodes/worker-checkpoint-recovery.md).
Use the [recovery decision table](worker-recovery-vectors.md) to select the record and
the [storage failure hole](../holes/worker-recovery-power-loss.md) to track coverage.

## Executable checks

Run `rust/engine/spec/specgraph worker-check` from the repository root.

- The [host faults](../../../../packages/thixotrope/test/ironhorse/storage-faults.js)
  use a small counting bootstrap, real transport, native process and filesystem store.
  They inject ten failures during initial publication, intent, promotion and trimming.
  Input three is already in the journal when the cut at input two is attempted.
  The test checks the worker token, the absolute journal positions and output sequences
  across two starts, with a fresh transport and native worker on each start.
  The [multi-frame vectors](worker-effect-replay-vectors.md) exercise the actual hub
  and boot bundles separately.
- Additional transport cases use a [separate worker build](../../../thixotrope-ironhorse-worker/tests/sqlite-fault/build.py)
  with a [test VFS](../../../thixotrope-ironhorse-worker/tests/sqlite-fault/sqlite-fault.c).
  They refuse a main file write, return errors on WAL and main file sync or stop
  the writer immediately before WAL sync.
  The worker's [resume test](../../../thixotrope-ironhorse-worker/src/main.rs) injects
  failures into the subsequent file and directory syncs independently.
- The [WAL write test](../../targets/native/test_worker_io.py) limits file growth for
  one Unix worker so SQLite stops midway through a page before the commit frame.
  The worker exits with a SQLite error and gives no checkpoint reply.
  A fresh worker with ordinary limits must recover P, while an unrestricted control
  must commit and recover N.
  This exercises partial writes independently of the first-frame ENOSPC case below.
- The [SQLite images](../../../thixotrope-ironhorse-worker/tests/checkpoint.rs)
  start from acknowledged commits.
  Reopen the prior WAL, an incomplete final commit frame and the full WAL separately.
  For the fold, compare the pre-fold database, a WAL of over 1,000 pages and the real
  post-fold database, then replace half of a changed page in a copy of the predecessor.
  Each case checks the reported token and guest state in a fresh process.
  The reconstructed images cover the specified bytes but cannot establish the instant
  at which hardware made those bytes durable.

## Full fixture and observations

Use the pinned production Rust executable, boot bundles, `makeIronhorseEngine`,
`makeFsStore` and the durable transport.
Extend the [native process fixture](../../../../packages/thixotrope/test/ironhorse/process-daemon.mjs)
and [its reliability tests](../../../../packages/thixotrope/test/ironhorse/reliability.js).
Use a fresh test directory and run cases serially.
Stage published record P at cut one, acknowledge a mutation at input two at the hub,
and durably retain a distinct third input without dispatching it until restart.
Checkpoint the mutation as proposed record N at cut two.
Observe the checkpoint request and reply, worker exit and reopen, the actual ready token,
and the first delivery after reopen.
Use a test barrier before replay to record the two candidate records, journal base and
entries, and hub watermark before normal startup can advance them.
Use distinct heap values at P and N and verify the value before replay, so a mixed heap
and token cannot pass merely by yielding the right final count.
Check the selected reference, cut, outbound base and hub delivery watermark together.
P replays inputs two and three and reuses the already processed sequence for input two.
N starts at input three.
In both cases the hub applies each effect once, including after a second restart with no
new input.
Preserve the published database reference through recovery.

For first publication, start with a new private heap, a durable journal and no
published reference.
On the failing attempt, assert durable journal retention and absence of a published
reference until the heap has been closed, file-synced, renamed and directory-synced.
On a fresh start, bootstrap and replay from the journal if there is still no published
reference, even if the previous rename left an unreferenced file in `heaps/snapshots`.
Also run a control with successful first publication and direct resume.

## Older single-file snapshots

For [IH-RECOVERY-COPY-1](../nodes/worker-checkpoint-recovery.md), pin the copy protocol
by hiding incremental support on the lock helper handshake.
Use the real SQLite worker and a small counter.
Arm the probe at the standalone close request after a journaled mutation.
After the WAL commit frame sync succeeds, refuse the first main file page write.
Require evidence that SQLite returned a write error on that page and retained a WAL,
even if the worker exited successfully.
The host must reject the snapshot before hashing or copying the database.
The published metadata and untrimmed journal must survive unchanged.
Restart with the same protocol, replay the journal, check the counter, then publish
successfully and verify that a further restart resumes without duplicating the change.
A failure inspecting the WAL path must also prevent publication.
This check applies to a database being copied alone.
An in-place checkpoint may retain a committed WAL alongside its main file.

The December 13 control used the host from `1f2efd8d5` with the fault probe.
The worker exited with status zero after SQLite refused the first main file write.
The host published cut two and trimmed both inputs.
The next delivery observed a guest counter of one instead of two.
With the copy check, the host retained cut one and the second journal entry.
Replay returned the second increment at its original sequence.
After successful publication the next worker resumed with a count of two.

## Returned storage errors

| Vector | Fault and required observation |
| --- | --- |
| Host preparation | Return `ENOSPC` on the scratch write after a short prefix, or `EIO` on scratch fsync, while preparing N in `workers/<id>/meta.json`. Keep P and the journal and observe zero checkpoint requests. |
| Host preparation after rename | Let the intent rename complete, then return `EIO` on fsync of its parent. Observe zero checkpoint requests. With the real filesystem still mounted the complete intent can be visible. Fresh recovery selects P and cancels that intent. |
| First publication | Return `EIO` on fsync of the closed private `heap.sqlite`, on the rename to `heaps/snapshots`, and after rename on fsync of the snapshot directory, in separate runs. Check the first-publication oracle and verify each failure prevents the next publication step. |
| Host promotion | After N commits, return `EIO` on the promotion's scratch fsync or on the parent fsync after rename. The failing attempt must never prune. Reopen with N and accept either the intact intent or the already visible complete publication, according to the targeted boundary. Interrupt once again before pruning or dispatch. |
| Journal replacement | After durable N publication, return `EIO` on scratch fsync while pruning, or on parent fsync after the journal rename. Restart with N in both cases. The old prefix or the newly advanced base must preserve the same absolute indices and input-three suffix. |
| WAL write | Return `ENOSPC` before writing any bytes of N's first appended WAL frame on a short, previously synced baseline. Verify the write reached SQLite, the worker sends no result, and P is recovered. |
| WAL sync | Return `EIO` before the targeted sync after N's commit-frame writes. Verify no successful checkpoint reply or pruning on that attempt. SQLite may still expose a coherent N on a same-host reopen if bytes survived. Select the actual recovered token and require its matching heap and cut. |
| Last-close fold | After the first private transaction's WAL sync succeeds, fail the main database write or sync on the worker's requested close. Verify no successful first-publication reply if close fails or a WAL sidecar remains. Do not publish the heap or prune the journal. |

Wrap the underlying `fs` and `fs/promises` operations passed to the production
[Node synchronous powers](../../../../packages/thixotrope/src/platform/node/sync-files.js)
and [Node file powers](../../../../packages/thixotrope/src/platform/node/files.js).
Construct those powers with delegating test objects and use their real atomic-write
and sync logic.
Match the chosen worker, exact path or per-call scratch name and the intended
preparation, promotion or pruning phase.
Track descriptors through open and close, and distinguish the closed heap's fsync from
the parent directory fsync.
Avoid changing a whole `setMeta` call into a throw.
Such a throw already exists in the process fixture and cannot exercise the visible
rename followed by a failed directory fsync.

For a portable Unix control, restrict file growth only in a disposable worker child.
Use a size limit above the SQLite shared-memory allocation and below the WAL growth of
a known successful checkpoint.
Require a normal ready response and guest mutation before the checkpoint fails.
Reopen in an unrestricted fresh process and verify both the previous token and data.
This exercises an actual file growth refusal and does not simulate a failed sync.

Further tests of individual SQLite writes or syncs must identify the file behind the
descriptor and match the exact heap or WAL path and request-scoped operation number.
For the WAL sync case, require the trace to show transaction frame writes before the
injected sync, since WAL creation can sync a header separately.
Disarm before recovery and wait for the first writer's exit.
Require exactly one matched injection and a trace with offset, length, file role,
operation ordering and returned errno.
An untriggered fault fails the test.

### Returning a sync error through SQLite

Use a separate test executable built from the same Rust worker source and bundled
SQLite with a test-only wrapper around the SQLite virtual filesystem (VFS).
Keep the ordinary release worker unchanged.
Delegate file operations to the native VFS except for one selected sync on the exact
heap or its WAL.
Arm the test when the transport sends the checkpoint, after opening the heap.
Record the file role, operation order, write offsets and lengths, commit frame marker,
whether the test is armed and SQLite result code.
Reject a trace unless the target sync returns `SQLITE_IOERR_FSYNC` exactly once.
This is a VFS return value and makes no claim about a kernel error or lost writes.

- For an in-place checkpoint, require a completed write of the commit frame before
  the failed WAL sync.
  The journal must still contain inputs two and three and metadata must retain
  both the published predecessor and proposed successor.
  Recover according to the actual ready token, check the matching guest state and
  output sequences, then repeat recovery with no new input.
- For the first checkpoint, require a successful WAL sync after the commit frame
  and a main file write before the failed main file sync.
  The host must receive no successful checkpoint reply and perform no publication.
  Start again from the retained input, checkpoint successfully and verify direct
  resume on a third start.

### Writer exit before WAL sync

For [IH-RECOVERY-RESYNC-1](../nodes/worker-checkpoint-recovery.md), stop the worker
after SQLite has written the complete commit frame for N, immediately before the
corresponding WAL sync.
Exit without SQLite cleanup and leave the files in place on the same host.
Confirm that the WAL survives, the worker did not reply and the journal is intact.
Keep the storage mounted and reopen the real heap.
A complete cached transaction can expose N even though the first worker never
finished its sync.
Before reporting readiness, ensure the surviving WAL and its name are durable so a
second interruption after promotion cannot lose the only copy of the consumed input.

Independently refuse the WAL sync and its parent directory sync during recovery.
Neither failure may reach the ready reply.
Check that a successful recovery synchronizes the file before the directory and
that a previously absent or empty WAL requires only the directory sync after open.
Repeat the transport recovery and compare the journal cut, frames and guest state.
This models loss of a writer while the kernel stays up.
It cannot demonstrate which writes a device retains across power loss.

## Interrupting the private rollback journal experiment

For IH-RECOVERY-HEAP-1 and IH-RECOVERY-STORAGE-1, qualify the
[alternative first publication](worker-device-write-vectors.md#comparing-first-publication-strategies)
independently of the production WAL tests.
Use separate disposable workers with the same first reserved token in each
fresh private store to compare the two histories.
Keep random tokens in the unmodified worker and for the separate host rename tests.
A fixed token must never select an existing orphan in the same directory.

Exercise the actual SQLite file operations during the first closing checkpoint.
Leave initial setup and the second worker's replay free of injection.
Check that each selected fault fires exactly once at its named boundary.

| Operation | Intervention |
| --- | --- |
| Switch from WAL to DELETE | Exit on either side of the switch |
| Fold the seed WAL | Refuse the first main write or sync during the switch |
| Enter DELETE mode | Refuse the rollback journal write or sync during the switch |
| Commit the initial state | Refuse a main write or sync during the transaction |
| Restore WAL mode | Exit on either side, or refuse the journal write or sync |
| Close the database | Exit on either side, or hold a second store reference so close refuses |
| Inspect sidecars | Return an inspection error for each of the WAL and rollback journal |
| Install the main file | Refuse file sync, rename or directory sync in the consumer |

A worker-side refusal must produce no closing reply or installed file.
For every prepublication failure require an unchanged input journal with no
published snapshot and no journal trim.
An orphan can remain if the consumer has completed rename before sync failed.
Verify replay into a new private heap, compare ordered effects and published
state with a clean control, then reopen again without replay.
The next delivery must observe exactly the recovered state.
Observe effects at the consumer's frame boundary before hub duplicate suppression.
These tests exercise process loss and returned errors with live filesystem caches.
They cannot establish which bytes survive device power loss.

## Losing writes in a deterministic crash image

Use the same production worker and real filesystem for recovery.
A process exit or an injected errno can leave unsynced bytes in the kernel cache.
Construct the images below in a separate directory from bytes observed at named
barriers so recovery cannot read them from the live writer's files.
Record real successful syncs and stop at the selected I/O boundary before any later
sync, truncate, unlink or graceful close can change the evidence.
Save the last known durable main-file and WAL bytes, then retain only the chosen
unsynced ranges in the image.
Use the captured host metadata and journal appropriate to the boundary and regenerate
SQLite shared-memory state on reopen.
Fence the writer and open the image with the normal worker and transport.

| Vector | Crash image and required observation |
| --- | --- |
| Before N WAL sync | Retain P's main file and every WAL byte covered by earlier successful syncs. Drop N's unsynced suffix in one image and retain an incomplete N frame in another, cutting inside a frame written in the trace. Preserve the durable P and N intent metadata. Both images select P with its whole heap and replay suffix. |
| After N WAL sync | Retain the complete synced WAL and the main file from before the fold, with P and the intent still durable. The ordinary worker must report N before promotion and pruning. |
| During a fold | Grow a checkpoint past the production autocheckpoint threshold of 1,000 pages and verify a main-file write follows the WAL sync before the checkpoint reply. Retain the complete synced WAL and overlay only a prefix of one observed main-file page write onto the pre-fold main file. Run this before main-file sync or WAL reuse. N must recover through the retained WAL, including the changed heap state. |
| First rename without directory sync | Capture immediately after the private-to-stable rename and before snapshot-directory fsync. Test images with and without the stable name, retaining synced heap bytes in the image with the name and the journal in both. Neither image contains a published reference. Replay and publish normally from the journal. |
| Promotion rename without directory sync | After the N WAL sync and metadata rename, before the parent sync, build one image with the durable P and intent and one with the renamed N metadata. Keep the unpruned journal in both. Both select N and replay the same suffix. |

Place a no-fault control beside each image pair and verify the expected boundary
against the captured operation trace.
Use small deterministic heap values for WAL append cases and a separately sized heap
for the autocheckpoint case.
The existing [Rust worker test](../../../thixotrope-ironhorse-worker/tests/checkpoint.rs)
already covers a lost reply and recovery after an artificial trailing main-file
extension with a live WAL.
The fold vector instead overlays bytes actually written by SQLite during the fold.
The [SQLite store test](../../../endo/ironhorse-store-sqlite/src/lib.rs) with the
`abort_late_commit` trigger covers a late SQL error before COMMIT.

## Device power interruption

Report the returned-error cases and deterministic images separately from a device-level
run.
For the latter, run the ordinary daemon and worker on a disposable filesystem on a
dedicated test volume.
Use a controller outside that filesystem to signal the WAL sync, fold and directory
sync barriers and cut the volume or guest without running shutdown or unmount.
Attach the resulting volume to a clean instance and run the same recovery oracle.
Record the filesystem, mount options, block device, cache and flush configuration,
exact cut point and resulting record.
A VM run covers that virtual storage stack and its flush model.
A physical power cut is a separate run on the tested device and filesystem.

The [virtual power vectors](worker-virtual-power-vectors.md) cover checkpoint
selection, a promotion rename and the destination journal on a fresh guest.
Track the remaining cuts in the [storage gap](../holes/worker-recovery-power-loss.md).

## WAL creation on reopen

A closed, published database can have no WAL.
When SQLite opens a new one, even a successful FULL sync on the file does not
report every directory sync failure in the pinned Unix VFS.
The WAL must remain discoverable if the main file is only partly updated.
A transaction exceeding the automatic checkpoint threshold can start that update
before the worker replies.
The directory check therefore belongs in the native open sequence.

1. Disable automatic folds and folds on close before any database read.
   Take the exclusive lock, open the WAL and verify it is a regular file.
   Do this before any schema write, including repair of derived indexes.
2. With a closed predecessor and no sidecar, require a directory sync after
   creation of the empty WAL, even if this wake will do no work.
   Refuse the sync and require startup failure without a ready reply.
3. With a surviving committed WAL, capture both files before opening.
   Check WAL sync followed by directory sync.
   Refuse each sync separately, allow normal error cleanup, and compare both
   files byte for byte before the next open.
   No failure may cause a close-time fold, unlink the surviving WAL or permit
   the consumer to promote a proposal or trim input.
4. On success restore ordinary close behavior and automatic checkpointing.
   Reopen the surviving transaction and verify its token and contents.
   Reuse the directory check only while this connection retains the same WAL name.
   Keep the separate first-publication close, file sync, rename and directory sync.

A returned-error check cannot establish what the physical device retained.
Repeat the [fold tests](worker-virtual-power-vectors.md#fold-after-journal-trimming)
on the target storage stack before claiming device-level coverage.
