# Incremental IronHorse checkpoints

This consumer refines [IH-NATIVE-CHECKPOINT-1 and IH-NATIVE-ROLLBACK-1](../../../rust/engine/spec/nodes/native-checkpoint-primitives.md).
It assumes exclusive ownership, durable local transactions and functioning storage.
The durable input journal and the hub's atomic frame effects and sequence watermark
remain the source of delivery recovery between checkpoints.
Only completed deliveries whose output callbacks returned can enter a checkpoint.
The journal regenerates earlier frames with the same sequence numbers after a crash.
This protocol neither moves the outbox into IronHorse nor changes delivery cadence.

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
   Restore eagerly reads and validates the heap, then moves the decoded slot and chunk
   vectors into the VM.
   A worker can die between writing the complete commit frame and syncing the WAL.
   The next worker can read that frame from the kernel cache.
   Before reporting a token on resume it must sync a nonempty WAL and its directory.
   If either sync fails, keep the intent and journal for another attempt.
   At wake, compare the recovered token before replay or initialization.
   Follow the [recovery decision table](../../../rust/engine/spec/registries/worker-recovery-vectors.md).
   The old token discards the intent, the new token promotes it and any other token fails.
   Repeating recovery must select the same record even if interrupted before journal trim.
   Retire the database and sidecars only when the reference is no longer needed.
5. Once recovery is resolved, a worker can sleep by terminating its incarnation if the
   published checkpoint still covers every completed delivery and there is no new outbound.
   This clean sleep preserves the committed token, worker metadata and journal.

## Evidence required

Exercise process death before commit, lost reply after commit, interrupted metadata
publication, journal retention and repeated restart with a nonempty suffix.
Check exactly one guest increment, stable output numbering and recovery after a failed write.
A later cadence checkpoint must retain the same process and database.
Check that first publication for sleep exits once and that clean sleep skips checkpointing.
Count file copies and whole-file hash calls on the incremental path, including wake.
Runtime pinning must prevent a rebuilt worker from silently adopting incompatible state.
The legacy pinned worker keeps its original immutable snapshot protocol.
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
They compare the two host protocols with the updated worker.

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
Wake includes eager VM restore.

### Wake and sleep with no incoming work

The same script also publishes one increment and closes the worker.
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
A wake still starts a process and reads the heap.
SQLite page traffic and unrelated background writes require separate measurements.
A monitoring command that sends a guest message belongs in the delivery workload,
even if the user considers the session idle.

## Measuring a final-byte edit

The [sparse checkpoint benchmark](../../../rust/engine/targets/native/measure_sparse_checkpoint.py)
uses the worker protocol directly with a synthetic boot script.
From the repository root, build both release workers and run the same Python 3 script
against the current worker and the incremental baseline at `e532f851b`.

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
Cells show baseline → current.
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
