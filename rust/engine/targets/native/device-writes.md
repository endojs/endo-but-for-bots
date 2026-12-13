# Measure writes to the worker state disk

Use the [measurement vectors](../../spec/registries/worker-device-write-vectors.md)
for the cases and checks.
Run `rust/engine/spec/specgraph impact IH-RECOVERY-HEAP-1` to see the production code,
benchmark and tests together.

## Reproduce

Follow the [Linux guest setup](virtual-power.md#prepare-the-guest-files).
Build the ordinary Linux ARM64 release worker and install workspace dependencies
as described in the [controller instructions](virtual-power.md#run-the-controller).
The write measurement uses a small counting script in place of the daemon boot bundles.
It needs no SQLite test probe.
Run from the repository root on Apple silicon.

```sh
PATH="$(brew --prefix e2fsprogs)/sbin:$PATH" \
  python3 -B rust/engine/targets/native/virtual_power.py --suite writes --accel hvf \
  --kernel /Applications/Docker.app/Contents/Resources/linuxkit/kernel \
  --rootfs "$HOME/ironhorse-guest/rootfs" \
  --worker target/aarch64-unknown-linux-musl/release/thixotrope-ironhorse-worker
```

The [controller](virtual_power.py) boots a fresh guest for each protocol and payload
size in sequence.
Each guest has 2 GiB RAM and a new 2 GiB ext4 state disk.
The guest verifies the device number of the mount against the block device it samples.
The disk uses ordered data mode and disables access time updates.
The read-only boot image, temporary files and console output are outside that disk.

The [benchmark](../../../../packages/thixotrope/scripts/measure-ironhorse-checkpoints.mjs)
uses the durable transport, filesystem store and native worker.
The legacy control suppresses the incremental capability on the lock helper reply.
The two modes differ in restore strategy, publication and shutdown.
Their difference measures the complete protocols.
Neither mode includes a production hub, network, scheduler or other sessions.

Each sample starts and ends by flushing the filesystem and waiting for outstanding
I/O to drain.
The [Linux counters](https://docs.kernel.org/block/stat.html) measure writes completed
on the guest disk, including ext4 metadata and journal activity.
The recorded time excludes those measurement barriers.
The [checker](device_writes.py) verifies the case inventory, state and operation
counts and computes byte totals from the raw sector deltas.
No control is subtracted.
Elapsed time is informational.


## December 13, 2026 observations

The [raw observations](evidence/device-writes.json) contain 72 samples in 24 cases.
The controller records the guest configuration and the hashes of the release worker,
driver and checker.
Each active row gives total bytes written across five complete wake and sleep cycles.
Each dirty cycle includes one durable delivery.
The sparse edits touch five different interior bytes and retain their neighbors.
A fresh worker verified the stored values after each case.

| Retained payload | Work per wake | Legacy bytes | Incremental bytes |
| --- | --- | ---: | ---: |
| 16 MiB | None | 172,195,840 | 245,760 |
| 16 MiB | Increment counter | 172,871,680 | 2,068,480 |
| 16 MiB | Edit one byte | 172,797,952 | 1,998,848 |
| 100 MiB | None | 1,060,126,720 | 245,760 |
| 100 MiB | Increment counter | 1,060,732,928 | 2,068,480 |
| 100 MiB | Edit one byte | 1,060,687,872 | 1,998,848 |

For each active row the legacy protocol started ten workers, copied ten heaps and
hashed ten heaps.
The incremental protocol started five workers and copied and hashed no heaps.
With no delivery it made no checkpoint request or journal or metadata write.
Even so, each clean incremental cycle wrote 49,152 bytes at both sizes.
The block counters alone cannot identify the files behind those writes.

Both protocols recorded zero bytes during each 25-second observation with the worker
asleep or awake and receiving no input.
Each of these windows and each no-op control recorded one completed write request and
one flush with no sectors transferred.
The [service observation](#service-writes-without-a-wake) included snapshots,
so it measured a different interval.

The [final-byte experiment](../../../../packages/thixotrope/designs/ironhorse-incremental-checkpoints.md#measuring-a-final-byte-edit)
measured the payload submitted to SQLite for a different edit.
That count excludes the other rows, WAL, host state and filesystem work included here.
This run measures a virtual block device with guest flushes enabled.
Physical media writes and the production service's write rate require separate measurements.

### Logical heap copy bytes

The same [device observations](evidence/device-writes.json) record the logical
length of each completed database copy in `heapCopySamples`.
The benchmark counts the chunks already read to hash the closed source file,
matches that path to the copy and records the length once the copy succeeds.
The [verifier](device_writes.py) checks the order and compares each restored
length with the preceding publication, including the seed in the device run.

Each row below describes five cycles for **one** workload.
Clean, scalar and sparse workloads had identical copy counts and lengths
at a given size.
All 12 quiet or control cases copied zero bytes.

| Retained payload | Protocol | Wake bytes | Snapshot bytes | Total bytes copied |
| --- | --- | ---: | ---: | ---: |
| 16 MiB | Legacy | 85,217,280 | 85,217,280 | 170,434,560 |
| 16 MiB | Incremental | 0 | 0 | 0 |
| 100 MiB | Legacy | 529,059,840 | 529,059,840 | 1,058,119,680 |
| 100 MiB | Incremental | 0 | 0 | 0 |

The [native benchmark](../../../../packages/thixotrope/designs/ironhorse-incremental-checkpoints.md)
starts its scalar loop awake and checks the opposite order, snapshot then wake.
The native 16 and 100 MiB workloads reproduced the copy lengths above.
The 1 MiB native control copied 11,919,360 bytes across five scalar cycles.
Its incremental counterpart copied zero bytes.

A file copy can use shared storage, and the disk counts include writes unrelated
to file copies.
Do not subtract the copy totals from the guest disk totals to estimate other work.
The incremental worker still writes changed SQLite pages and the consumer still
publishes and trims its journal on dirty checkpoints.

## Investigating the clean cycle

Use a separate diagnostic run to narrow down the remaining writes.
First repeat an unchanged transport cycle with the original measurement barriers.
Record the main file and SQLite sidecars before wake, at readiness and after sleep.
Do not flush at readiness in this comparison.
An intermediate flush can force temporary files to disk before SQLite removes them.

Repeat with the same native worker launched directly against the closed, published
fixture, using the same arguments and lease.
Verify its token, disconnect without a request, wait for exit and check the counters.
Include a no-operation control.
Use a fresh transport to verify the retained value after these observations.
A matching cost would locate the work below the transport.
Observing transient files alone cannot identify which blocks reached the disk.

### Exploratory results on December 13

Before the SQLite open change, a temporary counting benchmark made five transport
cycles followed by five direct worker cycles at each size.
The [observations](evidence/clean-wake-study.json) include the worker and diagnostic
script digests, raw counters, guest configuration and file observations.
The script was a local probe and is outside the regular `writes` suite.
For direct launches the probe reused the last clean launch's executable, arguments
and options, including the lease, and sent EOF on the worker's standard input after
checking its ready token.
It checked the exit status and the absence of extra replies.

| Retained payload | No-op bytes | Bytes per transport cycle | Bytes per direct cycle |
| --- | ---: | ---: | ---: |
| 16 MiB | 0 | 49,152 | 49,152 |
| 100 MiB | 0 | 49,152 | 49,152 |

All 20 cycles had the same sector delta.
The main database kept the same inode, size, allocated block count and modification time.
An empty WAL and a 32,768-byte shared memory file appeared at readiness and were
absent before wake and after shutdown.
Launching the worker alone reproduced the writes without a transport checkpoint.
The experiment does not apportion the bytes between SQLite sidecars, other files
and ext4 metadata or explain writes during periods without any wakes.

## Daemon and hub

Run the [daemon comparison](../../spec/registries/worker-device-write-vectors.md#daemon-and-hub-activity)
with the same kernel, state disk settings and release worker as above.
Build both boot bundles first.
Use `rust/engine/spec/specgraph trace IH-RECOVERY-IDLE-1` for the links from
supervisor status and guest calls to the hub, filesystem store, worker and checks.

```sh
corepack yarn workspace @endo/thixotrope build:ironhorse-bundles
PATH="$(brew --prefix e2fsprogs)/sbin:$PATH" \
  python3 -B rust/engine/targets/native/virtual_power.py --suite daemon --accel hvf \
  --kernel /Applications/Docker.app/Contents/Resources/linuxkit/kernel \
  --rootfs "$HOME/ironhorse-guest/rootfs" \
  --worker target/aarch64-unknown-linux-musl/release/thixotrope-ironhorse-worker
```

The [driver](../../../../packages/thixotrope/scripts/measure-ironhorse-daemon.mjs)
publishes a caller that reads a counter in a second vat.
It increments the counter to one, then puts both workers to sleep.
Automatic sleep and periodic checkpoints are disabled.
The [December 13 observations](evidence/daemon-writes.json) include the raw sector
counters for each window in this single guest.
Starts count worker launches, and releases count the `op:gc-answers` messages
among journal appends.
Each guest read includes draining both active transport queues after the answer.

| Window | Starts | Deliveries | Releases | Snapshots | Guest disk bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| No operation | 0 | 0 | 0 | 0 | 0 |
| 25 s starting asleep | 2 | 2 | 2 | 0 | 253,952 |
| Five status inspections | 0 | 0 | 0 | 0 | 0 |
| First guest read | 2 | 5 | 1 | 0 | 892,928 |
| 25 s already awake | 0 | 0 | 0 | 0 | 0 |
| Five more guest reads | 0 | 25 | 5 | 0 | 4,362,240 |
| Explicit sleep | 0 | 0 | 0 | 2 | 2,514,944 |

With no new application requests, two releases woke the sleeping workers.
The timing of host garbage collection can change this observation.
The driver returned the workers to sleep outside the samples and verified both
published checkpoints before inspecting them.
All five inspections kept the same journal positions, references and tokens.
The final sleep advanced both tokens and cuts on the same heaps and left no
pending intents or journal suffixes.
The published caller returned one again after restarting the daemon.

Each cell below shows completed store calls and UTF-8 bytes submitted.
The remaining three windows recorded no store calls.
All journal calls were appends except for the two rewrites on sleep.

| Window | Hub | Worker journals | Worker metadata | Other store files |
| --- | ---: | ---: | ---: | ---: |
| 25 s starting asleep | 2 / 6,795 | 2 / 122 | 0 / 0 | 0 / 0 |
| First guest read | 7 / 28,253 | 5 / 461 | 0 / 0 | 3 / 603 |
| Five more guest reads | 35 / 171,375 | 25 / 2,328 | 0 / 0 | 15 / 4,230 |
| Explicit sleep | 0 / 0 | 2 / 24 | 4 / 1,156 | 0 / 0 |

The [local store](../../../../packages/thixotrope/src/store/store-fs.js) replaces
all of `hub.json` on each save.
The store counters exclude worker SQLite writes, filesystem metadata and journal
traffic internal to ext4.
The block counters include all three, so the hub's share of disk writes is unknown.
This trial exercises the daemon's local inspection method without a supervisor
socket, watcher or application services.
The reported deployment writes changed hub rows and uses a different workload.
Zero starts alone cannot establish inactivity or explain that deployment's rate.

### Per-worker activity

The [per-worker comparison](../../spec/registries/worker-device-write-vectors.md#per-worker-timings)
samples the same inspection rows used by supervisor status outside each window.
The first row in each sample is the caller and the second is the counter.
The checker matches the full worker IDs across windows.
It reconciles settled attempts with the separate daemon-wide engine counts.
In the table, each cell gives the number of attempts and their total elapsed
milliseconds, rounded to two decimal places.

| Window | Phase | Caller | Counter |
| --- | --- | ---: | ---: |
| 25 s starting asleep | Restore | 1 / 33.80 | 1 / 32.19 |
| 25 s starting asleep | Journal delivery | 1 / 26.40 | 1 / 26.44 |
| First guest read | Restore | 1 / 25.11 | 1 / 21.94 |
| First guest read | Journal delivery | 1 / 33.70 | 1 / 50.85 |
| First guest read | Live delivery | 2 / 76.13 | 1 / 25.35 |
| Five more guest reads | Live delivery | 15 / 665.98 | 10 / 444.55 |
| Explicit sleep | Snapshot during sleep | 1 / 29.10 | 1 / 14.07 |
| Explicit sleep | Entire sleep | 1 / 33.18 | 1 / 18.12 |

A second boot repeated the counts in all seven windows and the three hub trials.
No worker recorded activity in the control, five inspections or the 25 seconds
already awake without application requests.
The 25 deliveries during resident reads split 15 to the caller and 10 to the counter.
The two earlier background releases each went through a restore and the journal.
One message arriving at an asleep vat can produce a journal delivery without a crash.

Elapsed times vary with host load.
Do not add overlapping intervals across workers or count the sleep snapshot twice.
The [supervisor test](../../../../packages/thixotrope/test/ironhorse/supervisor.js)
also checks a sleeping workspace across two status requests and a subsequent evaluation.

### Service writes without a wake

The first two observations in the December 13 service heap series were taken
at 04:05:25.225 and 04:05:49.973 UTC on revision `14519bb7cd`.
The same 84 worker IDs appear in both samples.
Per-worker wake counts, crank counts and journal lengths were unchanged.

| Observed value | Start | End | Change |
| --- | ---: | ---: | ---: |
| Awake workers | 2 | 0 | −2 |
| Daemon starts of workers | 872 | 872 | 0 |
| Engine deliveries | 9,169 | 9,169 | 0 |
| Engine snapshots | 869 | 871 | 2 |
| Cumulative snapshot time in ms | 595,220.41 | 596,848.30 | 1,627.89 |
| Sampled service write bytes | 77,302,579,200 | 77,343,621,120 | 41,041,920 |

The reported 1.66 MB/s is the difference in the sampled write counter divided
by 24.748 seconds.
The interval included two snapshot attempts and two workers going to sleep.
It fails the [quiet observation criteria](../../spec/registries/worker-device-write-vectors.md#daemon-and-hub-activity).
Only one heap file length changed, by 4,096 bytes.
A file can be rewritten without changing its length.

The sampler took status, file sizes and the first device write counter from the
service's I/O accounting in sequence.
It did not record a device identifier, a daemon generation or a writeback barrier.
The counts cannot attribute the 41,041,920 bytes to snapshots or exclude earlier
work reaching disk later.

### Session heap sizes and starts across repeated samples

The first 17 local samples on December 13 span 04:05:25 through 11:36:38 UTC.
The sampling script reads the length of each published main file and the
daemon's cumulative counters.
It omits per-worker elapsed times and a stable process generation.
The following describes the workload and cannot measure the effect of this branch.

Of 56 distinct session workers, 41 were present in every sample.
The median persisted length for those 41 was 38.94 MiB at both endpoints.
Thirty-seven never changed length in the samples.
The other four grew by a combined 2,166,784 bytes.
The largest observed file in the group was 89.18 MiB.

For wake counts, match full worker identities between adjacent samples and
exclude the two pairs where the revision changed and counters reset.
That leaves 14 pairs for each of the 41 workers.
In 27 of these 574 comparisons the worker's wake count increased.
In all 27 its crank count and absolute journal length also increased.
In 13 of the 27, the main file length stayed the same.

| Published size at start, MiB | Published size at end, MiB | Wake attempts across retained intervals |
| ---: | ---: | ---: |
| 38.09 | 38.23 | 18 |
| 42.75 | 42.92 | 13 |
| 43.35 | 44.61 | 40 |
| 67.95 | 68.45 | 163 |

The last row accounted for 163 of 234 observed wakes in this group.
It would be easy to miss that workload by testing only the median file or the
largest file.
Use both worker counts and attempt counts when choosing a workload.
Retain the [16 and 100 MiB controls](#exploratory-results-on-december-13)
and include repeated wakes near 68 MiB when testing representative session state.
A synthetic byte array of the same size need not have the same cost as a
session with many small objects and a large program.

The daemon totals include other worker classes, arrivals and departures.
Compute the mean for each operation by dividing its elapsed-time delta by its
attempt-count delta over one span with an unchanged recorded revision.

| Revision prefix | Start attempts | Mean start, ms | Snapshot attempts | Mean snapshot, ms |
| --- | ---: | ---: | ---: | ---: |
| `14519bb7cd` | 296 | 483.78 | 294 | 649.10 |
| `3e4e3c07a1` | 890 | 466.94 | 1,087 | 685.51 |
| `62ca9d5339` | 46 | 384.11 | 52 | 642.75 |

These are different workloads.
The middle span had 51,984 delivery attempts and the last one had 1,044.
Three consecutive intervals ending at 09:36 UTC on the middle revision each
included over 11,000 deliveries and at least 130 snapshots.
The sampled write counter rose by 13,051,019,264, 11,417,235,456 and
22,997,835,776 bytes over those intervals.
There was no adjacent same-revision pair without engine activity.
The data cannot attribute an elapsed time to a particular worker, identify a
quiet write rate or distinguish copied bytes from changed pages.
An unchanged revision alone cannot establish the same daemon generation.

### Passive comparison on the target service

For [IH-RECOVERY-IDLE-1](../../spec/nodes/worker-checkpoint-recovery.md), record
the daemon revision and the store in use before interpreting a status sample.
The tower revision inspected for comparison (`14519bb7cd`) exposes per-worker
`wakes` and `cranks` through the supervisor.
These count attempts, including replayed cranks.
It reports elapsed times across the daemon and combines cadence and final snapshots.
This checkout keeps the [engine totals](../../../../packages/thixotrope/src/control/measured-engine.js)
and adds [worker timings](../../../../packages/thixotrope/README.md) to each status row.
Do not infer per-vat elapsed time from an aggregate.

Compare equal windows of settled service, status inspection alone, sleep with
a final snapshot and ordinary traffic on the same deployment.
Record the process start time and all device IDs with their counters.
Discard comparisons across restarts, changes in the device set or counter resets.
Use cached status rather than a guest query that wakes sessions.
Match counters by full worker ID within the same daemon and transport lifetime.
Separate new workers, resets, retry and replay from steady operation.
Record the change in service write bytes and the underlying volume counters
separately, with the sampling output kept off the measured volume.
Flag activity from other writers and delayed writeback before attributing bytes.
Keep periods with cranks but no wakes separate from periods with neither.
A wake without a crank can still cost time, and a clean sleep can skip the snapshot.

For a comparison by heap size, sample the per-worker elapsed times on the target.
Separate engine start from replay and measure sleep through close, including
sleeps that make no checkpoint.
The sampler takes two cached status readings around a metadata lookup at each end.
It keeps the inner readings as the endpoints of the window.
A sleeping worker with unchanged timings, journal end and publication metadata
can supply `heapBytes`, the logical length of its published SQLite main file.
The sampler never opens that file.
Missing files, SQLite sidecars, pending work and uncertain observations omit the size.
No snapshot reference or checkpoint token goes into the report.

Use `workerHeapTimings` in the [window comparison](service_window.py) for
individual attempts that can be paired with a size.
Restore uses the preceding size and sleep uses the resulting size.
Replay has its own count and duration.
The total for sleep already includes any nested `sleepSnapshot`.
A worker can lack a size or have several attempts in one window.
Do not fill these gaps from daemon totals.
Keep file length distinct from resident memory, bytes copied and writes to storage.
This comparison remains open on the target service.

From this checkout, use the [Linux sampler](../../../../packages/thixotrope/scripts/sample-ironhorse-service.mjs)
on the machine running the supervisor.
Supply its actual state directory, main PID, file containing the active deployment
revision and the requested duration in milliseconds.
Run outside the service cgroup as a user with access to its control socket and
process information.
Keep the sample and diagnostics off the measured volume.

```sh
node packages/thixotrope/scripts/sample-ironhorse-service.mjs \
  "$state" "$supervisor_pid" "$revision_file" 20000 > "$sample"
python3 -B rust/engine/targets/native/service_window.py < "$sample"
```

The sampler checks the socket listener against the service process tree and reads
the whole cgroup v2 `io.stat` device list.
It opens a single connection through the [local client](../../../../packages/thixotrope/src/control/local-control.js)
after identifying the supervisor.
Two status requests bracket each file metadata lookup, for four requests per window.
The sampler closes the connection on completion or failure.
It does not reconnect mid-window.
The [comparison](service_window.py) keeps per-device service bytes separate from
the state volume's count of written sectors multiplied by 512.
Device layers can overlap.
Never sum these counters.
Use the saved decimal strings to preserve kernel counter precision.

A `quiet` classification means that no worker activity was observed.
The checker requires stable worker IDs, no pending operations at either endpoint,
consistent aggregate and worker counts, and unchanged journal lengths and awake state.
An older daemon lacking the detailed counters or pending flag yields `aggregate-only`.
A `sleep-snapshot` classification counts final snapshot attempts separately from
`clean-sleep`, which counts sleeps without snapshot attempts.
Neither result establishes publication success.
The sampler cannot rule out delayed writeback, other processes or unrelated service
activity and does not identify files by size changes.

The filesystem store reports the acknowledged journal length without invoking
its pending repair.
An uncertain append or trim makes the worker pending until normal journal use
finishes recovery.
Status still reads worker metadata.
Record filesystem access-time settings and control traffic when interpreting
activity around the sample boundaries.

### Control socket writes

Reading [cached worker status](../../../../packages/thixotrope/src/core/daemon.js)
directly left the filesystem alone in the daemon trial.
A local client also connects to a [native adapter](../../../../packages/thixotrope/resources/control/ephemeral.js).
The adapter obtains an administration facet through the hub and releases it on
disconnect.
The [hub](../../../../packages/thixotrope/src/net/hub.js) persists routing changes
even when it routes through a disposable adapter session.
The daemon also records endpoint tables under its reserved worker ID.
On the [filesystem store](../../../../packages/thixotrope/src/store/store-fs.js),
each atomic replacement writes and syncs a scratch file, renames it and syncs
the parent directory.

Run the [status comparison](../../spec/registries/worker-status-write-vectors.md)
with the [Linux guest setup](#observing-automatic-sleep-on-linux) and
`--suite status-writes --timeout 180`.
The [driver](../../../../packages/thixotrope/test/ironhorse/status-writes.mjs)
used the normal supervisor and local control client with a counter around
successful store submissions.
The guest drained device writes at the boundaries and allowed a second for
connection cleanup inside each trial.
It compared every response with a settled baseline without exporting those
responses.
All five workers stayed asleep and their counters and journal positions stayed fixed.

| Four requests per active trial | Hub saves | Endpoint table saves | Volume bytes |
| --- | ---: | ---: | ---: |
| No requests | 0 | 0 | 0 |
| Four connections | 36 | 28 | 5,677,056 |
| One connection | 18 | 13 | 2,883,584 |
| One connection | 18 | 13 | 2,981,888 |
| Four connections | 36 | 28 | 6,184,960 |
| No requests | 0 | 0 | 0 |

The [two orders](evidence/status-writes.json) both favored sharing the connection.
Across eight requests the guest wrote 5,996,544 fewer bytes, a 50.6% reduction.
Hub submissions fell from 2,125,284 bytes to 1,093,904 bytes and endpoint table
submissions fell from 212,982 bytes to 98,726 bytes.
No other host store category recorded writes.
A [repeat with the final sampler](evidence/status-writes-repeat.json) recorded
the same save counts and reduced volume traffic from 11,776,000 to 5,816,320
bytes across eight requests.
Both runs used the local client for both connection patterns.
The [checker](status_writes.py) keeps these submissions separate from device
counters, which include filesystem metadata and journaling.
This local comparison does not establish the effect on a different hub store
or the source of all writes on the tower.

The [original sampler](evidence/service-size.json) and the
[shared connection sampler](evidence/service-size-shared.json) both observed
the same sequence of worker transitions on the workspace trial below.
The three gaps between windows recorded 18,653,184 and 8,949,760 volume bytes,
respectively.
Each gap includes requests at the end of one window and the start of the next.
In the measured windows the respective totals were 4,018,176 and 3,796,992 bytes.
Both one-second controls recorded zero written sectors in both guests.
These are separate boots with the same worker, boot bundles, supervisor and
comparison code.
The controller and guest init also gained new trial options between recordings.
Use the within-guest comparison above to isolate the connection change.
The remaining writes make frequent status polling a cost to include in any
measurement of the target service.

### Heap size and elapsed time

Use the [same guest setup](#observing-automatic-sleep-on-linux) with
`--suite service-size --timeout 180`.
After the default 30-second idle delay the controller polls cached status until
all workers have slept and published, then takes a one-second quiet control.
Three seconds into the eight-second wake trial, a separate client submits
`6 * 7` to the default workspace through `thix attach` and checks for `42`.
The next 40 seconds cover the default idle delay, followed by a one-second control.
The [checker](service_sizes.py) rejects activity in either control or between windows.
The [saved observations](evidence/service-size.json) include the raw counters.
Recompute the pairings and run the rejection tests from the repository root with

```sh
python3 -B -m unittest discover -s rust/engine/targets/native -p 'test_service_sizes.py'
```

In this guest the workspace restored from a 12,652,544-byte file in 35.33 ms.
Replaying one request took 76.36 ms.
Sleep took 32.19 ms including 24.16 ms for the snapshot.
The published file then measured 12,779,520 bytes.
Four other workers remained asleep at unchanged sizes throughout.
In a separate [first sleep run](#file-activity-during-first-sleep), all five
sampled lengths matched the independently inspected closed files by worker ID.
The [file checker](service_files.py) verifies this match for each size reported
during the final quiet window.
These guest trials check the measurement method.
They cannot establish how latency scales with size on the tower.

The transport [appends the input](../../../../packages/thixotrope/src/core/durable-worker-transport.js)
before waking the worker.
The one replay in this trial delivered the new request.
It does not indicate that a crash occurred.
The absolute journal end advanced by one, and the live path skipped the request
that replay had already delivered.

### Observing automatic sleep on Linux

The [supervisor sleep comparison](../../spec/registries/worker-device-write-vectors.md#supervisor-sleep-comparison)
uses the [ARM64 guest setup](virtual-power.md#prepare-the-guest-files) and the
ordinary release worker.
This guest needs cgroup v2 with the I/O controller enabled.
Run from the repository root with workspace dependencies and both boot bundles built.

```sh
worker=target/aarch64-unknown-linux-musl/release/thixotrope-ironhorse-worker
PATH="$(brew --prefix e2fsprogs)/sbin:$PATH" \
  python3 -B rust/engine/targets/native/virtual_power.py --suite service --accel hvf \
  --timeout 150 --kernel /Applications/Docker.app/Contents/Resources/linuxkit/kernel \
  --rootfs "$HOME/ironhorse-guest/rootfs" --worker "$worker"
python3 -B -m unittest discover -s rust/engine/targets/native -p 'test_service_window.py'
```

The [recorded guest](evidence/service-windows.json) ran the actual `thix serve`
command on a new state volume with `data=ordered,noatime`.
The observer ran outside the daemon cgroup and used the same `thix status` command
as a local operator.
The guest recorded five workers and a control adapter in the supervisor process tree.
The first window requested one second.
Each subsequent window requested 20 seconds across the default 30-second idle delay.

| Observation | Awake before → after | Starts | Deliveries | Snapshots | Service bytes on state device | Volume bytes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Control | 5 → 5 | 0 | 0 | 0 | 0 | 0 |
| Resident deliveries | 5 → 5 | 0 | 13 | 0 | 679,936 | 2,953,216 |
| Automatic sleep | 5 → 0 | 0 | 0 | 5 | 272,019,456 | 273,432,576 |
| Sleeping | 0 → 0 | 0 | 0 | 0 | 147,456 | 425,984 |

The second service device recorded zero write bytes throughout.
The gaps between samples are in the report separately.
The first gap included two more deliveries.
The other gaps included volume writes even without settled worker operations.
No filesystem flush separates these windows.
The two counters cover different writers, and delayed accounting or writeback
can cross boundaries.

All five workers reached their first sleep after startup.
The snapshot attempts took a cumulative 574.82 ms at the engine wrapper.
Each worker kept the same absolute journal end through sleep.
This comparison shows why a zero-wake interval can carry substantial storage
traffic and why a quiet worker interval need not have zero writes.
It cannot measure incremental re-checkpoint cost from an existing heap, attribute
the volume bytes to specific files or establish a production idle rate.

### File activity during first sleep

The [file activity fixture](../../spec/registries/worker-device-write-vectors.md#file-activity-during-first-sleep)
runs the same supervisor and regular worker on another disposable Linux state disk.
Use the guest setup above with tracefs, the ext4 inode and writeback events,
cgroup v2 freezing and a Node build with SQLite and DBSTAT.
Run the control and candidate on separate fresh volumes.
Use the original workspace module from the revision below.
The override applies only to the copy inside the control guest.

```sh
worker=target/aarch64-unknown-linux-musl/release/thixotrope-ironhorse-worker
control=$(mktemp)
git show e23f7f57f:packages/thixotrope/src/control/workspaces.js > "$control"
run_files() {
  PATH="$(brew --prefix e2fsprogs)/sbin:$PATH" \
    python3 -B rust/engine/targets/native/virtual_power.py --suite service-files \
    --accel hvf --timeout 150 --worker "$worker" --rootfs "$HOME/ironhorse-guest/rootfs" \
    --kernel /Applications/Docker.app/Contents/Resources/linuxkit/kernel "$@"
}
run_files --baseline-workspaces "$control" > service-files.json
run_files > service-files-inventory.json
python3 -B -m unittest discover -s rust/engine/targets/native -p 'test_service_files.py'
```

The last command verifies the checked-in reports under [evidence](evidence).
It needs no VM.
New captures print the raw observations and the recalculated checks.
A failed comparison exits unsuccessfully and reports why.

During calibration, startup deliveries sometimes overlapped the short control
and the five sleeps sometimes fell on opposite sides of a window boundary.
For this traced pair, allow 12 seconds for traffic to settle after readiness.
Check a one-second quiet control and take a two-second sample while resident.
In both runs all five workers were awake and quiet in these short windows.
Use a full 30-second idle interval for each long window.
Require five first sleeps without starts or deliveries, then a quiet window.
Keep the separate untraced run above on its original schedule.

The [observer](../../../../packages/thixotrope/test/ironhorse/service-files.mjs)
records the ext4 device and private main and WAL inodes before sleep.
The [checker](service_files.py) follows the main file through publication and
stops charging a WAL inode once freed, even if another file reuses the number.
It rejects missing trace events and checks that the trace encloses the samples.
It assigns 4 KiB pages to windows by monotonic `ext4_writepages_result` time.
One additional bucket combines events in gaps, outside the samples and within
one microsecond of a window edge.
Timing of writeback results can differ from that of writes or device accounting.
The page equivalents, service bytes and volume bytes overlap.
Their signed differences do not measure filesystem overhead.

After sampling, freeze the service cgroup before reading the closed heaps.
Stopping the supervisor first grew the control worker's heap in calibration.
Join the published inodes to the five worker records and use read-only,
immutable SQLite connections to count table and index pages.
Walk the arena headers to distinguish explicitly reusable spans from ordinary
blocks, which can include uncollected data.
Neither a free marker nor the SQLite freelist measures live guest state.
Check the file inventory again before thawing and shutting down the supervisor.

### Workspace inventory

The [control](evidence/service-files.json) sent the inventory factory as part of
a single long expression.
The [candidate](evidence/service-files-inventory.json) still makes one evaluation.
It sends the same factory as an array of strings and joins them in the workspace
only when initializing a missing inventory.
A present inventory keeps its identity and contents.
Both runs used the same worker, boot, peer, observer, factory and kernel hashes.

The boot in both recorded runs appended one code point at a time to a flat string.
The factory contains 8,505 UTF-16 code units.
Summing the lengths of its decoded prefixes gives about 72 MB of temporary
string data, excluding framing and allocation headers.
Pieces of at most 256 code units keep that estimate near 2.2 MB, below the
roughly 6.7 MB chunk arena already seen in the other workers.
The piece size is a tuning choice for this fixture.
A surrogate pair stays in the same piece.
Use `rust/engine/spec/specgraph impact IH-RECOVERY-INVENTORY-1` to follow the
workspace source through the peer, Syrup decoder and checkpoint writer.
Use `rust/engine/spec/specgraph impact IH-RECOVERY-TEXT-1` to follow the updated
decoder through the worker boot and peer.
Repeat the first-sleep comparison with that boot to measure its storage costs.

| Observation | Long expression | Bounded strings |
| --- | ---: | ---: |
| Workspace live deliveries through sleep | 18 | 18 |
| Workspace delivery time including init and replay | 4,578.87 ms | 2,667.28 ms |
| Workspace sleep snapshot time | 379.53 ms | 107.49 ms |
| Logical chunk arena bytes | 74,186,763 | 6,688,504 |
| Explicitly reusable bytes in that arena | 73,891,583 | 6,394,979 |
| Ordinary block bytes including headers | 295,180 | 293,525 |
| SQLite pages for workspace chunks, in bytes | 74,772,480 | 6,746,112 |
| Workspace database bytes | 80,678,912 | 12,652,544 |
| All five database files, in bytes | 135,630,848 | 67,665,920 |
| Workspace main / WAL writeback pages | 19,697 / 19,808 | 3,089 / 3,103 |
| All main / WAL / other pages during sleep | 33,113 / 33,286 / 10 | 16,520 / 16,596 / 10 |
| Sleep writeback page equivalent in bytes | 272,011,264 | 135,684,096 |
| Service write bytes during sleep | 272,093,184 | 135,761,920 |
| Volume write bytes during sleep | 273,477,632 | 137,158,656 |
| Service / volume bytes in the following quiet window | 73,728 / 73,728 | 77,824 / 77,824 |

The workspace file shrank by 84.3% and the volume wrote 49.8% fewer bytes
during the five first sleeps.
Nearly all the workspace arena difference was explicitly reusable space.
The collector leaves interior holes so that it can reuse them without moving
objects between extents.
The checkpoint still preserves their bytes.
The other four workers' combined file sizes grew by 61,440 bytes.

During sleep the service counters exceeded the page equivalents by 81,920
and 77,824 bytes respectively.
The volume counters exceeded them by 1,466,368 and 1,474,560 bytes.
The two short samples together contained ten other pages in the control and
twenty in the candidate.
The trace recorded another 464 and 439 pages outside the four samples.
Neither run recorded main or WAL pages outside the first sleep window.
In both runs the final quiet window recorded zero writeback pages even though
both byte counters advanced.

A separate native release check used the regular local control client to store
a number in the inventory and save an alias of the inventory in the workspace.
After stopping and starting the supervisor on the same state directory, the
workspace ID matched, the entry still read `9173` and the alias compared
strictly equal to the inventory.
The workspace recorded one restore and zero cold starts.
The [restart tests](../../../../packages/thixotrope/test/workspaces.test.js)
exercise the same identity and retention properties with journal replay.

This is one qualifying pair on a disposable guest.
In a separate run two workers woke and 19 deliveries overlapped the sleep window.
The checker rejected that mixed activity.
Do not infer typical service latency, an idle write rate or savings on already
published heaps from this pair.
The change avoids growing the arena during initialization.
It leaves existing heaps, decoder behavior, checkpoint format and sync policy intact.

### Array sizes at first sleep

The two supervisor captures above each have one closed file per worker.
The [section roster](../../ironhorse-vm/src/side_tables.rs) assigns identifier
6 to Arrays.
The SQLite writer starts [reserving space](../../spec/decisions/worker-publication.md#sqlite-space-for-changing-array-lengths)
at 1 MiB per section.
The [offline test](test_service_files.py) checks that these particular sections
were all below that threshold.

| Worker | Original factory delivery, bytes | Bounded strings, bytes |
| --- | ---: | ---: |
| Control | 47,800 | 47,800 |
| Clock | 48,532 | 48,532 |
| Registry | 48,700 | 48,724 |
| Workspace | 50,776 | 50,776 |
| Mailbox | 54,892 | 54,892 |

This rules out a large array section as the cause of the workspace difference
at first sleep.
The two captures come from different daemons.
They cannot establish how often an unchanged row moves between checkpoints of
one worker.
Use the [application comparison](../../spec/registries/worker-device-write-vectors.md#interpreting-array-shifts-in-application-traffic)
before generalizing from the forced 24-byte shift in the array benchmark.

### Array rows across a workspace edit

Use the [same Linux guest](#observing-automatic-sleep-on-linux) with
`--suite workspace-arrays --timeout 210`.
The workspace writes one number into its inventory and reads it back during
a single evaluation.
An additional wake after the last control verifies the saved value.
The [reader](../../../../packages/thixotrope/test/ironhorse/workspace-arrays.mjs)
opens only the closed workspace file, with the service frozen outside the measured
windows.
It verifies the manifest token and section digest and records every row's owner,
offset, length and digest.
The [comparison](workspace_arrays.py) checks consecutive journal cuts, stable
identity, distinct checkpoint tokens and complete row coverage.
A matching owner and digest show identical encoded bytes.
The slot could have been reused.

In the [recorded trial](evidence/workspace-arrays.json), the workspace retained
245 array rows across journal positions 19 and 20.
One 12-byte row grew to 60 bytes.
Another 12-byte row kept its content and moved forward 48 bytes.
The other 243 rows occupied 50,748 bytes at unchanged offsets.
No owners were added or removed.
Both section sizes, 50,776 and 50,824 bytes, fell below the 1 MiB reserve band.

The [deliberate shift](#array-writes-on-the-guest-disk) moved a row containing
100,000 entries by just 24 bytes.
Here the larger offset change displaced only 12 bytes.
The affected span matters when deciding whether to change the layout.
This pair gives no estimate for larger or older sessions.

The volume recorded 2,269,184 bytes in the wake window and 1,712,128 in the
sleep window, including activity unrelated to the array section.
Both one-second controls recorded zero writes.
The three gaps each recorded over 6 MB with no worker activity.
They include supervisor status requests outside the kernel samples.
The middle gap contained no database inspection.
These counters cannot identify which files incurred writes.

Recompute the comparison from the repository root with

```sh
python3 -B -m unittest discover -s rust/engine/targets/native -p 'test_workspace_arrays.py'
node --test packages/thixotrope/test/ironhorse/workspace-arrays.test.mjs
```

### First publication and SQLite synchronization

An exploratory macOS experiment used the release build's SQLite 3.45.0 library
with a temporary database, the Unix VFS, exclusive locking, 4 KiB pages,
`synchronous=FULL` and a 1,000-page WAL autocheckpoint.
A single 135,168-byte seed BLOB left a 4,096-byte main file and 152,472-byte
WAL, matching the starting lengths observed for all five private heaps above.
The schema and content were synthetic.

Both databases received 4,096 new rows of 4,096 bytes in one transaction.
The control stayed in WAL mode.
For the other database the test switched to `DELETE` before the transaction
and back to `WAL` before closing.
A wrapper counted successful SQLite file operations, including both mode
transitions and last close, excluding seed creation and verification.

| SQLite operation | WAL throughout | Temporary rollback journal |
| --- | ---: | ---: |
| Main file bytes written | 19,021,824 | 19,038,208 |
| WAL bytes written | 18,997,320 | 0 |
| Rollback journal bytes written | 0 | 18,568 |
| Total bytes written | 38,019,144 | 19,056,776 |
| Sync calls | 3 | 15 |

The rollback journal still existed after the bulk commit and disappeared on
the return to WAL.
Each closed main file was 19,021,824 bytes with no remaining sidecars.
Both reopened in WAL mode, passed SQLite integrity checks and returned
the original seed and all 16 MiB of new data byte for byte.

These are SQLite calls in a single exploratory comparison.
They exclude the worker, filesystem writeback, host publication and recovery.
The byte saving came with five times as many sync calls.
Keep the current WAL path until a
[worker comparison](../../spec/registries/worker-device-write-vectors.md#comparing-first-publication-strategies)
measures the latency and volume tradeoff and verifies interrupted publication.

### First publication with the release worker

The [worker trial](measure_first_publication.py) compares ordinary WAL with a
[disposable patch](experiments/first-publication.patch) on the Rust sources at
`2612b7428`.
Only the first accepted checkpoint in create mode can take this path, and only
if it closes the worker.
The patch asks SQLite to switch from WAL to DELETE before this transaction,
then back to WAL after commit.
It checks autocommit, exclusive locking mode and FULL synchronization across
both transitions and refuses to acknowledge a remaining journal or WAL.
The shipping worker retains its original WAL behavior.

The [native capture](evidence/first-publication.json) uses Rust 1.91.1,
bundled SQLite 3.45.0 and a retained 16 MiB byte array on macOS.
One delivery edits its last byte and schedules a Promise job.
Two [instrumented executables](experiments/publication-io.c) count successful
SQLite calls from ready through final close.
The delivery and a malformed checkpoint request made no writes in that interval.
The figures include both journal changes and the seed WAL fold.

| SQLite activity at first close | WAL throughout | Temporary rollback journal |
| --- | ---: | ---: |
| Main file bytes | 17,031,168 | 17,100,800 |
| WAL bytes | 17,106,240 | 0 |
| Rollback journal bytes | 0 | 71,920 |
| Total bytes | 34,137,408 | 17,172,720 |
| Write calls | 12,462 | 4,236 |
| Sync calls | 3 | 15 |

Before ready each worker separately wrote 165,844 bytes and made 18 sync calls.
The VFS observed an exclusive main file lock before ready and no unlock until
after the last write and sync.
Both closed files measured 17,031,168 bytes and advertised WAL in their headers.
The control worker reopened a copy of each main file alone before the original
writer could reopen it.
Both readers returned the reserved token and the expected ordered effects of
the next delivery.
Each trial used its own random token source.
SQLite integrity checks passed.
For a first checkpoint that kept running, followed by a closing checkpoint,
both builds produced identical WAL counters.

Ten fresh pairs alternated which **uninstrumented** executable ran first.
The table gives medians in milliseconds with a warm operating system cache.

| Stage | WAL throughout | Temporary rollback journal |
| --- | ---: | ---: |
| Create to ready | 17.36 | 17.09 |
| Closing request through directory sync | 55.89 | 29.18 |
| New process to resume ready | 16.16 | 13.56 |
| First delivery after resume | 1.44 | 1.31 |

Closing time includes worker exit, file sync, rename and directory sync.
It excludes consumer metadata publication and input journal trimming.
VFS sync counts exclude those host syncs and any sync inside another VFS
operation, such as deleting a journal.
These measurements do not establish a general restart speedup or a crash guarantee.

To repeat on macOS, start at the repository root with a clean checkout.
Keep both Cargo targets and the patched sources in a fresh temporary directory.
Set `SQLITE_INCLUDE` to the bundled `sqlite3` directory for libsqlite3-sys 0.28.0.

```sh
set -eu
d=$(mktemp -d)
n="$PWD/rust/engine/targets/native"
w=thixotrope-ironhorse-worker
mkdir "$d/candidate"
git archive HEAD Cargo.toml Cargo.lock rust-toolchain.toml rust | tar -xf - -C "$d/candidate"
(cd "$d/candidate" && git apply "$n/experiments/first-publication.patch")
cc -std=c11 -O2 -Wall -Wextra -Werror -I "$SQLITE_INCLUDE" \
  -c "$n/experiments/publication-io.c" -o "$d/probe.o"
build_publication_pair() (
  cd "$1"
  target="$d/target-$2"
  cargo build --locked --release --target-dir "$target" -p "$w"
  cp "$target/release/$w" "$d/$2"
  cargo rustc --locked --release --target-dir "$target" -p "$w" --bin "$w" \
    -- -C "link-arg=$d/probe.o"
  cp "$target/release/$w" "$d/$2-io"
)
build_publication_pair "$PWD" control
build_publication_pair "$d/candidate" alternative
python3 -B "$n/measure_first_publication.py" "$d" > "$d/report.json"
python3 -B -m unittest discover -s "$n" -p test_first_publication.py
```

The last command checks the saved observations and exercises failure cases in
the measurement code without compiling a worker.
Before considering a production change, exercise failed writes, syncs, journal
transitions, close and sidecar checks, plus interruption around publication.
Check the consumer's journal and replay outcomes against a control with a
matched token source as specified by the
[publication vectors](../../spec/registries/worker-device-write-vectors.md#comparing-first-publication-strategies).

#### Guest disk during five first sleeps

Build the two ordinary ARM64 Linux workers from the same sources as above.
Use the [file activity fixture](#file-activity-during-first-sleep) twice with
the same workspace module, changing only the worker.
Preserve both reports even if the production WAL check refuses the second.
The [paired test](test_first_publication.py) rechecks the counters and file
lifetimes from the raw records under the
[experimental conditions](../../spec/registries/worker-device-write-vectors.md#comparing-first-publication-strategies).

Both the [WAL control](evidence/publication-wal.json) and the
[rollback trial](evidence/publication-rollback.json) observed five first sleeps
without starts or deliveries.
The two preceding windows, three gaps and following window had no worker activity.
Only the worker and system image digests differed among the recorded pins.
The fresh supervisors had processed 191 and 198 deliveries respectively.
Their guest inputs were therefore similar in size but not identical.

| During the first sleep window | WAL throughout | Temporary rollback journal |
| --- | ---: | ---: |
| Five closed database files, bytes | 67,727,360 | 67,731,456 |
| Main file pages written back | 16,535 | 16,626 |
| Original WAL pages written back | 16,611 | 0 |
| Other pages written back | 10 | 150 |
| Service bytes on state device | 135,892,992 | 68,800,512 |
| State volume bytes | 137,183,232 | 70,983,680 |
| Sum of five snapshot times, ms | 407.33 | 420.73 |

The production check requires positive writeback for every original WAL.
It rejected the experimental trace for exactly that reason.
The experimental check verifies all five seed lengths, main file identities,
positive main file writeback and removal of every seed WAL.
It permits at most the seed page count for each WAL.
Any subsequent use of its inode counts as other activity.
The guest trace cannot isolate rollback journals within that category.

In earlier attempts both workers had deliveries during sleep, or during the
preceding short window.
Those runs are excluded.
In this one qualifying pair, volume writes fell by 48.3% and aggregate
snapshot time rose by 3.3%.
The sum measures time in the engine's snapshot calls.
It does not measure the duration of the 30-second observation window or
the latency of a client request.
The native and guest workloads differ, and only the guest includes a supervisor.
Keep WAL in production pending interruption tests and a target-storage comparison.

#### Recovery of the experimental first checkpoint

The [fault suite](publication_recovery.py) builds disposable release workers
from the Rust sources at HEAD.
Run it at the repository root with the same SQLite include directory as above.

```sh
python3 -B rust/engine/targets/native/publication_recovery.py   --sqlite-include "$SQLITE_INCLUDE" > publication-recovery.json
```

This separate command runs the
[transport tests](../../../../packages/thixotrope/test/ironhorse/storage-faults.js)
and checks every expected TAP verdict.
It never applies a patch to the working tree or uses the normal target directory.
The [saved run](evidence/publication-recovery.json) covers all 20 cases in the
[storage fault vectors](../../spec/registries/worker-storage-fault-vectors.md#interrupting-the-private-rollback-journal-experiment).

- The three host refusals used a candidate with ordinary random reservations.
  A file could remain after rename if directory sync failed.
  The transport ignored it and replayed the outstanding input.
- The other 17 failures used an isolated control and an instrumented candidate.
  Both reserved the [same test token](experiments/publication-token.patch)
  only on first creation in a fresh private store.
  The [worker hooks](experiments/publication-cuts.patch) interrupted six boundaries,
  kept a store reference alive to refuse close and returned two stat errors.
  The [SQLite probe](experiments/publication-fault.c) refused a write or sync
  in each of four phases.
  None of those failures yielded a closing reply or installed a heap.
  Both input records survived byte for byte.
  A new private heap replayed them in order, produced the control's exact
  outbound bytes and sequence numbers, and published identical metadata at cut two.
  The following restart replayed nothing and the third input observed count two.

For the guest checks, pass the same ARM64 experimental binary used in the
[first sleep measurement](#guest-disk-during-five-first-sleeps) to the
[virtual power driver](virtual-power.md) for `--suite ordinary` and
`--suite writeback`.
This worker has neither the fixed test token nor fault hooks.
The [immediate interruption](evidence/publication-ordinary.json) lost the
unpublished rename on remount.
In the [delayed interruption](evidence/publication-writeback.json) the orphan
survived after a 45-second wait with the daemon stopped.
Both histories replayed all six inputs into a different heap and returned one.
The next boot returned one again without replay.
The saved delayed observations support offline replay of the guest checks.
The immediate report records the checks performed during the run.

A [separate guest run](virtual-power.md#private-journal-transitions) interrupted
both journal transitions before and after SQLite synced the new header.
All four cases replayed six inputs and then resumed without replay.
Physical power loss and measurements on the target storage remain open.

### Unused publication names

The same daemon run makes three fresh copies of one fully closed fixture for the
[matched workload](../../spec/registries/worker-device-write-vectors.md#hub-state-and-resident-reads).
Copying the fixture and adding extra names happen only during test setup.
Each name points to the existing caller and adds 94 serialized bytes in this run.
The driver looks up the original name, warms the caller and measures five more reads.
All three cases produced five answers of one, 25 deliveries, 25 journal appends
(2,390 bytes), five answer releases and 35 hub saves.
Neither worker started or requested a checkpoint during the measured reads.
All names still mapped to the same live reference after restart.

| Extra names | Added state | Hub bytes before reads | Bytes submitted to hub store | Guest disk bytes |
| ---: | ---: | ---: | ---: | ---: |
| 0 | 0 | 6,142 | 258,807 | 4,341,760 |
| 128 | 12,032 | 18,174 | 679,927 | 4,767,744 |
| 2,048 | 192,512 | 198,654 | 6,996,727 | 11,059,200 |

The extra names remained unchanged throughout the five calls.
At 2,048 names the local store resubmitted 192,512 × 35 = 6,737,920 extra bytes.
The guest disk total rose by 6,717,440 bytes.
The independent counters measure different things.
Logical counters include any activity during the opening and closing flush barriers.
The device interval starts after the opening flush.
The matched counts and exact hub deltas support the whole-file explanation for this
fixture, without giving a per-call cost for stores that update individual rows.

## Empty file control

Repeat the direct worker study on the private WAL index build.
After the five direct cycles, keep all workers closed.
In the same snapshots directory, create an empty file at a distinct unused name,
check that its size is zero and remove it within one measurement window.
Use exclusive creation and the same device barriers for each of five repetitions.
This control tests how much disk traffic a transient directory entry can produce
without a database operation.
It cannot assign a particular block to the WAL.

The [new observations](evidence/empty-file-study.json) cover both heap sizes.
The temporary diagnostic driver added the empty file control and kept the original
worker launch, state verification and counter checks.
The [exclusive open change](../../spec/decisions/worker-publication.md) removed the
shared-memory file on every clean launch.
A zero-length WAL still appeared at readiness and disappeared on close.
At both sizes the no-operation control wrote zero bytes.
Each transport cycle, direct launch and empty file control wrote exactly 49,152 bytes.
Creating and deleting a file was sufficient to reproduce the cost in this ext4 guest.
The result does not establish that all filesystems incur that cost.

Run `rust/engine/spec/specgraph impact IH-RECOVERY-OPEN-1` to find the open order
and the tests for exclusion, ownership and recovery.
The [writer tests](../../../endo/ironhorse-store-sqlite/tests/writer_exclusion.rs)
also cover a prior writer that left both sidecars after committing.
Recovery validates the heap and checks the successor token both before and after a fold.

## Reference index work on dirty checkpoints

Follow `rust/engine/spec/specgraph trace IH-RECOVERY-EDGES-1` from the worker
through the page summarizer to SQLite and its tests.
The [page reference checks](../../spec/registries/worker-device-write-vectors.md#page-references)
separate database row mutations from the guest disk measurements above.

As a supplementary local comparison, repeat the array workload from
[the linked object test](test_worker_objects.py) with 100,000 objects.
Update the numeric marker on the first object alone, then in a separate case update
every 128th object's marker without changing its links.
The stride spreads scalar edits over many slot pages while keeping almost all
objects untouched.
Use the same closed seed for each pair of release workers, with fresh copies outside
the timing window.
Alternate the order over six pairs for each case.
Time the explicit checkpoint separately from delivery and sample the WAL before close.
Check the resulting markers after reopening the successor.
Keep this comparison distinct from the block device suite and from the trigger test.

Compare `e254d3047` with `91640253d` in the [native observations](evidence/page-edge-study.json).
Each pair below gives the old and new counts, in that order.
Triggers on separate copies count row mutations, including both deletes and inserts
for reverse references.
WAL lengths come from uninstrumented workers.

| Markers changed | Slot updates | Summary updates | Reverse mutations | WAL bytes |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 5 / 5 | 5 / 3 | 40 / 28 | 2,500,872 / 2,500,872 |
| 782 | 786 / 786 | 786 / 3 | 4,726 / 28 | 5,772,152 / 5,718,592 |

The simpler scalar test in the [SQLite store](../../../endo/ironhorse-store-sqlite/src/lib.rs)
updated three slot pages in both builds.
It went from three summary updates and twenty reverse mutations to zero of either.
Run the current check from the repository root with the following command.

```sh
cargo test --locked --release -p ironhorse-store-sqlite --lib \
  scalar_checkpoint_reuses_unchanged_page_edges -- --nocapture
```

For the separate Linux guest comparison, five incremental counter cycles wrote
2,154,496 bytes before and 2,072,576 after at both payload sizes, a 3.8% reduction.
Five single-byte cycles went from 2,080,768 bytes to 1,994,752 at 16 MiB and
1,998,848 at 100 MiB.
Clean cycles stayed at 245,760 bytes per five.
In the native final-byte test the WAL stayed at 74,192 bytes at 16, 64 and 100 MiB.
A WAL length alone cannot predict guest disk writes.

The native checkpoint timings on a shared host give no consistent speedup.
For one marker the median rose from 23.44 to 26.01 ms and from 20.45 to 23.81 ms
in a second series of six pairs.
For 782 markers it rose from 34.69 to 39.44 ms, then fell from 34.73 to 33.16 ms
in the repeat.

### First outbound drain

The marker fixture returns a new four-element array on each delivery.
In both cases each build submitted 2,400,124 bytes for the
[array section](../../ironhorse-snapshot/src/snapshot_roster.rs) in `small_sections`.
The [worker](../../../thixotrope-ironhorse-worker/src/main.rs) drains outbound messages
after collection.
The [boot bundle](../../../../packages/thixotrope/scripts/bundle-ironhorse-worker.mjs)
returns the old queue and replaces it with an empty array.

To isolate the cost of that allocation, run four successive wake, increment,
checkpoint and close cycles with a synthetic empty queue on the new worker.
Compare the array section byte for byte after each close.
Each variant returned an empty list every time and recovered the counter at four.

| Empty drain | Initial array bytes | After first drain | First WAL bytes |
| --- | ---: | ---: | ---: |
| Return the existing queue | 2,400,028 | 2,400,028 | 86,552 |
| Return a fresh array | 2,400,016 | 2,400,028 | 2,500,872 |
| Swap queues as in the bundle | 2,400,028 | 2,400,040 | 2,500,872 |

Adding twelve bytes changed the entire stored array section on the first drain.
For all three variants the section was unchanged on subsequent cycles and WAL lengths
were 16,512, 12,392 and 12,392 bytes.
Returning the same mutable queue is a diagnostic control only.
The following comparison uses both production bundles to vary the message count.

## Real peer deliveries and array capacity

Trace `IH-RECOVERY-ARRAYS-1` from the trusted boot queue through array tracking,
encoding and the SQLite section writer.
Trace `IH-RECOVERY-RESERVE-1` for the [physical layout](../../spec/decisions/worker-publication.md#sqlite-space-for-changing-array-lengths)
and the comparison with the previous SQL.
Run the two workloads together from the repository root on a native build.

```sh
cargo build --locked --release -p thixotrope-ironhorse-worker
corepack yarn workspace @endo/thixotrope build:ironhorse-bundles
python3 -B rust/engine/targets/native/worker_arrays.py
cargo test --locked --release -p ironhorse-store-sqlite --lib array_reserve -- --nocapture
```

The [host](../../../../packages/thixotrope/scripts/measure-ironhorse-arrays.mjs)
uses the filesystem journal, incremental transport, real OCapN session and both
production boot bundles.
It retains a dense array of 100,000 distinct objects in the guest.
The first measured delivery follows setup and publication, so earlier drains
already occurred.
Each delivery increments a counter and sends either no frames or three
distinguishable markers, one synchronously and two in successive promise jobs.
The host records the whole batch even when empty.
It terminates the worker before committing, wakes it to replay the journal,
checks the ordered bytes and sequence numbers and suppresses duplicate effects.
The replayed worker checkpoints and sleeps.
A final call after reopening checks every object and the counter.

The [resident control](worker_arrays.py) starts with a disposable copy of the closed
seed and reuses one worker for all four inputs and checkpoints.
Triggers on this copy alone record array row updates and the saved array and
meter bytes at each manifest change.
The [comparison](array_results.py) requires identical output, complete meter and
array section digest at every cut.
It also checks the owner and digest of the large array row within the section.

### Observations on December 13

The [previous worker](evidence/worker-arrays-before.json) and the
[worker with reserved space](evidence/worker-arrays.json) ran on arm64 macOS.
Both used the same boot artifacts, limits and encoded inputs.
All twelve pairs matched on live and replayed frame bytes, sequence numbers,
persisted meters and array payload digests.
Every run recovered four increments and all retained markers.
The 2,400,012-byte retained row stayed at offset 47,020 throughout.

Each entry below sums the lengths of newly created WALs sampled before closing
the uninstrumented worker.
The totals exclude seed publication, control copies and verification.

| Frames per delivery | Array updates | First WAL before / after | Four WALs before / after |
| --- | ---: | ---: | ---: |
| 0, 0, 0, 0 | 1 | 2,731,592 / 271,952 | 3,324,968 / 865,328 |
| 3, 3, 3, 3 | 4 | 2,945,832 / 486,192 | 4,120,128 / 1,660,488 |
| 0, 3, 0, 3 | 4 | 2,731,592 / 271,952 | 11,177,688 / 1,339,128 |

The seed section contained 2,447,224 bytes.
Empty batches left 2,447,176 bytes, while three frames left 2,447,248.
The repeated three-frame case changed the contents at the same length.
SQLite already skipped unchanged overflow pages in those later updates.
Alternating batches changed the length by 72 bytes on every transition.
Absorbing the change in spare space reduced total WAL length by 88% in this case.
In the isolated 50,000-item SQLite test, adding one dense item wrote a
1,219,552-byte WAL with the original SQL and 12,392 bytes with the new writer.

This optimization leaves the logical section submission unchanged.
A large shift inside the section or a change beyond the spare capacity can still
require rewriting the large array.
Adding the column to an existing large record also costs a full resize on its
first qualifying write.
The [store tests](../../../endo/ironhorse-store-sqlite/src/lib.rs) exercise rollback
of that addition, earlier SQL on the extended layout and reuse after another resize.
The consumer continues to pin its runtime identity.
WAL lengths do not include the final fold or filesystem journal traffic and cannot
establish production disk throughput or latency.

## Array writes on the guest disk

Run `rust/engine/spec/specgraph trace IH-RECOVERY-RESERVE-1` for the store,
transport and [paired measurement](../../spec/registries/worker-device-write-vectors.md#array-writes-on-the-state-volume).
This comparison tests whether the smaller WAL translates into fewer guest writes
once SQLite folds it into the main database on close.

Use the [same Linux ARM64 toolchain](virtual-power.md#run-the-controller) to build
the worker before the change and the worker with the reserve.
The observed pair used Rust 1.91.1 and revisions `54b541ba7` and `5c6313d27`.
The only Rust source difference was the SQLite store.
Keep the current checkout for the JavaScript harness and both boot bundles.
On a configured builder, the following example creates the pair in a temporary
directory and runs the controller from the checkout.

```sh
(
  set -eu
  scratch=$(mktemp -d)
  trap 'rm -rf "$scratch"' EXIT
  for revision in 54b541ba7 5c6313d27; do
    mkdir "$scratch/$revision"
    git archive "$revision" Cargo.toml Cargo.lock rust-toolchain.toml rust |
      tar -xf - -C "$scratch/$revision"
    (
      cd "$scratch/$revision"
      cargo build --locked --release -p thixotrope-ironhorse-worker \
        --target aarch64-unknown-linux-musl
      cp target/aarch64-unknown-linux-musl/release/thixotrope-ironhorse-worker \
        "$scratch/worker-$revision"
    )
  done
  corepack yarn workspace @endo/thixotrope build:ironhorse-bundles
  PATH="$(brew --prefix e2fsprogs)/sbin:$PATH" \
    python3 -B rust/engine/targets/native/virtual_power.py --suite arrays --accel hvf \
    --kernel /Applications/Docker.app/Contents/Resources/linuxkit/kernel \
    --rootfs "$HOME/ironhorse-guest/rootfs" \
    --baseline-worker "$scratch/worker-54b541ba7" --worker "$scratch/worker-5c6313d27"
)
```

Each boot uses a new 2 GiB ext4 volume and the same read-only system disk.
The [driver](../../../../packages/thixotrope/scripts/measure-ironhorse-arrays.mjs)
keeps the durable transport, heap and worker journal on the measured volume.
Each sample begins asleep before a send and ends asleep after publication,
journal trimming and close.
There is no extra replay, observer trigger or control copy in either guest.
Seed publication, section inspection, final recovery checks and teardown are
outside the measured intervals.
The [checker](array_writes.py) compares the two builds at every delivery,
including the peer inputs and outputs, saved meter and canonical array bytes.
The runtime profiles identify different worker binaries.
Each guest independently verifies the 100,000 retained markers after the last close.

The [paired run](evidence/array-writes.json) used Linux 7.0.14-linuxkit, Node
22.23.4 and QEMU 11.1.2 with HVF and guest flushes enabled.
Both runs measured the baseline first.
Each of the 32 samples per run recorded one worker start and one delivery attempt.
Both no-operation controls recorded one flush and zero bytes written.
The table gives gross guest disk bytes for delivery one and deliveries two to four,
then the total and the sum of pre-close WAL lengths in bytes.
WAL lengths describe some of the same writes and must not be added to disk totals.

| Batches | Worker | First | Next three | Total | WAL lengths |
| --- | --- | ---: | ---: | ---: | ---: |
| Empty | Baseline | 5,816,320 | 2,207,744 | 8,024,064 | 3,292,008 |
| Empty | Reserve | 888,832 | 2,207,744 | 3,096,576 | 824,128 |
| Three frames | Baseline | 6,238,208 | 3,108,864 | 9,347,072 | 3,988,288 |
| Three frames | Reserve | 1,306,624 | 3,108,864 | 4,415,488 | 1,520,408 |
| Alternating | Baseline | 5,816,320 | 18,006,016 | 23,822,336 | 11,210,648 |
| Alternating | Reserve | 888,832 | 3,248,128 | 4,136,960 | 1,343,248 |
| Alternating with shift | Baseline | 5,816,320 | 18,006,016 | 23,822,336 | 11,210,648 |
| Alternating with shift | Reserve | 5,701,632 | 17,694,720 | 23,396,352 | 11,000,528 |

The reserve saved 82.6% of guest disk bytes for alternating batches when the
retained row stayed at offset 47,056.
In the last workload the same row alternated between offsets 47,080 and 47,056.
The owner and row digest stayed constant.
Moving the bytes within a fixed-size record left only a 1.8% saving.
Increasing the trailing reserve would still leave those bytes on different page offsets.

For constant batch sizes all the saving in this run came on the first delivery.
A second run reproduced both alternating totals exactly.
The three-frame baseline rose by 61,440 bytes while all other totals held steady.
Earlier trials before adding the attempt checks also showed a 4,096-byte increase
with the reserve for the last three populated deliveries in one run and a tie in
another.
Do not assume a steady-state benefit for a constant batch size.
These counts include the filesystem journal and database fold.
They do not measure production write rates, physical SSD writes or latency.

## Borrowed Array rows during checkpoint encoding

The [Array encoding requirement](../../spec/registries/worker-array-encoding-vectors.md)
covers two copies on the path from a live machine to SQLite.
The incremental checkpoint used to build a vector of items for every Array before
encoding the section.
It now borrows the same ordered rows as the whole-heap streaming writer
(`a6b452a58`), preserving the single canonical Array section.
SQLite also borrows the validated update buffers for the duration of the write.
Validation still decodes and re-encodes each supplied payload.
A dirty Array section is still encoded and hashed in full, and submitted if it changed.

The earlier `codex/ironhorse-persistent-vm` experiment (`1580e1a0a`) published
changes by owner and depended on a different store layout.
The follow-up on `codex/ironhorse-sparse-array-checkpoints` (`491b8ba58`) wrote
one item for an edit to a two-item Array among 40,256 Map values.
That result depended on separate owner and item records.
It does not establish the cost of editing one element of a single large Array.
This worker keeps the existing heap format and can reopen the predecessor heap.

To check the producer's temporary storage and canonical output, run from the root

```sh
cargo test --locked --release --manifest-path rust/engine/Cargo.toml \
  -p ironhorse-snapshot --lib dirty_array_checkpoint_encodes_borrowed_rows -- --nocapture
cargo test --locked --release -p ironhorse-store-sqlite --lib \
  mixed_arrays_and_arguments_survive_rollback_retry_and_reopen
```

The first test retains 50,000 sparse items, edits a second Array and keeps an empty one.
On the native arm64 release build, the full materialization used 1,600,128 bytes
of item-vector capacity for 50,001 items.
The checkpoint used 64 bytes of owner-view capacity and no owned item vectors.
Both produced the same 1,200,064 bytes, including the empty owner.
These counts describe specific vectors and exclude other allocations and disk traffic.
The second test interrupts the manifest update, checks the previous values after
reopening, retries and compares the resulting heap to a full snapshot.

For a paired timing comparison, build the release worker before and after the
change and pass the two executable paths from the repository root.

```sh
python3 -B rust/engine/targets/native/measure_array_encoding.py \
  --before "$before" --after "$after" --samples 20
```

Each pair starts from the same closed database, alternates execution order and
changes one item of a small Array beside a dense 100,000-item Array.
Only the checkpoint request through its reply is timed.
The comparison checks committed Array and meter bytes, reopens the heap at its
acknowledged token and verifies the edited values and every retained item.

[Two local runs](evidence/array-encoding.json) compared the release build at
`1f6aed1fa` with both copies removed.
The same machine was also running the worker integration suite.
Each run used a fresh seed and twenty timed pairs after a warmup pair.

| Run | Before, median ms | After, median ms | Median paired change, ms | Faster pairs |
| --- | ---: | ---: | ---: | ---: |
| First | 28.53 | 28.02 | +0.04 | 10/20 |
| Repeat | 22.32 | 22.11 | −0.18 | 14/20 |

The paired column takes the median of the individual after-minus-before differences.
Both builds produced identical 2,400,304-byte Array and 78-byte meter payloads.
The timings do not establish a consistent latency improvement.
The demonstrated saving is in temporary copies.
