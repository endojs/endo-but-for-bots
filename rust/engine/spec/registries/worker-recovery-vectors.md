---
affects:
  - IH-RECOVERY-INTENT-1
  - IH-RECOVERY-REPLAY-1
---

# Selecting the recovery record in Thixotrope

[IH-RECOVERY-REPLAY-1 and IH-RECOVERY-INTENT-1](../nodes/worker-checkpoint-recovery.md)
govern this choice.
The consumer reads the published snapshot P and optional pending intent N from metadata.
The worker reports the committed heap token after SQLite recovery and the
[recovery sync](worker-storage-fault-vectors.md#writer-exit-before-wal-sync).
Until readiness, preserve both records and the entire untrimmed journal.
Only the consumer knows the input position, outbound base and hub watermark for each token.
Select these fields together before replaying any input.

| Published | Pending | Heap token | Action |
| --- | --- | --- | --- |
| None | None | Fresh | Bootstrap and replay the full journal. |
| P | None | P | Keep P and replay its suffix. |
| P | N | P | Cancel N, retain the journal and replay P's suffix. |
| P | N | N | Publish N before trimming through its cut, then replay N's suffix. |
| P | Either | Neither | Stop before replay or journal pruning. |
| None | N | Any | Stop because N has no predecessor. |
| P | Invalid N | Any | Stop even when the token matches P. |

A valid intent names the same database as P and a distinct successor token.
A missing or malformed token cannot select an incremental checkpoint.
An engine using the legacy snapshot protocol has no tokens and no pending intent.
Keep its existing restore behavior.

Exercise both choices with P at cut one, N at cut two and three accepted inputs.
After recovery from P the next frame has sequence two.
After recovery from N the next frame has sequence three.
Repeat the restart without new input, including after a metadata write that succeeded
before journal pruning.
For each rejected choice, check that the worker cannot dispatch input, publish either
candidate or trim any journal entry.
Include a mismatched reference, a repeated predecessor token and an invalid token.

Run `rust/engine/spec/specgraph impact IH-RECOVERY-REPLAY-1 IH-RECOVERY-INTENT-1` to find the transport,
store and tests.
The [worker check](../README.md#trace-the-crash-recovery-path) exercises the real
transport under all three SES configurations and restarts the native worker.
