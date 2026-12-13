---
id: worker-measurements
kind: decision
status: decided
affects: [IH-RECOVERY-RESERVE-1, IH-RECOVERY-ARRAYS-1, IH-RECOVERY-INVENTORY-1, IH-RECOVERY-IDLE-1, IH-RECOVERY-HEAP-1, IH-RECOVERY-FRAME-1, IH-RECOVERY-TEXT-1, IH-RECOVERY-WAKE-1, IH-RECOVERY-OBJECTS-1]
sources: [ironhorse-baseline]
---

# Measure the work done by the shipping worker at each boundary

## Decision

The peer decodes the base64 envelope and the pipe uses the boot bundle's SES hardener
on the frame containing the byte view.
The [frame checks](../nodes/worker-checkpoint-recovery.md#inbound-frame-hardening)
measure the hardener's work on preallocated views, including an exhausted name table.
They exercise the SES path that still enumerates keys.

Syrup also decodes text inside the worker before the application sees an argument.
The earlier boot extended a flat string for each decoded code point.
On IronHorse, that copied a growing prefix into a new heap string on each append,
so the sum of the prefix lengths grew quadratically.
Collect decoded pieces and join them once.
The pieces, the array and the final string still require allocation and metered work.
Keep the fallback's byte interpretation and the wire encoding intact.

A paired local probe kept the release worker, peer, durable transport and limits fixed
and changed only the decoder in a temporary copy of the boot bundle.
The earlier boot exhausted its heap at 16 KiB and 23,000 ASCII characters.
The changed boot delivered both sizes and handled three 23,000-character calls to one
vat with small calls interleaved.
A separate comparison ran both fallback decoders in isolated Node contexts.
It matched the exact returned string or error name and message in 4,632 cases,
including mixed-width UTF-8, malformed byte sequences, ArrayBuffers and subviews.
The changed boot still stopped on fuel at 64 KiB in the local probe with the default
crank budget.
IronHorse's dense [array push](../../ironhorse-vm/src/interp/natives/dispatch.rs)
charges for the resulting array length on each append.
Its [item-chunk charge](../../ironhorse-vm/src/interp/natives/array.rs) grows linearly
with that length, so the charges for one push per decoded code point sum quadratically.
The end-to-end probe records fuel exhaustion for the whole delivery and does not
attribute the fuel consumed by individual phases.
These observations cover the tested payloads and artifact versions.

| Local probe artifact | SHA-256 |
| --- | --- |
| Release worker | `0f71b864bf8253bb63e44e384b7e9647d7a7067ab052f2e45d5e508fddfc377c` |
| Worker peer | `8b125af6c464254944a965311cae763c4f5d933513005b70c69f07b4d3f573dd` |
| Earlier boot | `56a9be7ae9a6b119ff43e5960eee325c9a6c8cac4f7ade2ab495c1ed32c58a82` |
| Changed boot | `2832dd3dc3f1cb731432725580298540c21a6f9c0c852b8ade61ea3f287bb3b4` |

Use the actual boot and peer, a fresh vat, and the local durable hub for the
[delivery regression](../../../../packages/thixotrope/test/ironhorse/scenarios.js).
Require both of two sequential 23,000-byte ASCII arguments to return a checked scalar
under the default worker limits.
Also check the exact decoded value of mixed-width Unicode with a scalar reply.
For timing, measure checked scalar replies at several sizes and separate cold boot,
first delivery and subsequent deliveries.
Record worker and bundle identities so an older pinned runtime cannot be mistaken
for the build under test.

Count whole-file copies, hashes and worker starts across five complete cycles.
A legacy cycle can copy twice, once on sleep and once on wake.
Keep idle wakes separate from scalar changes.
The [first Tokyo run](../../targets/native/evidence/tokyo-checkpoints.json) and
[December 14 rerun](../../targets/native/evidence/tokyo-checkpoints-57f2953a1.json) use
one retained buffer and a counter for the host protocol timing.
The rerun also reports first publication, final-byte edit and default-limit text delivery.
The [offline checks](../../targets/native/test_tokyo_checkpoints.py) recompute protocol
medians and logical copy totals and check the recorded sparse and text results.
Repeat the benchmark on the changed executable whenever the open sequence changes.
Include the directory sync on an idle wake.
Do not infer production savings, physical writes or crash behavior from these samples.

For wake and sleep, count SQLite read requests from the worker on either side of
readiness and through close.
Keep a separate eager comparison on the same checkpoint.
A large buffer exercises sparse access to byte extents.
A chain of objects exercises tracing of live references.
Adding an array that points at each object also exercises validation of restored
array entries.
The [wake checks](../registries/worker-wake-vectors.md) report these shapes separately.
Keep full validation and collection enabled even when they dominate a measurement.
A zero-byte read count in one phase may mean that a previous phase read everything.
Count [manifest queries](../registries/worker-wake-vectors.md#manifest-lookups)
separately from point reads and file traffic, before readiness and during the first delivery.
Reuse validation for point reads while the same exclusive connection holds unchanged state.
Invalidate it before every write attempt and check the predecessor in the transaction.

Measure [guest block writes](../registries/worker-device-write-vectors.md) separately
on the worker state volume.
Count a whole cycle so that both restore and publication enter the comparison.
Repeat unchanged wakes independently of dirty sleeps and keep both quiet controls.
An interval with the worker asleep and one with a resident worker can reveal writes
that a count of checkpoints would miss.

A resident worker can handle deliveries without a new wake.
The [daemon comparison](../registries/worker-device-write-vectors.md#daemon-and-hub-activity)
therefore records worker activity, store submissions and guest block counters together.
Measure host inspection separately from querying the guest through the hub.
Releasing answers can cause a protocol delivery after an application call has finished.
Count these releases in the journal to distinguish background work from quiet intervals.
Measure [control socket writes](../registries/worker-status-write-vectors.md)
separately from local cached inspection and attribute hub saves separately from volume writes.
Reuse one control connection for the four status calls in a passive window, preserving
the two requests that bracket each file metadata lookup.

Use the lifetime of each transport for [per-worker timings](../registries/worker-device-write-vectors.md#per-worker-timings).
Two workers can share a label and even the displayed prefix of their identifiers.
The transport knows whether an input came from the journal during wake or arrived
while running, and whether a snapshot was requested for sleep.
It also sees clean sleeps that take no snapshot.
Keep the daemon-wide engine totals available independently.
A per-delivery log would add writes to the interval we want to measure.

The [outbound batch comparison](../registries/worker-device-write-vectors.md#outbound-batches-and-saved-arrays)
pairs actual peer deliveries with a continuously resident control.
The trusted drain swaps in a new queue after the worker's scheduled collection.
Separate this temporary allocation from changes to guest data by keeping a large
retained array unchanged across empty and populated drains.
Check the complete persisted meter and raw output before comparing storage work.
For [incremental Array encoding](../registries/worker-array-encoding-vectors.md),
measure item copying, encoding, and SQLite submission separately from drain allocation
and disk traffic.
Borrow live items and submit the existing validated update buffers.
Compare canonical bytes and digests with a full snapshot and verify recovery and retry
after a failed write.

The [paired array measurement](../registries/worker-device-write-vectors.md#array-writes-on-the-state-volume)
includes the main database fold, consumer journal and filesystem on the same volume.
Measure a single accepted delivery between wake and sleep.
Replaying speculative work is covered separately by the resident comparison.
Keep a control that moves a large unchanged row within the serialized section.
Reserving space can stabilize SQLite record length even when the bytes on many
of its pages have changed.
Measure [row movement in a workspace edit](../registries/worker-device-write-vectors.md#interpreting-array-shifts-in-application-traffic)
separately from the deliberately shifted control.
Report the volume of unchanged bytes moved and whether the section falls in the reserve band
before drawing conclusions about reuse.

For [workspace inventory startup](../registries/worker-device-write-vectors.md#workspace-inventory),
send bounded pieces of the factory source in one evaluation, keeping surrogate pairs intact.
Join and evaluate the source only when the inventory is absent.
Verify the existing inventory's identity and entries across restart.
Compare deliveries, temporary decoding data, persisted chunk arena size, and sleep writeback
on the same fixture with the same worker and bundles.
The [recorded comparison](../../targets/native/device-writes.md#workspace-inventory)
used the earlier prefix-copying decoder.
It kept workspace deliveries at 18 and reduced the resulting workspace heap from
80,678,912 to 12,652,544 bytes.
Keep the split for compatibility with older boots.
Measure first-sleep storage again on a boot with the updated decoder before
attributing any saving to the split.
Keep the existing journal, boot identity, and SQLite publication path.

## Alternatives

Timing only the ready reply rewards moving work to the first delivery.
End-to-end timings capture that cost but cannot distinguish decoding, collection and
storage requests or identify which change would improve them.
Record elapsed time on an ordinary build and read counts in the instrumented build.
Neither a logical read count nor a warm-cache timing establishes device traffic.
