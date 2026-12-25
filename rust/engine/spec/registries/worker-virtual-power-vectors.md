---
affects:
  - IH-RECOVERY-CUT-1
  - IH-RECOVERY-EFFECT-1
  - IH-RECOVERY-FOLD-1
  - IH-RECOVERY-HEAP-1
  - IH-RECOVERY-INPUT-1
  - IH-RECOVERY-REPLAY-1
  - IH-RECOVERY-RESYNC-1
  - IH-RECOVERY-STORAGE-1
---

# Interrupt an entire virtual machine

Extend [storage fault coverage](worker-storage-fault-vectors.md#device-power-interruption)
for IH-RECOVERY-INPUT-1, IH-RECOVERY-EFFECT-1, IH-RECOVERY-CUT-1, IH-RECOVERY-REPLAY-1,
IH-RECOVERY-STORAGE-1, IH-RECOVERY-FOLD-1 and IH-RECOVERY-RESYNC-1.
A new machine cannot access the previous guest's page cache.

Use the real daemon, runtime and boot bundles.
Keep the same release executable across every boot of each fixture, including recovery.
Run SQLite probe cases separately from the ordinary release cases.
Keep all durable state together on a disposable block device separate from the boot
image and use copies of a closed seed for independent controls and interruptions.
Stop the daemon synchronously at the specified boundary.
An external controller must verify that event, kill the guest without shutdown, sync
or unmount and reattach the device to a fresh guest.
A timeout or other exit fails the run.
Do not edit the state between boots.
Record machine, kernel, filesystem, mount options, block device, cache and flush model,
artifact identities and each observed cut.

## Checkpoint selection

Start with a published counter at zero and send one increment.
Check the [selection table](worker-recovery-vectors.md) at each cut.

| Cut | Observation on reopening |
| --- | --- |
| Intent persisted before requesting commit | Both records survive. Select the predecessor and replay the suffix. |
| Commit reply received before promotion | Both records survive. Select the successor. |
| Promotion renamed before its directory sync | A surviving intent or the complete promoted record must select the successor. |
| Promotion persisted before trimming | Only the successor is published. Do not replay the covered prefix. |

At the rename boundary, observe the published successor at the writer before cutting.
On remount, require either that complete publication or the predecessor with the exact
matching pending successor.
The journal must remain untrimmed and recovery must publish the successor before replay.

For the intent and commit-reply cases, interrupt a second time after the daemon records its choice.
Check the selected token, reference, absolute cut, outbound base and hub delivery
watermark as a unit and compare the unpruned journal across resolution.
Require a count of one after recovery and after another ordinary restart.

## Destination append

Use the [two-vat workload](worker-effect-replay-vectors.md).
Cut after writing the first full destination line before sync or acceptance.
Check the queued batch and first sequence, and report whether the line survived remount.
Require that the first marker is the actual queue head.
The recorder starts at a trimmed journal.
At the cut, exactly one new line must follow its unchanged header.
After remount allow only the uncertain line to change.
Stop recovery again between syncing the recorder journal and its containing directory,
while the hub still owns the queued copy.
Remount again and verify the same complete inputs before continuing recovery.
Compare the qualifying source input at the absolute predecessor cut and the entire
numbered batch observed before hub filtering with an uninterrupted control.
Compare accepted destination sequences and marker bytes independently.
The hub persists before sending the next frame, so the final accepted frame can
remain at the tail of the saved queue.
Require that any such entry match the last accepted bytes and sequence exactly.
Require one increment and exactly the ordered markers `sync`, `job`, `nested` after
recovery and after ordinary restart.

## Interrupt the private heap's journal changes

For IH-RECOVERY-HEAP-1 and IH-RECOVERY-STORAGE-1, use the
[private publication experiment](worker-storage-fault-vectors.md#interrupting-the-private-rollback-journal-experiment)
with normal random reservations and a separate guest probe.
Clone one closed, unpublished seed for the four interruptions.
Use the same worker and bundles for the seed, every cut and every restart.

| Change | Witness in the main database header | Cuts |
| --- | --- | --- |
| WAL to DELETE | Write and read versions both equal one | Before and after main file sync |
| DELETE to WAL | Write and read versions both equal two | Before and after main file sync |

Match the private heap named by the owner's first closing checkpoint request.
Arm the probe while SQLite is executing the selected journal change.
For each case require a successful write of page one at offset zero with the
SQLite signature, the expected versions and a 4 KiB page size.
The earlier fold of the seed WAL cannot serve as evidence of changing to DELETE.
Stop at the next main file sync for that header.
Observe the actual sync flags on entry and require a successful native return
with those flags only for the post-sync case.
Verify that the matching worker is stopped before freezing the daemon.
Interrupt the entire guest without letting the worker return from the probe.
Keep the original records even when the comparison fails.

The consumer must still have no published checkpoint or intent.
Compare its complete journal through remount and startup, including the single
increment that triggered this checkpoint.
Recovery must create a different heap, replay all retained inputs and publish
a new token.
A further boot must recover that token without replay.
Require a count of one on both reads, regardless of the private file's fate.
These observations do not determine whether the original header reached media
or how a physical device behaves on loss of power.

## Inside the SQLite checkpoint

Use an isolated release worker with the
[test VFS](../../../thixotrope-ironhorse-worker/tests/sqlite-fault/sqlite-fault.c).
Keep the probe dormant during seed preparation and recovery.
Arm it only for the owner heap when the consumer requests the selected checkpoint.
Record successful commit frame writes and the selected boundary outside the state disk.
Stop the writer inside the selected operation before returning to SQLite.
Only the published fold below permits the checkpoint reply before the interruption.
Reject missing, early or unrelated observations.

For an incremental update, use the published counter and journal checks above.
Interrupt at the commit frame's VFS sync call in two independent runs.

- Before the underlying sync, the previous or new token can survive.
  Require precisely the matching published record and count after recovery.
- After a successful sync but before returning to SQLite, require the successor.

Require the durable intent on remount and interrupt again at the recovery decision.
Check the selected record, unpruned journal, hub watermark and counts as above.
These cuts bracket the native sync.
Use the [pending flush trials](#wal-sync-with-a-pending-virtual-device-flush) to
exercise interruption inside the guest kernel.

## WAL sync with a pending virtual device flush

For IH-RECOVERY-STORAGE-1, IH-RECOVERY-RESYNC-1 and IH-RECOVERY-REPLAY-1
use separate copies of one closed counter seed on the isolated guest volume.
Run a released control and an interrupted trial with the same SQLite probe.
Do not count a delay before calling SQLite's native sync as an interruption
inside the kernel.

1. Require the published predecessor, reserved successor, journal suffix, increment
   and complete owner WAL commit frame as in the SQLite checkpoint trials.
   Hold the writer before the native sync and the daemon before promotion.
2. Arm a one-shot pause for the state disk's next flush before releasing the writer.
   Identify this trial unambiguously in the control channel.
   Once the virtual device has suspended the request, verify that the same writer is
   inside a sync syscall on the checkpoint WAL and the request is still pending.
   Require guest evidence tying that sync to the outstanding device operation.
   Reject an unrelated flush, an already completed sync or an ambiguous attribution.
3. In the control, release the suspended request and require the native WAL sync
   to return success for that commit frame.
   Stop the guest before SQLite can report checkpoint success to the daemon.
   Require selection of the successor without replay.
4. In the interruption trial, stop the guest without releasing the device request.
   Permit either intact checkpoint on remount.
   Require exactly the replay suffix corresponding to the selected token.
5. In both cases interrupt again after recording the recovery decision and before
   pruning, then reopen twice and require a counter value of one each time.

Keep raw observations for offline checks, including the guest and controller
events, storage configuration and identities of the probe, driver and checker.
These trials leave the host and its caches powered.
They do not interrupt the host kernel or a physical device.

## Fold after journal trimming

Start with a closed published counter at zero and deliver one increment.
Record the owner journal before trimming, including the absolute position of the
increment between the old and proposed cuts.
Observe a request for an in-place checkpoint on that owner's stable database.
Allow SQLite to sync the WAL commit and the worker to reply.
Let the consumer promote the reserved token and trim the journal before disconnecting.

Interrupt during the last connection's fold of the WAL into the main file.
Require a successful commit frame sync, the fold's WAL sync, SQLite's checkpoint
start notification and the first successful aligned main page write in order.
Stop before the main file sync.
Reject a fold that precedes publication or trimming.

At the interruption require the published successor with no pending intent and a
journal whose base and end equal its absolute cut.
Verify the reference, token, outbound base, hub delivery and watermark against the
request, predecessor and published state.
Require the same metadata and trimmed journal on remount.
Resume that exact heap and token with no replay and observe a count of one.
Check a second ordinary restart for direct resume at its then-current published token,
no replay and the same count.
A successful main file write before interruption does not establish which bytes
reached the device or demonstrate a torn page.

### Incomplete main page after trimming

Exercise the same published fold with a separate test VFS mode.
Start with a closed predecessor and retain the raw owner database in the test
driver before launching the daemon.
After the fold WAL sync and checkpoint start, select an existing page beyond
the database header page with changes on both sides of a 512-byte boundary.
This models an incomplete page in units of one logical sector in the test.
A change confined to the database header cannot establish this case.
Allow earlier whole page writes, each to a distinct other page.
Issue only the prefix of the selected page to the underlying file.
Force that injected prefix to storage in the test shim, stop the worker before
SQLite receives the write result and interrupt the guest.
Identify the test-only flush separately from any main file sync by SQLite.

Require the selected offset to belong to the published owner database.
Use the predecessor bytes and the last frame for that page through the synced
WAL commit to reconstruct the expected page independently of the injected write.
Reject a page identical to either complete version.
Check the mixed page and the WAL at the cut and again on a fresh mount before
starting the daemon or opening SQLite.
Require the same published successor and trimmed journal, both restarts without
replay and a count of one as in the whole-page case.
Include negative checks for either intact page, a different offset, wrong frame,
changed WAL, failed prefix flush and missing remount evidence.
Retain the observations for independent verification.

This test constructs a particular partial write on a virtual disk.
It does not characterize which bytes a physical device retains on power loss.

## First publication

Start with an unpublished counter at zero and a durable fixture lookup record.
Retain the complete journal from position zero, including one increment.
Interrupt two independent attempts.

- In the probe build, stop after the first successful main file page write in the
  fold following a successful commit frame sync, before the main file sync.
- In the ordinary build, stop after renaming the closed and synced private heap
  into the snapshot directory, before syncing that directory.

Require no published or proposed record at either interruption.
Record whether the renamed file survived and require fresh bootstrap either way.
Check that the full journal, metadata and hub watermark survive remount unchanged.
Compare every owner frame delivered during startup with the journal in order,
from position zero for a fresh heap and from the selected cut on resume.
Require an empty replay on the final ordinary restart and exactly one increment.
After shutdown require a fresh published checkpoint covering the original suffix
and a trimmed journal.
Require direct resume of that checkpoint and the same count on the next boot.

## Background writeback before interruption

Repeat the first rename and destination append on separate disks using the ordinary
release worker and the same pre-sync boundaries.
This additional trial covers IH-RECOVERY-HEAP-1, IH-RECOVERY-INPUT-1 and
IH-RECOVERY-EFFECT-1.
Keep the immediate interruptions as independent controls that permit either outcome.

For each trial observe the daemon stopped at the boundary in the guest.
Allow Linux background writeback while the daemon stays stopped.
Record the guest's dirty page expiration and writeback intervals and the elapsed
monotonic time.
Wait at least 45 seconds, allowing the fixture's usual 30 seconds for dirty page
expiration and three 5-second writeback intervals.
This delay gives the kernel an opportunity to write and provides no durability guarantee.
Check again that the daemon is stopped and the observed state has not changed.
Do not request a flush, change kernel settings, resume the daemon or modify the disk
between boots.
Kill the guest as in the immediate cases and require the following observations on remount.

- The unpublished heap derived from the requested token still exists, byte for byte.
  Compare its SHA-256 digest at the boundary and before starting the new daemon.
  Apply the [first publication checks](#first-publication), including fresh bootstrap,
  full replay and a new publication distinct from the orphan.
- The recorder's first complete newline-terminated line survives with the original
  journal digest and queue head.
  Repeat the [destination checks](#destination-append), including the second interruption
  after the recovery file sync and before directory sync.
  Compare the resumed source batch and the three destination markers with the control.
  The second interruption gets no writeback delay.

Keep the raw observations so these requirements can be checked again without a VM.
If either file disappears, the corresponding survivor case remains unverified.
The results concern guest writeback while the host remains powered.

## Short destination appends

Use the [journal recovery rules](worker-journal-append-vectors.md#reopen-after-writer-exit)
for IH-RECOVERY-INPUT-1 and IH-RECOVERY-EFFECT-1.
Run the same two-vat program from separate copies of one closed seed, including an
uninterrupted control.
Keep the actual hub, transport, filesystem store and ordinary release worker.
At the first numbered recorder marker, inject either short append before file sync
and acceptance.

| Bytes omitted from the first journal line | Required repair before use |
| --- | --- |
| Final newline only | Retain the complete object and restore the newline. |
| Closing brace and final newline | Discard the incomplete object and retain the original header. |

Stop the daemon after the short write reports failure.
Use the [background writeback procedure](#background-writeback-before-interruption)
and require the exact short bytes on remount.
Derive the expected journal digest independently from the seed base, the control's
first numbered marker and the specified omitted bytes.
Check raw digests, terminal newline, header, absolute positions and parsed markers.
In particular a partial object and an empty suffix have different byte digests.

On first recovery, witness the successful sync of the recorder's replacement file
and its rename over the journal.
Stop immediately after that rename before the parent directory sync.
Require the exact repaired image at the writer.
After the second guest interruption allow either the originally observed short image
or the exact repaired image.
Retain the same numbered hub queue including its head, source journal and checkpoint,
watermark, recorder delivery position and metadata through both interruptions.
Verify the replayed source input and batch against the control before hub filtering.
Require the recovered recorder's complete journal to match the control byte for byte,
including exactly one copy of each of the three markers, before reading the result.
Check both guest results and the ordinary restart as in the destination append trial.

Keep both sets of observations for offline checks.
These tests inject specific short writes and exercise interruption during repair.
They cannot establish which bytes a physical device would tear.

### Survival of a repaired journal

For IH-RECOVERY-INPUT-1 and IH-RECOVERY-EFFECT-1, repeat both
[short destination append trials](#short-destination-appends) on new disks.
Keep the original immediate interruption suite independent.
Require the same control, short image derivation, queue and replay checks
within each suite.

In the additional suite, apply the [background writeback procedure](#background-writeback-before-interruption)
twice, first after the short append and again immediately after the successful
repair rename.
At the second stop the replacement file must already be synced.
The daemon must stay stopped before it can sync the parent directory.
Record and verify a separate wait of at least 45 seconds at each boundary,
with unchanged observed state and a stopped daemon at both ends of each wait.
Do not request a flush or change the guest writeback settings.

On the second remount, before any daemon or store can repair the file again,
require the exact replacement bytes in both cases.
The missing newline must have been restored and the incomplete object removed.
If the old image survives, keep the observations and report the survivor check
as unmet even though that image is valid for ordinary recovery.
A delay cannot guarantee that a rename will persist.
Keep checking the original queue, checkpoint, replay and second restart through
completion, including the exact final destination journal from the control.

Report remaining boundaries in the [storage gap](../holes/worker-recovery-power-loss.md).
These checks do not interrupt the host cache or a physical device.
