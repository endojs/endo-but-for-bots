# Incremental IronHorse checkpoints

Start with the [crash consistency decision](../../../rust/engine/spec/decisions/worker-crash-consistency.md)
for the ownership boundaries, interruption cases and review procedure.
This consumer refines [IH-NATIVE-CHECKPOINT-1 and IH-NATIVE-ROLLBACK-1](../../../rust/engine/spec/nodes/native-checkpoint-primitives.md).
It assumes exclusive ownership, durable local transactions and functioning storage.
The durable input journal and the hub's atomic frame effects and sequence watermark
remain the source of delivery recovery between checkpoints.
Only completed deliveries whose output callbacks returned can enter a checkpoint.
The journal regenerates earlier frames with the same sequence numbers after a crash.
This protocol neither moves the outbox into IronHorse nor changes delivery cadence.

## Input journal recovery

The hub retains each numbered frame until the destination accepts it durably.
An append can fail after any part of the record reaches the file.
The current writer remembers the acknowledged prefix and restores it atomically
before the journal can be used again.
After writer exit, a new writer retains complete records, repairs a missing newline
and removes a partial final record.
It syncs the recovered journal and its directory before the transport can suppress
a retry or use a recovered entry for delivery.
This recovery happens once on first journal access under a new store owner.
Ordinary appends still sync their own writes and advance the cached absolute count.
The [journal vectors](../../../rust/engine/spec/registries/worker-journal-append-vectors.md)
exercise both outcomes, including failure during repair.

## Publication

1. Bootstrap in a disposable incarnation and keep the booted state in memory until the
   first explicit checkpoint.
   That checkpoint writes the heap, closes the database and folds the WAL.
   Sync the file, rename it into the snapshots directory on the same filesystem and
   sync the directory before publishing its reference and token in worker metadata.
   A crash before publication leaves the journal authoritative and may leave an orphan.
   If publication is part of sleep, leave the file closed until the next wake.
   If publication is part of cadence, reopen the file in place to continue delivery.
2. The worker announces its current manifest token and reserves a distinct next token.
   For subsequent checkpoints, persist an intent in worker metadata with that next token,
   delivered journal cut, outbound sequence base and hub delivery watermark.
   Keep the previous complete record and all journal entries until the outcome is known.
3. Only after that write succeeds, request an explicit checkpoint with the reserved token.
   SQLite commits the token with the dirty heap rows, allocator state, indexes and manifest
   under WAL with FULL synchronization.
   This transaction selects the matching metadata atomically.
   Ordinary disconnect, termination or a failed crank must never commit live changes.
4. On success, promote the matching intent durably before trimming the journal.
   On any uncertain result, discard the incarnation and wait for its exit before reopening.
   Retain SQLite sidecars across crashes.
   Wake opens the published database in place, without a host copy or whole-file hash.
   Supervised restore validates the manifest, identity, small state and arena geometry.
   It reads the free list and the pages needed to attach the VM.
   The VM fetches remaining slot pages and chunk extents from the same SQLite store on
   first use.
   The session keeps that store alive through checkpoint and releases it before close.
   A worker can die between writing the complete commit frame and syncing the WAL.
   The next worker can read that frame from the kernel cache.
   On supervised resume, disable automatic and close-time folds before reading the database.
   Under exclusive ownership sync the opened WAL if nonempty, then sync its directory.
   Even an empty WAL needs its name to be durable before startup repairs or live commits.
   A large commit can start overwriting the main file before the worker replies.
   If a sync fails, stop before readiness and retain both files, the records and the journal.
   After success restore normal folding and the automatic checkpoint threshold.
   This requires a worker with the [early sync checks](../../../rust/engine/spec/registries/worker-storage-fault-vectors.md#wal-creation-on-reopen).
   An older pinned binary retains its original open sequence.
   At wake, compare the recovered token before replay or initialization.
   Follow the [recovery decision table](../../../rust/engine/spec/registries/worker-recovery-vectors.md).
   The old token discards the intent, the new token promotes it and any other token fails.
   Repeating recovery must select the same record even if interrupted before journal trim.
   Retire the database and sidecars only when the reference is no longer needed.
5. Once recovery is resolved, a worker can sleep by terminating its incarnation if the
   published checkpoint still covers every completed delivery and there is no new outbound.
   This clean sleep preserves the committed token, worker metadata and journal.

A deferred read can fail during execution.
In that case the worker exits without completing the request or reporting a guest halt.
The transport retains the failed input for replay.
A successful wake cannot establish that every unread row is intact.

## Evidence required

Exercise process death before commit, lost reply after commit, interrupted metadata
publication, journal retention and repeated restart with a nonempty suffix.
Check exactly one guest increment, stable output numbering and recovery after a failed write.
A later cadence checkpoint must retain the same process and database.
Check that first publication for sleep exits once and that clean sleep skips checkpointing.
Count file copies and whole-file hash calls on the incremental path, including wake.
Runtime pinning must prevent a rebuilt worker from silently adopting incompatible state.
The legacy pinned worker keeps its original immutable snapshot protocol.
The [host check](../../../rust/engine/spec/registries/worker-storage-fault-vectors.md#older-single-file-snapshots)
after successful writer exit requires the private WAL to be absent before copying
the main database.
If the WAL survives or cannot be inspected, keep the previous snapshot and journal.
An in-place checkpoint retains both files and can recover from its WAL.
These checks cover checkpoint recovery, not a new distributed messaging protocol.

## Measuring the host checkpoint protocols

From the repository root after installing the workspace dependencies, run

```sh
cargo build --locked --release -p thixotrope-ironhorse-worker
node packages/thixotrope/scripts/measure-ironhorse-checkpoints.mjs
```

Each case keeps a Uint8Array alive while incrementing a counter.
The script checks the counter and both ends of the array, including after the last wake.
It uses the same release binary for both protocols, hiding incremental support from
the supervisor for the legacy control.
The five timed cycles exclude bootstrap, first publication and message delivery.

These medians in milliseconds are from a local arm64 macOS run with Node 22.23.4
while other native tests were active.
They compare the two host protocols before the introduction of lazy supervised wake.
See [demand reads](#demand-reads-on-supervised-wake) below for the later change.

| Retained payload | Legacy sleep | Incremental sleep | Legacy wake | Incremental wake |
| --- | ---: | ---: | ---: | ---: |
| 1 MiB | 59.10 | 33.37 | 15.55 | 10.28 |
| 16 MiB | 80.18 | 31.85 | 34.00 | 11.33 |
| 100 MiB | 286.87 | 30.23 | 216.20 | 44.91 |

Timing depends on host load and the operating system's page cache.
The operation counts were stable for every payload.
The legacy path made ten heap copies, ten whole-file hashes and ten worker starts.
The incremental path made zero heap copies, zero whole-file hashes and five worker starts.
These count host calls and exclude SQLite's own page traffic.
Both protocols used eager VM restore in this run.

The current benchmark also records a `heapCopySamples` entry for each completed
database copy.
It counts the source bytes consumed by the existing hash while the store is
exclusively owned.
It pairs the hash with the copy by path and distinguishes the private database
copied at snapshot from the published one copied at wake.
The [copy measurements](../../../rust/engine/targets/native/device-writes.md#logical-heap-copy-bytes)
keep this logical work separate from guest disk traffic.
These observations are confined to the benchmark.
Reading supervisor status does not hash heaps or perform file-size lookups.

### Wake and sleep with no incoming work

The same script also publishes one increment and closes the worker.
The following observations use the earlier eager reader.
It runs five incremental wake and sleep cycles without delivering a message.
It checks the journal and metadata after each cycle and verifies the guest counter and
both ends of the buffer on a final untimed wake.
Warmup must observe a checkpoint request and a write to the worker's state files before
the script resets its counters.

| Retained payload | Median wake | Median sleep | Starts | Checkpoint requests |
| --- | ---: | ---: | ---: | ---: |
| 16 MiB | 13.83 ms | 1.32 ms | 5 | 0 |
| 100 MiB | 41.03 ms | 2.36 ms | 5 | 0 |

Neither case copied or hashed a whole heap or wrote the worker metadata or journal.
These are local host-operation counts.
Each wake starts a process.
SQLite page traffic and unrelated background writes require separate measurements.
A monitoring command that sends a guest message belongs in the delivery workload,
even if the user considers the session idle.

The [guest disk measurements](../../../rust/engine/targets/native/device-writes.md)
include SQLite and filesystem traffic for both protocols with the current reader.
Selecting exclusive locking before reading the SQLite application ID now keeps the
WAL index in memory on clean reopen.
A clean incremental cycle still wrote 49,152 bytes on ext4 at both payload sizes.
An [empty file control](../../../rust/engine/targets/native/device-writes.md#empty-file-control)
matched that cost without starting the worker.

The [daemon comparison](../../../rust/engine/targets/native/device-writes.md#daemon-and-hub)
found that inspecting sleeping workers left them asleep.
Releasing answers from earlier calls woke both workers during an interval without
new application requests.
Conversely, five guest reads on resident workers caused 25 deliveries without a wake.
Track starts, deliveries and checkpoints independently when investigating a service's
write rate.
The [matched hub comparison](../../../rust/engine/targets/native/device-writes.md#unused-publication-names)
shows how this checkout resubmits even unused publication names on every hub save.
The result depends on the local whole-file store.

The [worker comparison](../../../rust/engine/targets/native/device-writes.md#reference-index-work-on-dirty-checkpoints)
separates reference index writes from the first outbound drain.
In a synthetic empty queue, replacing the queue changed the entire 2.4 MB array
section on the first delivery only.
With a [real peer](../../../rust/engine/targets/native/device-writes.md#real-peer-deliveries-and-array-capacity),
alternating zero and three frames resized the array section by 72 bytes each time.
Reserving space inside the SQLite record reduced the four WAL lengths combined
from 11,177,688 to 1,339,128 bytes.
Both workers produced identical frame bytes and saved meters.
The runtime pin still applies when changing executables.

The [paired guest disk run](../../../rust/engine/targets/native/device-writes.md#array-writes-on-the-guest-disk)
also counted journal and database writes through close.
The reserve saved 82.6% over four alternating deliveries with a fixed row offset.
Moving that unchanged row by 24 bytes per delivery reduced the saving to 1.8%.

## Measuring a final-byte edit

The [sparse checkpoint benchmark](../../../rust/engine/targets/native/measure_sparse_checkpoint.py)
uses the worker protocol directly with a synthetic boot script.
From the repository root, build both release workers and run the same Python 3 script
against the chosen worker and the incremental baseline at `e532f851b`.
The historical table uses eager restore for both builds.

```sh
cargo build --locked --release -p thixotrope-ironhorse-worker
python3 -B rust/engine/targets/native/measure_sparse_checkpoint.py

baseline_dir=$(mktemp -d)
git worktree add --detach "$baseline_dir/checkout" e532f851b
(
  cd "$baseline_dir/checkout"
  cargo build --locked --release -p thixotrope-ironhorse-worker \
    --target-dir "$baseline_dir/target"
)
python3 -B rust/engine/targets/native/measure_sparse_checkpoint.py \
  --worker "$baseline_dir/target/release/thixotrope-ironhorse-worker"
```

Each timed trial creates a fresh database, publishes it, wakes a fresh worker process,
runs a delivery that increments the final byte of a retained Uint8Array and explicitly
checkpoints with the reserved token.
The first delivery includes garbage collection and synthetic outbound extraction.
The publication timer includes the explicit checkpoint, worker exit, file sync, rename
and directory sync.
After the timed checkpoint, the script reopens the heap and checks the committed token,
the array length and byte markers at the ends, adjacent to them and in the middle.
A separate trial at each size uses SQLite triggers to count submitted chunk rows and their
blob lengths even when a submitted value is identical.
The script reports the binary and boot script hashes, the runtime boot fingerprint, the
meter identity and the configured limits.

Each timing is the median of five trials on arm64 macOS 26.6.2 with the U1 meter.
Cells show the initial baseline → eager worker with bounded writes.
Staged boot bytes include the database and its sidecars at the ready message.
Wake times include starting the process and eager SQLite restore with the operating system
page cache left intact.
The experiment omits host journal and metadata work, application dispatch and application
output callbacks.
It measures wall-clock time and logical row submissions independently of SQLite page I/O.

| Cost | 16 MiB | 64 MiB | 100 MiB |
| --- | ---: | ---: | ---: |
| Boot to ready (ms) | 104.67 → 14.71 | 230.95 → 23.88 | 350.24 → 27.48 |
| First publication (ms) | 3.60 → 60.99 | 5.89 → 245.50 | 7.72 → 379.62 |
| Wake to ready (ms) | 15.71 → 15.14 | 36.14 → 33.84 | 45.75 → 42.53 |
| First delivery (ms) | 0.87 → 0.81 | 0.70 → 0.85 | 0.70 → 0.82 |
| Final-byte checkpoint (ms) | 7.81 → 0.87 | 25.37 → 1.11 | 42.28 → 1.02 |
| Staged boot bytes | 34,294,000 → 156,568 | 136,040,944 → 156,568 | 212,351,152 → 156,568 |
| Chunk rows updated | 257 → 1 | 1,025 → 1 | 1,601 → 1 |
| Submitted chunk payload (bytes) | 16,794,686 → 17,470 | 67,126,334 → 17,470 | 104,875,072 → 17,472 |

Deferring bootstrap persistence lowers startup time and staged disk use, while the first
explicit publication takes on the cost of writing and closing the heap.
Subsequent final-byte checkpoints update one chunk row at every tested size.
The WAL size immediately after the final-byte checkpoint was 74,192 bytes for both builds
at every size.
The script samples the WAL while the writer still holds the database open.
WAL length therefore misses the reduction in rows and bytes submitted to SQLite here.

## Demand reads on supervised wake

The [wake vectors](../../../rust/engine/spec/registries/worker-wake-vectors.md)
use the existing lazy snapshot reader on supervised resume.
The standalone worker still restores eagerly.
Both paths use the same heap format and meter.
A TypedArray or DataView element access now reads the selected backing range.
The first trial with lazy restore alone still fetched 16,731,556 bytes for a one-byte
edit of a 16 MiB array because the getter requested the entire backing.

Run `rust/engine/spec/specgraph worker-check` for the read counts.
The [read test](../../../rust/engine/targets/native/test_worker_reads.py) uses separate
processes with the same test build and a closed copy of the same seed for each eager
control.
The table reports bytes requested through SQLite's `xRead` on the database and WAL
on arm64 macOS 26.6.2.
It includes metadata reads.
These counts do not measure physical disk traffic.

| Phase | 16 MiB | 100 MiB |
| --- | ---: | ---: |
| Eager startup through ready | 16,895,044 | 105,099,076 |
| Supervised startup through ready | 265,468 | 265,468 |
| Idle close | 0 | 0 |
| Scalar delivery and final-byte edit | 0 | 0 |
| Explicit checkpoint | 49,152 | 49,152 |
| Close after checkpoint | 73,728 | 73,728 |
| Reopen successor through ready | 257,276 | 257,276 |
| Verify markers including the middle byte | 69,212 | 69,212 |

The final byte shares a tail extent already loaded during restore.
Access to a cold interior byte can require another extent.
The probe checks the committed markers and the successor token after reopen.

The timings below use the uninstrumented release worker and the final-byte benchmark
above, comparing `37d6b6dab` against `29533bc5f`.
Each cell gives the two medians in milliseconds across five fresh processes per build
with the operating system page cache left intact.

| Phase | 16 MiB | 64 MiB | 100 MiB |
| --- | ---: | ---: | ---: |
| Wake through ready | 19.40 → 14.42 | 35.91 → 14.83 | 43.78 → 13.96 |
| First delivery | 1.42 → 1.41 | 1.37 → 1.48 | 1.39 → 1.55 |
| Checkpoint | 1.28 → 1.27 | 1.39 → 1.31 | 1.39 → 1.41 |

A 100 MiB final-byte edit still submits one chunk row of 17,472 bytes.
Neither these timings nor the read counts establish a bound on total resident memory.
The VM still allocates the logical chunk arena and restores small state and free lists.
Large object graphs, many independent buffers and collection can require additional
page reads.

## Waking a linked object graph

The [object probes](../../../rust/engine/targets/native/test_worker_objects.py)
retain 100,000 objects in a chain.
One fixture retains only the head.
The other also keeps all the objects in an array.
Each fresh worker returns only the head marker, 99,999.
The SQLite reads below use the same instrumentation as the byte fixture.

| Bytes | Head only | Array |
| --- | ---: | ---: |
| Closed database | 6,606,848 | 9,007,104 |
| Eager startup through ready | 6,488,132 | 8,888,356 |
| Supervised startup through ready | 127,044 | 8,921,124 |
| Supervised first delivery | 6,393,856 | 0 |
| Supervised close | 0 | 0 |

In the array fixture, [restoring array entries](../../../rust/engine/ironhorse-vm/src/interp/persist.rs)
validates the instance referenced by every value.
With only a head reference, nearly all the reads move to the first delivery.
The worker [collects before taking outbound frames](../../../rust/thixotrope-ironhorse-worker/src/main.rs)
and the [full collector](../../../rust/engine/ironhorse-vm/src/gc.rs) traces the entire chain.
The first delivery has already touched the chain before the outbound hook reads its marker.
Neither shape shows a reduction in total reads through that delivery.
Use `rust/engine/spec/specgraph impact IH-RECOVERY-OBJECTS-1` for the affected code and checks.

### Manifest queries through the first delivery

The [SQLite store](../../../rust/endo/ironhorse-store-sqlite/src/lib.rs) checks
that a committed manifest exists before returning a slot page, chunk extent or
free segment.
On an exclusive connection with a private page cache it can reuse a successful
check until the next commit or migration attempt.
It drops the check before starting either transaction, including one that fails.
The transaction reads its own durable predecessor and the first subsequent point
read validates the manifest again.
A SQLite URI can select a shared cache, so URI opens still check each point read.
The stored bytes, format and restore validation are unchanged.

On December 13, we compared the release worker at `6f23d0fb9` with the same
worker using this change.
The [first run](../../../rust/engine/targets/native/evidence/object-wake.json) and
[repeat](../../../rust/engine/targets/native/evidence/object-wake-repeat.json)
used separate seeds on macOS arm64.
Within each run the two builds read copies of the same closed database per shape.
The probes count executed statements, including queries served by SQLite's cache.
Both runs returned the expected marker and token and preserved the file digest.

| Shape and phase | Prior manifest queries | New manifest queries | Slot page queries in both |
| --- | ---: | ---: | ---: |
| Head through ready | 14 | 4 | 7 |
| Head first delivery | 1,171 | 0 | 1,171 |
| Array through ready | 1,185 | 4 | 1,178 |
| Array first delivery | 0 | 0 | 0 |

This saves 1,181 manifest lookups and decodes per object workload.
It leaves the underlying SQLite file read volume unchanged in both comparisons.
The worker still checks array entries at startup and traces the graph at collection.

For timing, run the ordinary workers with warm file caches and one warmup each.
Alternate the order of the two workers over 20 pairs per shape.
Start the clock before launching the process and stop at the first delivery reply.
The medians below include startup.
File preparation, result checks and shutdown fall outside the interval.

| Shape | Run | Prior median, ms | New median, ms | Pairs with earlier reply |
| --- | ---: | ---: | ---: | ---: |
| Head | 1 | 42.83 | 41.34 | 17 of 20 |
| Head | 2 | 48.50 | 48.69 | 9 of 20 |
| Array | 1 | 54.21 | 52.01 | 16 of 20 |
| Array | 2 | 60.54 | 57.13 | 15 of 20 |

The array workload improved in both runs.
The head-only workload showed no consistent latency improvement.
These measurements do not establish a change in production latency.

To reproduce this comparison, build the release worker on each revision.
Build both disposable probes with the same version of
[the SQL observer](../../../rust/thixotrope-ironhorse-worker/tests/sqlite-fault/sqlite-fault.c)
using its sibling `build.py`.
Pass the four executable paths to the [driver](../../../rust/engine/targets/native/measure_object_wake.py).

```sh
python3 -B rust/engine/targets/native/measure_object_wake.py --samples 20 \
  --baseline "$BASE" --candidate "$CANDIDATE" \
  --baseline-probe "$BASE_PROBE" --candidate-probe "$CANDIDATE_PROBE"
```

## Inbound text delivery

Trace `IH-RECOVERY-TEXT-1` in the [worker recovery node](../../../rust/engine/spec/nodes/worker-checkpoint-recovery.md)
for the default-limit regression `native worker decodes repeated 23000-byte text arguments at default limits`.
From the repository root with workspace dependencies installed, build the release worker and its
boot bundles and run the regression by its title.

```sh
cargo build --locked --release -p thixotrope-ironhorse-worker
yarn workspace @endo/thixotrope build:ironhorse-bundles
yarn workspace @endo/thixotrope test:ironhorse test/ironhorse/scenarios.js \
  --match='native worker decodes repeated 23000-byte text arguments at default limits'
```

An independent probe on the earlier decoder decoded an 8 KiB ASCII string at default limits.
In one crank it also decoded sixteen 1 KiB strings and joined them, while decoding the same
16 KiB as one string exhausted the heap.
The real daemon likewise delivered the sixteen strings in one call twice and checked lengths
and endpoints on both replies.
For `n` ASCII bytes, copying every growing prefix into a fresh UTF-16 chunk writes
`2 × (1 + … + n) = n(n + 1)` bytes before allocation overhead.
At 16,384 bytes that is 268,451,840 bytes, already above the 256 MiB chunk ceiling.
Collecting the decoded pieces and joining them once removes that growing-prefix copy pattern.

The controlled daemon comparison used fresh scratch state, the same release worker and peer,
and boot bundles that differed only in the decoder's string assembly.
Both used a 1,000,000-slot ceiling, a 256 MiB chunk ceiling and 10,000,000 computrons per crank.
The earlier boot halted with `HeapExhausted` on the first 16,384-byte or 23,000-byte argument.
The changed boot returned the checked scalar at both sizes and completed three consecutive
23,000-byte arguments on one vat with tiny calls interleaved.
At 64 KiB the changed boot halted with `MeterAbort` under default limits.
The same call returned the checked scalar with 50,000,000 computrons and the same memory
ceilings.
This is a limit observation for the full delivery path in this fixture.

SES still hardens the decoded pipe frame before enqueueing it.
The [isolated hardening check](../../../rust/engine/spec/nodes/worker-checkpoint-recovery.md#inbound-frame-hardening)
measures that per-byte work on a preallocated view.
The isolated decoder probe measures text assembly, while the daemon comparison includes
journalling, frame handling, decoding and the guest reply.
Comparisons with timings from a different runtime require matching the boot identity, limits,
workload and measurement boundaries.

Changing the decoder changes the pinned boot identity.
Use fresh state for the changed bundle under the current pinning protocol.
Existing state requires its original pinned runtime unless a separate compatibility procedure
is available.
The earlier guest interruption reports used the preceding boot bundle.
A [fresh-state rerun](../../../rust/engine/targets/native/virtual-power.md#repeat-with-the-batched-text-decoder)
with the changed boot matched the earlier recovery outcomes across 55 guest boots and
20 abrupt stops in the ordinary, SQLite, partial-fold and flush suites.

## Tokyo checkpoint protocol measurements

On December 13, 2026, the Tokyo evaluation ran the
[host protocol benchmark](../scripts/measure-ironhorse-checkpoints.mjs)
from pushed revision `1b7d43d892ebe738a83a72edc70b112bd4779946` in scratch storage
isolated from production state.
Both protocols used the same release worker built with the pinned Rust 1.97.1 toolchain.
The benchmark used the revision's default engine limits.
The fixture retains one `Uint8Array` and a counter, and checks the counter and array endpoints.
The scalar workload increments the counter before each timed sleep and wake.
The idle workload wakes and sleeps an already published checkpoint without delivering messages.
Each row records five timed cycles after untimed setup.
The [archived samples](../../../rust/engine/targets/native/evidence/tokyo-checkpoints.json)
include the individual timings and the heap copy samples.

| Retained payload | Workload | Protocol | Median sleep, ms | Median wake, ms | Logical heap bytes copied in five cycles |
| --- | --- | --- | ---: | ---: | ---: |
| 1 MiB | Scalar | Legacy | 25.97 | 15.30 | 11,919,360 |
| 1 MiB | Scalar | Incremental | 7.00 | 10.70 | 0 |
| 16 MiB | Scalar | Legacy | 82.01 | 61.88 | 170,434,560 |
| 16 MiB | Scalar | Incremental | 5.97 | 9.29 | 0 |
| 100 MiB | Scalar | Legacy | 345.66 | 271.10 | 1,058,119,680 |
| 100 MiB | Scalar | Incremental | 7.80 | 11.55 | 0 |
| 16 MiB | Idle | Incremental | 0.99 | 11.10 | 0 |
| 100 MiB | Idle | Incremental | 1.07 | 10.54 | 0 |

Each legacy row recorded ten copies and ten whole-file hashes, one of each
on sleep and one of each on wake per cycle.
The copy lengths come from counting the bytes read by the whole-file hash
paired with each copy.
These lengths describe logical file data.
The incremental scalar rows recorded zero heap copies and whole-file hashes,
five worker starts compared with ten for legacy, and five snapshot requests in both modes.
Both incremental idle rows recorded five worker starts, with zero snapshot requests,
heap copies, whole-file hashes, and metadata or journal writes.

The run measured these host transport operations on a synthetic fixture.
The results give no measurement of physical device writes, full daemon or production
session behavior, or crash recovery.
The later native durability experiments use separate fixtures and evidence.

### December 14 rerun

Tokyo repeated the protocol benchmark at `57f2953a1e959f5364fb4f029c6685798964bc0e`
with a release worker built using Rust 1.97.1 and fresh scratch state.
This revision includes the checked WAL directory sync on open and the batched text decoder.
The [rerun packet](../../../rust/engine/targets/native/evidence/tokyo-checkpoints-57f2953a1.json)
retains all five timing samples per phase in each protocol row and the logged results of two
additional checks at the same revision.

| Retained payload | Workload | Legacy median sleep / wake, ms | Incremental median sleep / wake, ms | Legacy logical bytes copied in five cycles |
| --- | --- | ---: | ---: | ---: |
| 1 MiB | Scalar | 26.01 / 16.33 | 6.66 / 10.30 | 11,919,360 |
| 16 MiB | Scalar | 85.05 / 58.23 | 6.99 / 11.82 | 170,434,560 |
| 100 MiB | Scalar | 354.05 / 263.74 | 7.24 / 11.20 | 1,058,119,680 |
| 16 MiB | Idle | — | 0.91 / 11.05 | — |
| 100 MiB | Idle | — | 0.89 / 10.72 | — |

In both runs the scalar legacy path made ten copies, ten whole-file hashes and ten worker
starts across the five cycles at each size.
The scalar incremental path made zero heap copies and whole-file hashes and started five
workers, with five snapshot requests in each protocol.
The incremental idle rows again recorded zero snapshot requests and zero worker metadata
and journal writes, with five worker starts at each size.
The incremental scalar medians ranged from 6.66 to 7.24 ms for sleep and 10.30 to
11.82 ms for wake over the tested sizes.
The timings start after untimed first publication.
Each scalar delivery settles before its timed sleep, and the subsequent wake opens the
committed checkpoint with no delivery pending.

The [final-byte benchmark](#measuring-a-final-byte-edit) also ran directly against the
candidate worker on Tokyo with its benchmark limits of 100 million crank computrons,
two million slots and a 512 MiB chunk ceiling.
Each size used five timed trials with fresh databases and a separate SQLite observer trial.
The publication phase includes the initial checkpoint, worker exit, file sync, rename and
directory sync.
In each trial the driver checked the edited byte, retained markers and committed token
after reopening the heap.

| Retained payload | Boot to ready, ms | First publication, ms | Wake to ready, ms | First delivery, ms | Final-byte checkpoint, ms | Open WAL length, bytes | Submitted chunk payload, bytes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 16 MiB | 42.83 | 96.33 | 9.52 | 1.17 | 1.87 | 74,192 | 17,470 |
| 64 MiB | 113.33 | 336.57 | 7.64 | 1.11 | 1.88 | 74,192 | 17,470 |
| 100 MiB | 165.47 | 547.30 | 7.66 | 1.22 | 1.76 | 74,192 | 17,472 |

First publication grew from 96.33 to 547.30 ms as the retained array grew from 16 to
100 MiB.
The subsequent final-byte checkpoint submitted one chunk row at each size.
The WAL column measures file length immediately after the checkpoint while the worker
still holds it open.
The observer counts the logical blob bytes submitted for the chunk row.
Physical storage writes require separate instrumentation.

The [inbound text regression](#inbound-text-delivery) passed on Tokyo in 4.7 s.
It checked two 23,000-byte ASCII arguments and one mixed-width Unicode argument at default
limits.
The 64 KiB result at 10 and 50 million computrons comes from the earlier local probe.

These are fixture measurements in fresh state.
Hosted sessions, interruption under load and reuse of existing state with a different
executable or boot bundles still require separate staging and validation.
Existing state continues to require the pinned executable and both boot bundles.
