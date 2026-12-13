---
affects:
  - IH-RECOVERY-ARRAYS-1
  - IH-RECOVERY-EDGES-1
  - IH-RECOVERY-HEAP-1
  - IH-RECOVERY-IDLE-1
  - IH-RECOVERY-INVENTORY-1
  - IH-RECOVERY-OPEN-1
  - IH-RECOVERY-RESERVE-1
  - IH-RECOVERY-STORAGE-1
---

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
For both the host benchmark and the device workload, record each completed
heap copy as a phase (`wake` or `snapshot`) and a logical source length.
Count bytes in the existing whole-file hash stream under exclusive ownership.
Match the exact source and credit it only after the copy succeeds.
Do not read the file again or multiply the initial heap size by the operation count.
A rename, a WAL write and a SQLite row submission are not file copies.

Report an ordered `heapCopySamples` array of `{ phase, bytes }` records, with
byte counts as decimal strings.
Use an empty array for incremental and quiet cases.
On legacy active workloads require five pairs and a matching hash for each copy.
The host scalar loop starts awake and snapshots before its next wake.
Each device cycle starts asleep, wakes and then snapshots.
Each copy must cover at least the retained payload.
A wake that follows a snapshot must copy exactly that published length.
The first device wake must copy the initial published length.
Keep these logical lengths separate from guest block or physical write counts.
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

## Daemon and hub activity

For [IH-RECOVERY-IDLE-1](../nodes/worker-checkpoint-recovery.md), use a separate
guest with the same state volume controls and measurement barriers.
Run this checkout's real daemon, hub, filesystem store, both boot bundles and
ordinary release worker in incremental mode.
Publish a caller vat backed by a counter in a second vat.
Set the counter to one and make both checkpoints durable before measuring.
Disable automatic sleep and periodic snapshots to control the transitions.
Keep setup, restart and final verification outside the measured windows.

Measure each of the following separately in order.

1. A no-operation control with both workers asleep.
2. A 25-second interval starting with both workers asleep and no new application requests.
   Allow a background delivery to wake a worker and count each such start.
   After recording the interval, put any awakened workers back to sleep and verify
   both published checkpoints outside the next sample.
3. Five calls to the daemon's worker inspection used for supervisor status.
   Require the same two sleeping workers and unchanged journal positions and tokens.
4. One call through the guest to read the counter.
   Require both workers to start and the call to return one.
5. A 25-second interval with both workers resident and no new application requests.
6. Five sequential calls through the resident guest to read the counter.
   Require five answers of one and zero new worker starts.
7. Explicitly put both workers to sleep and observe the dirty checkpoints.
   Require the same two heap references, advanced tokens and input cuts, no pending
   intent and empty remaining journals.
   Restart and verify that the published caller still returns one.

Record raw guest disk counters, elapsed time and the number of workers awake before
and after each window.
Count starts, deliveries and snapshot requests using the supervisor's engine
instrumentation.
Also count completed store writes and UTF-8 bytes submitted for the hub, worker
journals, worker metadata and all other store files.
Count durable journal appends separately from rewrites.
Decode the outer Syrup selector to count `op:gc-answers` messages among those appends.
After a guest answer, drain both active transport queues before ending the sample.
Require positive sector deltas for both guest read samples and the final dirty sleep.

A quiet observation requires no starts, deliveries or snapshots.
A period without application requests may still include protocol deliveries.
In both 25-second intervals, match the delivery count to journal appends and permit
no snapshots.
Do not require the host collector to run at any particular time.
Report any such activity separately from inspection and the no-operation control.
Record any storage traffic even in the absence of these operations.
Use the guest reads as positive controls for deliveries, hub writes and journal appends.
Keep the per-window observations even if a comparison fails.
Never equate payload bytes with filesystem writes.

These cases measure the local daemon and its inspection API.
They exclude the supervisor socket, deployment watcher, application services and
unrelated processes.
A host inspection and an application-level idle probe need not follow the same path.

## Reopening a closed heap

Check [IH-RECOVERY-OPEN-1](../nodes/worker-checkpoint-recovery.md) on a file with
committed data in WAL mode after a successful close.
Inspect the directory before opening and while the store is live.
The index must stay private, the token must match, another writer must be excluded
and a later commit must still be readable after close.
Repeat the paired device trials and the interrupted WAL and fold cases.
Record any remaining block writes on a clean wake.

## Hub state and resident reads

Extend the [daemon comparison](#daemon-and-hub-activity) for IH-RECOVERY-IDLE-1.
Use three disposable copies of one closed local fixture, outside measured intervals.
Keep its published caller and counter and vary only the number of extra publication
names for an existing live reference.
Use 0, 128 and 2,048 extra names of one fixed length.
The two nonzero cases differ by a factor of sixteen to separate a small table
from one that spans many filesystem blocks.
These are test sizes without any production limit or throughput target.

For each case, restore and warm the same caller, then measure five resident reads.
Check all five answers, drain both queues, and reject comparisons with starts,
checkpoints or unequal delivery, journal append, answer release or hub write counts.
Require the same extra names and reference values before and after the sample
and after restarting the daemon.
Verify a read through the original published name after restart.
Record the additional serialized publication bytes, hub file sizes, store submissions
and disk counters separately.
Distinguish bytes repeated by the local whole-file store from guest block traffic.
Keep all observations if the workloads fail to match.

## Page references

For [IH-RECOVERY-EDGES-1](../nodes/worker-checkpoint-recovery.md), distinguish a
modified slot page from a change to its references to other pages.
Derive sorted, distinct target pages from the records, excluding null and self links.
Count actual mutations of the summary and reverse index tables independently from
the slot page writes and guest block counters.

- Checkpoint a guest scalar change on a previously published heap.
  Witness a written page with unchanged, nonempty targets and require no changes to
  that page's summary or reverse rows.
  Reopen, read the new value and check the stored reference graph.
- Change a target while keeping the same target count, then drop all targets.
  Check exact reverse lookups and the absence of old pairs.
  Include a newly inserted empty summary and remove any rows for a discarded source.
- Exercise a missing or stale index epoch on open, then checkpoint and reopen.
  Check query parity before allowing that epoch to stand for the new checkpoint.
- Force an error after index maintenance and verify the prior token, epoch, summaries
  and reverse lookups survive.
  A successful retry must install the new state together.

Compare scalar and byte edits with the same worker workload and device barriers
used above.
Report work in the database separately from device bytes.
Do not assume that eliminating a row update saves a disk page.

## Outbound batches and saved arrays

For [IH-RECOVERY-ARRAYS-1](../nodes/worker-checkpoint-recovery.md), use the release
worker, both production boot bundles and a real peer.
Keep an unrelated array of 100,000 entries in the guest across a closed seed
checkpoint and four subsequent deliveries, matching the scale of the
[object study](worker-wake-vectors.md#cost-of-opening-a-linked-object-graph).
Run separate cases for empty batches, several distinguishable ordered frames
per delivery and alternating empty and populated batches.
Record the actual inputs and outputs, including protocol traffic.
Verify that each input ran even if no answer was requested.

- On the supervised path, checkpoint and sleep after each input.
  Record the reserved token's publication, journal cut and outbound position.
  Replay uncommitted input from the predecessor and compare the original and
  replayed frames and sequence numbers before discarding duplicates.
  Restart and verify the guest counter and retained contents.
- Use one disposable copy of each closed seed outside the measured workload
  to run a resident control with the same worker, profile, limits and inputs.
  Checkpoint at the same cuts without stopping between them.
  Compare ordered outbound bytes and the complete saved meter at each cut.
  Random commit tokens may differ between runs.
- Compare the array section's length and digest with the preceding cut.
  Record WAL length before close on a freshly reopened heap for each input.
  Report the first cycle and later cycles separately.
  A changed section can include temporary arrays created by the peer or drain.
  Its length alone cannot establish which array changed or how many disk blocks
  were written.

Keep the closed seed copies confined to the control.
Never add copies, a modified peer or an extra collection to the measured worker path.

## Array record capacity

For [IH-RECOVERY-RESERVE-1](../nodes/worker-checkpoint-recovery.md), check the
[physical record layout](../decisions/worker-publication.md#sqlite-space-for-changing-array-lengths)
on a fresh store and a store with only the original three section columns.

- Open the old store and verify that no column was added.
  Abort the first qualifying commit at the manifest write.
  After rollback check the schema, section bytes, digest and previous manifest.
  Retry and verify the committed guest state after reopening.
- Keep a large array stable and alternate short trailing records.
  Check equal-size replacement, growth and shrinkage inside the capacity window.
  Exceed the window, verify the new allocation and then return to a small payload.
  Exercise a writer that names only the original columns and check its result
  through the current store.
- Measure the original and reserved writes on separate file-backed databases.
  Begin each measurement with a closed checkpoint and no WAL.
  Compare the same logical edit, including the digest, before the writer closes.
  Require fewer WAL bytes for the aligned in-window resize without an exact page
  count or a timing threshold.
- Repeat the [real peer workloads](#outbound-batches-and-saved-arrays).
  Check the alternating case against the prior build and distinguish section
  submissions from WAL length.
  Keep the guest's array contents, output order, replay and meter checks intact.

## Array writes on the state volume

For [IH-RECOVERY-RESERVE-1](../nodes/worker-checkpoint-recovery.md), boot one
Linux guest for each of two ordinary release workers built with the same toolchain.
Use the writer just before the reserve change as the baseline.
Use the same read-only system image, peer, boot bundles, limits and guest driver.
Give each boot a fresh ext4 state disk with the [measurement barriers](#accounting).
Check worker and bundle identities against the staged artifacts.
Retain a no-operation sample and report its writes without subtracting them.

Use the [outbound batch fixture](#outbound-batches-and-saved-arrays) with 100,000
retained entries and four deliveries per case.
Exclude setup, seed publication, verification calls and cleanup from samples.
Use no seed copies, extra replay or observer triggers in the guest.
Start each sample asleep before sending the input.
Require exactly one worker start and one delivery attempt in each sample.
Count attempts before awaiting completion so a retry cannot pass as one delivery.
End asleep after the checkpoint is published, the journal trimmed and the database
closed with no remaining WAL.
Record the WAL length before close separately from the guest block counters.
Require positive writes for every dirty cycle.

- Measure empty, three-frame and alternating zero and three-frame batches with
  the large row at its original offset.
- Repeat the alternating workload while growing and shrinking a smaller array
  ahead of the retained row.
  Verify an actual offset change on each transition and unchanged retained row
  contents throughout, including its owner.
  Do not infer a shift from the total section length.
- Require matching inputs, ordered frame bytes and sequence numbers, cuts,
  outbound positions, saved meter bytes and canonical array payloads between
  the two builds at corresponding points.
  Each build must advance its own tokens and recover the counter and all entries.
- Report the first delivery separately from later cycles.
  Require fewer total guest bytes over the four aligned alternating deliveries.
  Report all other cases, including any increased writes, without assuming a
  reduction when the payload moves.
  Preserve the measurements when the comparison fails.

The disk counts include the worker and durable transport on an isolated volume.
They cannot establish the total write rate of a deployed service.

## Per-worker timings

For [IH-RECOVERY-IDLE-1](../nodes/worker-checkpoint-recovery.md), include a
`timings` object in each row returned by worker inspection and supervisor status.
Each field is a pair of `count` and `milliseconds` numbers, initially zero.
Use the host's monotonic clock and update both values together when the operation
settles, including a failed attempt.
Each retry is a new attempt.
Do not include time waiting for the transport queue.

| Field | Interval |
| --- | --- |
| `coldStart` | Engine start with no snapshot, before the init message |
| `restore` | Engine start with a snapshot, before journal recovery |
| `init` | Delivery of the peer initialization message |
| `replay` | Each journal frame delivered during wake, including a new frame that caused the wake |
| `live` | Each frame delivered directly to a running worker |
| `checkpoint` | Worker snapshot call while staying awake |
| `sleepSnapshot` | Worker snapshot call for sleep |
| `sleep` | Sleep of an awake worker through checkpoint, publication and termination, or failure |

A sleep includes any sleep snapshot.
Do not add these durations together.
A clean incremental sleep counts once even when no snapshot is needed.
An already sleeping worker does no work on another sleep request.
Likewise, waking a resident does not start a worker.
Inspecting status never resets the counts or changes a previous observation.

Use a controlled clock to check exact elapsed time, failed attempts, clean sleep,
cadence, replay and independent worker lifetimes.
Keep the existing aggregate engine metrics unchanged.
On the [two-vat guest workload](#daemon-and-hub-activity), capture each worker's
timings before and after each window outside the device barriers.
Require both full IDs, no counter resets and no elapsed time without a settled attempt.
Reconcile start, delivery and snapshot counts with the independent engine totals.
Check that inspections do no work, resident reads use both workers, and explicit
sleep closes each worker once.
Do not apply a speed threshold or compare durations measured by different wrappers.

## Passive service windows

For IH-RECOVERY-IDLE-1, measure an already running Linux supervisor from outside
its service cgroup using the same local status request as the CLI.
Use one [connection per window](worker-status-write-vectors.md#connection-lifetime-in-the-passive-sampler).
Read cached status, kernel accounting and optional published file metadata.
Do not send guest requests, initiate a checkpoint, flush the filesystem, or open
individual heaps to take the sample.
Keep the raw window on stdout and direct it off the measured volume.

- Match one boot, supervisor PID and process start time, control listener, cgroup
  identity, state volume and deployment revision throughout the window.
  Record all cgroup v2 devices by major and minor, with write bytes for each.
  Record the mounted state device's written sectors independently.
  Compare the same set of devices across the window and reject a reset, missing
  counter or missing generation.
  Use exact integers for kernel counters.
  Keep sampling times and the requested observation duration.
- Enclose the two kernel samples between two status observations.
  The counts are cumulative and the observations are sequential.
  Never assign individual device writes to a worker based on timing alone.
  Preserve worker IDs, awake state, journal length, daemon totals and per-worker
  timings when present.
  Exclude guest payloads, labels, heap references and checkpoint tokens.
- Report a worker as `pending` from submission of an operation to its transport queue
  through settlement, including while queued behind another operation.
  Include outstanding retry waits and a detached worker still terminating.
  Clear the queue count on rejection as well as success.
  Inspecting this state must leave execution ordering, retry and idle timers unchanged.
- On the filesystem store, inspection uses the journal end already acknowledged
  under this lease.
  A failed append or trim can leave a repair outstanding before another transport
  operation begins.
  Report that worker as pending without performing recovery during inspection.
  Keep [repair before use](worker-journal-append-vectors.md) mandatory for normal
  journal reads, replay, length decisions and appends.
  A trim leaves the absolute end unchanged.
  A changed end with only snapshot or sleep attempts cannot establish a settled
  comparison.
- Separate windows with no observed worker activity, clean sleeps, sleeps with a
  final snapshot, resident deliveries, starts and mixed work.
  Do not report a settled window across an outstanding operation, an unexplained
  change of state, an inconsistent count, or a change of workers.
  Older supervisors without sufficient detail can provide aggregate observations
  only.
  Count attempts, including failures.
  Do not call a snapshot attempt a successful publication.
- Check the comparison against reordered devices, counters beyond 53 bits,
  restarts, counter resets, new workers, incomplete telemetry and work in progress.
  Exercise actual supervisor status on an isolated daemon and check that the
  observer itself requests no starts, deliveries or snapshots.
  An interval without observed worker work can include delayed writeback and
  activity from other writers.
  Measure per-file traffic independently before attributing the bytes.

### Published heap size and elapsed time

For IH-RECOVERY-IDLE-1, optionally capture the logical byte length of the published
SQLite main file of a sleeping worker.
Use file metadata only.
Bracket the lookup with cached status queries and use the inner status endpoints
for the kernel window.
Require a unique worker, stable snapshot reference, journal end and timings,
no outstanding operation or publication, and a regular nonempty file with no
journal, WAL or shared-memory sidecar.
Use only a canonical store reference to locate the file and omit that reference
from the report.
Omit the size if evidence is unavailable or changes during sampling.
Encode the length as a positive decimal string in `heapBytes`.
Older samples without sizes must still compare as before.

Report `workerHeapTimings` only for settled, reconciled observations.
For each worker, pair one restore with the preceding sleeping size and one sleep
with the resulting sleeping size.
Skip ambiguous transitions, repeated attempts and cold starts.
Exclude a competing cadence checkpoint from the sleep comparison.
Report replay separately and keep the optional sleep snapshot duration inside
the total sleep duration.
Neither measure is a per-worker device byte count or proof of publication.
Never divide a total across several attempts or infer a missing size.

Check the pairing on a fresh guest with the default idle policy.
Wait for cached status to show that every worker has slept and published.
Begin and end with quiet controls and require no activity between windows.
In a separate trial from the passive sleep comparison, have the guest controller
submit one arithmetic expression to the default workspace during the wake window.
Check the answer, a single restore and exactly one new journal entry.
The transport appends before waking, so replay delivers that request once.
Require no second delivery through the live path.
Check that worker's automatic sleep and final snapshot in the following window.
Require unchanged sizes across quiet intervals, with no other worker activity.
Measure before shutdown and retain raw observations for independent recomputation.
In the separate first sleep file trial, cross-check any sleeping sizes from the
final quiet window against the closed files by worker ID.
Keep older observations without sizes usable.

### Supervisor sleep comparison

On a disposable Linux volume start the regular supervisor and its workers in a
dedicated service cgroup with I/O accounting enabled.
Use the same control socket, daemon generation and devices for all observations.
Start with a short control window to check the observer.
Then take three consecutive windows of 20 seconds each.
This spans the default 30-second idle delay and leaves a full window after it
for workers that had no further activity.
Keep supervisor startup and shutdown outside the samples.
Do not drive a guest to force the desired transitions.

Verify unchanged worker identities, monotonic counters and no overlapping windows.
Report activity between windows separately from activity inside them.
Do not count a gap between status queries as observed quiet time.
Keep all raw windows, including those with late protocol activity.
Only compare a window containing final snapshot attempts and no other work with
an equal-duration window of no observed worker activity when both occur.
A missing comparison is an observation about this run, never evidence for a
zero-cost sleep.

### File activity during first sleep

For IH-RECOVERY-IDLE-1 and IH-RECOVERY-HEAP-1, repeat the supervisor sleep
comparison on a fresh, isolated Linux volume with filesystem tracing enabled.
Keep the same supervisor, worker, control commands and automatic sleep policy.
Collect the trace outside the measured volume and omit file contents.
Run this separately from the uninstrumented comparison.
Tracing can change scheduling.
Keep the quiet one-second control, but allow twelve seconds for startup
deliveries to settle before sampling.
Take a second, two-second resident sample, then two 30-second windows.
In calibration, early and late sleepers straddled a sample boundary about
22 seconds after readiness.
Use the full idle delay as the length of each comparison window so a single
sample can cover both groups.
Require all five first sleeps in the first long window and quiet in the second.
Retain the original cadence for the untraced run.

- Inventory the private databases and their WALs by system device and inode
  before the first window.
  Require one distinct pair per awake worker and no previously published heaps.
  Observe the same main file identities under the snapshot directory after the
  first sleep, with no private WAL remaining.
  Report file lengths separately from writes.
- Count work on the state filesystem by inode.
  Attribute writes only within a proven file lifetime.
  An inode can be reused after unlink and a rename can preserve it.
  Never charge a later use of a WAL inode to the deleted WAL.
  Keep unmatched operations separate and reject a trace with lost events,
  ambiguous identities or incomplete coverage of the measured windows.
- Distinguish writes of the log, writes of the main database and other files.
  Report what the kernel actually counted and its units.
  Do not infer total file traffic from growth or count the same bytes again at
  the application, filesystem and block layers.
  Compare the trace with the independent service and volume counters and report
  gaps in timing and attribution explicitly.
- Require a window of first sleep snapshot attempts with no starts or deliveries,
  the same workers asleep afterwards and an equal-duration quiet comparison.
  Check the saved observations offline against their capture configuration,
  active observer, file identities and worker activity.
  A failure to isolate those conditions must not qualify as a comparison.

The fixture can identify a source of writes on this guest.
It cannot establish the breakdown on a deployment or justify changing durability
or crash recovery guarantees.

After the last window, freeze the entire supervisor cgroup and wait for confirmation.
Require closed published files, no sidecars and unchanged inodes and lengths
throughout the read-only inspection.
Thaw the supervisor and stop it cleanly afterwards.
Shutdown can send additional messages to the control worker and grow its heap.
Exclude this from first sleep.
Match each original worker ID to its own published file using the worker's
snapshot record and the observed rename identity.
Record no token, reference, path or application data.
Use stable categories for known fixture roles only.
Account separately for space occupied by each SQLite table and index, unallocated
database pages, and any remaining space.
This is a read-only space measurement on the disposable guest.
A large table need not have generated the same number of writes.
For each interval, report the signed differences between the page equivalent at
writeback result time and the observed byte counts.
Keep service and volume differences separate and do not assume they are overhead.

Distinguish space allocated by SQLite from reusable space within the VM.
Count ordinary chunk blocks and explicitly reusable spans, headers included,
by walking the stored length words in order while the supervisor is frozen.
Account for every byte in the logical arena, including headers split across extents.
Reject truncated chains, missing extents and impossible span lengths.
An ordinary block can be unreachable and a reusable span can contain old bytes.
Neither count by itself measures live JavaScript data or zero-filled pages.

### Workspace inventory

For IH-RECOVERY-INVENTORY-1 compare two fresh supervisor runs of the
[file activity fixture](#file-activity-during-first-sleep).
Use the same release worker, kernel, observer, boot and peer bundles, workspace
factory and state volume configuration.
Record hashes of the affected sources.
The control sends the factory as part of one long expression.
In the candidate, bound the individual strings the guest decoder processes
while keeping one call and the same factory.
The boot in the recorded comparison constructed each prefix as it decoded the
string, so temporary allocations could raise the persisted arena length even
after collection.
Keep the source split for retained boots with that decoder.

- Require identical source after reassembly, including a surrogate pair spanning
  a proposed cut, and check empty, exact-boundary and partial final pieces.
  Use only well-formed strings in this fixture.
- On first open, initialize the inventory in the workspace's own compartment.
  On later opens keep its identity and entries without evaluating the factory again.
  Preserve the existing behavior for a null or undefined inventory.
  Confirm retained entries across an ordinary supervisor restart.
- On a boot that copies decoded prefixes, require fewer bytes in the workspace
  chunk arena and SQLite file, fewer main and WAL writeback pages in aggregate,
  and fewer volume bytes in the first sleep window.
  Measure these counters separately on a boot that joins decoded pieces.
  Compare absolute workspace live delivery counts through first sleep.
  Record any change in cumulative delivery time and snapshot time separately.
  Timing is diagnostic and includes scheduling noise.
  Different inputs can consume different fuel and produce different heap bytes.
  Each run must still support replay of its own journal without changing any
  previously committed input.

### Comparing first publication strategies

For IH-RECOVERY-HEAP-1 and IH-RECOVERY-STORAGE-1, distinguish work on a fresh
private heap from work on a published heap.
The [first sleep comparison](#file-activity-during-first-sleep) measures writes
both to the main file and to the WAL on initial publication.
A candidate that changes how SQLite journals this one transaction must meet
the same [publication rule](../decisions/worker-publication.md) as the control.

- Measure from the first accepted closing checkpoint request through last
  close and publication, including any change of journal mode in either direction.
  Count successful SQLite writes and sync calls separately for the main file,
  WAL, rollback journal and other files.
  Check final sidecar state after close, even if SQL reported success.
  Count the full seed cost separately so work moved earlier remains visible.
- Use separate fresh directories for each pinned executable.
  Verify the actual journal mode and synchronization settings.
  Keep ordinary resume, standalone use, a first checkpoint that stays open and
  all subsequent commits on their existing paths.
  Reject a transition that loses the exclusive writer or weakens synchronization.
- A refused transition, write, sync, close or sidecar inspection must leave the
  complete input journal available without publishing an unverified file.
  Exercise recovery before and after each transition and the first stable rename.
  Require the same token, state and ordered effects as a control for the same
  inputs and token source.
  Reopen a successful closed main file alone, without relying on sidecars.
  Verify compatibility with the existing reader independently of runtime pinning.
- Compare actual sleep and restart latencies, sync counts and state volume bytes
  with the regular worker and the same programs and inputs.
  A reduction in SQLite write calls or bytes alone is insufficient to select
  a production strategy.

Use a disposable build to try a rollback journal for the private closing
transaction, restoring WAL before close.
Keep the normal executable as an independent reader and a timing control.
Run the byte and sync counters on separately linked copies of each executable.
Split their logs at ready and at close, and reject failed or missing operations.
A first checkpoint that stays open followed by a closing checkpoint must keep
the same WAL behavior in both builds.

For the worker comparison, retain a 16 MiB byte array and change its last
byte in a delivery before closing.
Check ordered effects before publication and after resuming the main file
alone, including an independent reopen by the control.
Check the stored token against each worker's own reservation.
Random reservations from different runs need not match.
Time uninstrumented trials in alternating order.
Separate boot, closing publication through directory sync, restart to ready
and the first delivery after restart.
Keep these observations separate from the five-worker service volume test,
which includes the consumer's publication work.

For a guest comparison, retain the regular file test's requirement for
writeback from every WAL in the control.
A rollback journal can leave the original WAL with only the seed and no new
pages to write back during sleep.
Keep the original verdict visible and assess that experiment separately.
Verify the same five main files, seed lengths, removal of all original WALs,
positive writeback for every main file and no more than the original seed
page count written back for each WAL.
Attribute journal traffic only via the VFS or count it within volume totals.
Reject mixed activity in the sleep window, check the preceding windows and
gaps for deliveries, and report different input counts across boots.
Use separate guest boots with only worker and resulting system image hashes
changed among the pinned inputs.

### Interpreting array shifts in application traffic

For IH-RECOVERY-ARRAYS-1 and IH-RECOVERY-RESERVE-1, compare consecutive closed
checkpoints of one worker during normal application work.
A single stored section length only bounds the size of its rows.
Use the same stable heap reference and worker ID, different verified tokens
and increasing input positions.
Require no pending work or sidecars and unchanged worker status across each
read-only observation.
Check the stored section digest and parse complete rows before comparing offsets.

Report identical row bytes at the same owner with and without an offset change,
the distribution of shifts and total bytes moved.
Keep changed, new and missing rows separate.
An owner number can be reused, so equal observed rows do not prove continuous
object identity.
Count sections in the reserve size band separately and keep actual writes
separate from estimated movement.
Compare representative traffic with the deliberately shifted synthetic fixture
before choosing a layout change.

Use the [single workspace trial](#published-heap-size-and-elapsed-time) with an
inventory edit instead of arithmetic.
Store one number and read it back in the same evaluation.
Verify that the value survives a fresh wake after the last measured window.
Take the first observation between the initial quiet control and the wake window,
and the second between automatic sleep and the final quiet control.
Freeze the disposable supervisor's cgroup only during each inspection and open
the closed workspace database as immutable.
The passive sampler must never open the database.
Exclude these inspections and the final verification from the measured windows.

Keep the worker ID, journal cut and file length for each observation.
Retain fingerprints of the reference and verified token and the digest of
the stored array section.
For each complete row, retain its owner, offset, byte length and SHA-256 digest.
Do not publish the row contents.
Require the two observations to match the sleeping workspace on both sides of
each gap and the new input to account for the entire change in journal position.
A one-entry inventory edit supplies evidence about that application path alone.
It cannot predict how often a long-running session moves large rows.
