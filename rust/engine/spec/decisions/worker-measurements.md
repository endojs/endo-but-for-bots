---
id: worker-measurements
kind: decision
status: decided
affects: [IH-RECOVERY-RESERVE-1, IH-RECOVERY-ARRAYS-1, IH-RECOVERY-IDLE-1, IH-RECOVERY-HEAP-1, IH-RECOVERY-FRAME-1, IH-RECOVERY-WAKE-1, IH-RECOVERY-OBJECTS-1]
sources: [ironhorse-baseline]
---

# Measure the work done by the shipping worker at each boundary

## Decision

A change to the cost of processing inbound bytes must be checked against the
hardener installed by the boot bundle.
The peer decodes the bytes and the pipe hardens a frame containing the view.
The [frame checks](../nodes/worker-checkpoint-recovery.md#inbound-frame-hardening)
isolate that operation, including an exhausted name table.
A measurement of the VM's native hardener alone would miss a regression in SES.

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

The [paired array measurement](../registries/worker-device-write-vectors.md#array-writes-on-the-state-volume)
includes the main database fold, consumer journal and filesystem on the same volume.
Measure a single accepted delivery between wake and sleep.
Replaying speculative work is covered separately by the resident comparison.
Keep a control that moves a large unchanged row within the serialized section.
Reserving space can stabilize SQLite record length even when the bytes on many
of its pages have changed.

## Alternatives

Timing only the ready reply rewards moving work to the first delivery.
End-to-end timings capture that cost but cannot distinguish decoding, collection and
storage requests or identify which change would improve them.
Record elapsed time on an ordinary build and read counts in the instrumented build.
Neither a logical read count nor a warm-cache timing establishes device traffic.
