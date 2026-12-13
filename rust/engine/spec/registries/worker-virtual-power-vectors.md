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
| Promotion persisted before trimming | Only the successor is published. Do not replay the covered prefix. |

For each pending intent, interrupt a second time after the daemon records its choice.
Check the selected token, reference, absolute cut, outbound base and hub delivery
watermark as a unit and compare the unpruned journal across resolution.
Require a count of one after recovery and after another ordinary restart.

## Destination append

Use the [two-vat workload](worker-effect-replay-vectors.md).
Cut after writing the first full destination line before sync or acceptance.
Check the queued batch and first sequence, and report whether the line survived remount.
Compare accepted sequences and marker bytes with an uninterrupted control.
Require one increment and exactly the ordered markers `sync`, `job`, `nested` after
recovery and after ordinary restart.

The checkpoint cuts bracket the SQLite transaction.
They cannot establish behavior inside a WAL sync, during a fold or before directory sync.
Report remaining boundaries in the [storage gap](../holes/worker-recovery-power-loss.md).
These checks do not interrupt the host cache or a physical device.
