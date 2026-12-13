# Measuring writes on the worker state volume

[IH-RECOVERY-HEAP-1](../nodes/worker-checkpoint-recovery.md) governs the
copies, hashes and publication work performed on wake and sleep.
Measure guest block writes independently of these operations and the
[SQLite read and row counters](worker-wake-vectors.md).
A skipped snapshot does not imply zero filesystem activity.

## Setup

Use a disposable Linux guest with a read-only boot image, temporary files and
observations outside the measured disk, and a separate journaled ext4 state disk.
Verify the mounted device and record its mount options and cache model.
Use the same release worker, counting guest program, filesystem store and durable
transport throughout.
Compare the normal incremental protocol with the legacy protocol selected by hiding
the lock helper's incremental capability, as in the host benchmark.
This also changes restore mode, so report the comparison as end to end.

Use separate state directories for each workload at 16 and 100 MiB.
Start with a nonzero guest counter, an explicitly published heap at input cut one
and no pending intent.
Exclude fixture creation, the initial checkpoint, final verification and removal.
Run a no-operation control with the same measurement barriers.
Keep the transport either asleep or awake without an input for 25 seconds each.
The duration matches the reported idle observation interval.
These controls measure one transport in isolation, without the rest of a production service.

## Active cases

Measure five complete cycles in each case, starting and ending asleep.
Use the same sample count as the host benchmark.

- Wake and sleep without a delivery.
- Wake, deliver one scalar increment, wait for its reply and sleep.
- Wake, change one interior byte of a retained buffer, wait for its reply and sleep.
  Exercise separated offsets and verify their values and untouched neighbors.

Count heap copies and hashes, data worker launches, checkpoint requests and metadata
and journal writes inside each window.
The incremental protocol must perform no whole-heap copy or hash, start one worker
per wake, skip clean checkpoints and publish one checkpoint per dirty sleep.
Both quiet cases must have zero such operations.
The legacy control must exercise the actual copy path.
Check the published journal position and drained suffix.
After measuring, verify the persisted counter and buffer in a new worker.
An idle resident must first sleep outside the measurement window.

## Accounting

Read the state device's [Linux block counters](https://docs.kernel.org/block/stat.html)
after flushing its filesystem at both ends of the window.
Retain raw counts for each sample, including completed write requests, sectors written
and flush requests.
Field seven counts sectors of 512 bytes regardless of the filesystem block size.
Reject a missing, reset or inconsistent counter and a missing case.
A flush alone can advance both the request and flush counts without changing sectors.
Require a completed write for positive sectors, and positive sectors for each dirty cycle.
Report completed writes including filesystem metadata, journal and WAL traffic.
Keep the control observations visible without subtracting them.
Use total bytes over the five complete cycles for each paired comparison.
Require the incremental path to write less than the legacy path on each active workload.
Keep valid samples and their totals in the report even if the comparison fails.
Preserve the raw observations for diagnosis if the checker rejects a completed run.
Require the full quiet interval but do not impose a speed threshold.
These counts cannot establish physical device traffic, production write rates or
the cause of idle writes elsewhere in a service.
