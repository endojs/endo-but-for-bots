# Storage faults during worker checkpoint recovery

These proposed vectors exercise [IH-RECOVERY-HEAP-1, IH-RECOVERY-CUT-1 and
IH-RECOVERY-REPLAY-1](../nodes/worker-checkpoint-recovery.md).
Use the [recovery decision table](worker-recovery-vectors.md) to select the record and
the [storage failure hole](../holes/worker-recovery-power-loss.md) to track coverage.

## Fixture and observations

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

On Linux, add a test-only libc interposer loaded into the real worker child via its
spawn environment.
Keep it out of the Node host, runtime lock helper and production dependency graph.
Start by tracing the bundled SQLite build's actual write, truncate and sync symbols.
Instrument the resolved variants of `pwrite`, `ftruncate`, `fsync` and `fdatasync`
as needed, identify the file behind the descriptor, and match the exact heap or WAL
path and a request-scoped operation number.
For the WAL sync case, require the trace to show transaction frame writes before the
injected sync, since WAL creation can sync a header separately.
Disarm before recovery and wait for the first writer's exit.
Require exactly one matched injection and a trace with offset, length, file role,
operation ordering and returned errno.
An untriggered fault fails the test.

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
