# Incremental IronHorse checkpoints

This consumer refines [IH-NATIVE-CHECKPOINT-1 and IH-NATIVE-ROLLBACK-1](../../../rust/engine/spec/nodes/native-checkpoint-primitives.md).
It assumes exclusive ownership, durable local transactions and functioning storage.
The durable input journal and the hub's atomic frame effects and sequence watermark
remain the source of delivery recovery between checkpoints.
Only completed deliveries whose output callbacks returned can enter a checkpoint.
The journal regenerates earlier frames with the same sequence numbers after a crash.
This protocol neither moves the outbox into IronHorse nor changes delivery cadence.

## Publication

1. Bootstrap in a disposable incarnation.
   The first explicit checkpoint closes the database and folds the WAL.
   Rename the file into the snapshots directory on the same filesystem and sync the
   directory before publishing its reference and token in worker metadata.
   A crash before publication leaves the journal authoritative and may leave an orphan.
   Reopen the published file in place.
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
   At wake, compare the recovered token before replay or initialization.
   The old token discards the intent, the new token promotes it and any other token fails.
   Repeating recovery must select the same record even if interrupted before journal trim.
   Retire the database and sidecars only when the reference is no longer needed.

## Evidence required

Exercise process death before commit, lost reply after commit, interrupted metadata
publication, journal retention and repeated restart with a nonempty suffix.
Check exactly one guest increment, stable output numbering and recovery after a failed write.
A later cadence checkpoint must retain the same process and database.
Count file copies and whole-file hash calls on the new path including wake.
Runtime pinning must prevent a rebuilt worker from silently adopting incompatible state.
The legacy pinned worker keeps its original immutable snapshot protocol.
These checks cover checkpoint recovery, not a new distributed messaging protocol.

## Reproducing the checkpoint measurement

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

These are medians in milliseconds from one local arm64 macOS run with Node 22.23.4
while other native tests were active.

| Retained payload | Legacy sleep | Incremental sleep | Legacy wake | Incremental wake |
| --- | ---: | ---: | ---: | ---: |
| 1 MiB | 95.40 | 86.87 | 29.24 | 14.22 |
| 16 MiB | 215.99 | 64.20 | 81.08 | 22.74 |
| 100 MiB | 735.68 | 64.21 | 437.62 | 60.48 |

Timings varied with load.
A second set of five cycles at 100 MiB gave medians of 370.61 and 58.35 ms for sleep
and 301.85 and 47.16 ms for wake, in the same column order.
The operation counts were stable for every payload.
The legacy path made ten heap copies, ten whole-file hashes and ten worker starts.
The incremental path made zero heap copies, zero whole-file hashes and five worker starts.
These count host calls and exclude SQLite's own page traffic.
Wake still restores the VM eagerly, so this experiment does not establish lazy object loading.
