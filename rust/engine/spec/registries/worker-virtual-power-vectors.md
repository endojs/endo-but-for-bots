# Interrupt an entire virtual machine

Extend [storage fault coverage](worker-storage-fault-vectors.md#device-power-interruption)
for IH-RECOVERY-INPUT-1, IH-RECOVERY-EFFECT-1, IH-RECOVERY-CUT-1, IH-RECOVERY-REPLAY-1
and IH-RECOVERY-RESYNC-1.
A new machine cannot access the previous guest's page cache.

Use the same release worker, real daemon, runtime and boot bundles throughout.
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

The checkpoint cuts bracket the SQLite transaction.
They cannot establish behavior inside a WAL sync, during a fold or during the first publication.
Report remaining boundaries in the [storage gap](../holes/worker-recovery-power-loss.md).
These checks do not interrupt the host cache or a physical device.
