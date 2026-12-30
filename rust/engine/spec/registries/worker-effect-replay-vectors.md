---
affects:
  - IH-RECOVERY-EFFECT-1
  - IH-RECOVERY-INPUT-1
  - IH-RECOVERY-REPLAY-1
---

# Worker effect replay vectors

These vectors verify [worker input, effects and replay](../nodes/worker-checkpoint-recovery.md)
at the boundary described in the [effect replay check](../holes/worker-effect-replay.md).
Run them through the native worker, durable worker transport, production hub, filesystem
store and ordinary daemon startup.

## Seed and observation

Create two durable vats in one daemon, a counter and a recorder.
The recorder starts with an empty list and appends every marker it receives, including repeats.
The counter starts at zero, holds the recorder capability and exposes a qualifying input
called `incrAndFanOut`.
Send it once with `E.sendOnly`.
It increments the count and schedules the following calls to the recorder in order.

| Call | Marker arguments |
| --- | --- |
| In the method | `("sync", 1n)` |
| In a runnable Promise job | `("job", 1n)` |
| In a job chained to that Promise | `("nested", 1n)` |

Publish both guest facets during setup so the driver can read their state later.
Use the endpoint session for the trigger and probes, with no remote client or start notices.
Shut down the seed daemon before copying the state directory for each run.
Record each vat's checkpoint token and cut, the counter's outbound base and hub watermark,
and the recorder's destination sequence baseline.
Require the counter's outbound base and hub watermark to agree and both journal suffixes
to be empty.
Disable cadence checkpoints and idle sleep so interruption occurs against the published
predecessor.
Require the recorder to be asleep before the input and at the first live append to its
journal.

Capture each complete counter batch caused by the qualifying input immediately before
the hub sink receives it.
Each record consists of the source session, the actual sequence number assigned by the
transport, and a copy of the full frame bytes.
Select the batch by the input being dispatched, including during startup replay.
Decode frames separately to identify the three marker sends and check their order.
Compare the entire ordered batch with the uninterrupted run, including any accompanying
protocol frames, using the captured bytes without re-encoding.
Require the same number of frames, contiguous sequence numbers starting one past the
seed's counter outbound base, and byte-for-byte equality at every position.

Read the recorder's actual journal after each interruption and after startup completes,
before sending state probes or checkpointing.
Compare its marked input records against the uninterrupted run by absolute journal index,
destination delivery sequence, and raw frame bytes.
The destination journal has its own numeric sequence and forwarded encoding.
Require exactly one record for each marker and compare each recorder frame with the
uninterrupted recorder frame.
The recorder's state must independently report the exact ordered list of all three
markers, and the counter must report `1n`.
Use the normal guest methods to read these values only after the journal assertions.
Those probes can add journal traffic.

## Interruption vectors

Use a synchronous boundary followed by parent `SIGKILL`, as in the subprocess
reliability tests.
Read durable state after the child exits.
Let `W` be the seed's source watermark and `L` the last actual source sequence in the
uninterrupted batch.
At every live interruption, require the same qualifying input in the counter journal
at the seed's cut and require the published counter checkpoint to equal the seed's.
Compare the initial live batch against the uninterrupted batch in all four cases.

| Run | Live boundary | Durable outcome |
| --- | --- | --- |
| Uninterrupted | Allow the counter delivery and handoffs to finish. | Source watermark `L` and all three marker inputs in the recorder journal. |
| Before hub commit | At the first batch-triggered hub write, before delegating to the filesystem store. | Source watermark `W`, no queued marker frames and no recorder marker inputs. |
| After hub commit | Just after that hub write returns, before it can forward any frame. | Source watermark `L`, all three queued marker frames in order and no recorder marker inputs. |
| After first destination append | Just after the first marker is durably appended to the recorder journal, before returning acceptance to the hub. | Source watermark `L`, exactly the first recorder marker input and its matching hub queue head still present ahead of the remaining marker frames. |
| Failed destination append | Write the complete first recorder line, inject an error before sync and stop after the store reports failure, before acceptance. | Source watermark `L`, all three markers queued and exactly the first line visible in the recorder journal. |

For the last two rows, compare the retained queue head's bytes and destination sequence to the
journaled first marker.
In the committed outbox the tail may still be awaiting sequence assignment.
The committed hub record must contain the full batch before the first destination append.

Restart each interrupted run without a trigger, lookup, read, explicit wake or incoming
connection, and interrupt startup before the regenerated counter batch enters the sink.
Compare the complete recorded batch and require the counter's predecessor and qualifying
journal input to remain recoverable.
The hub can drain committed destination work while it reattaches sessions, before the source
replays.
At each repeated stop, the recorder journal's marker records must form a prefix of the
uninterrupted list with the same bytes and identities.
Repeat the startup interruption once more.
Then allow startup to complete without traffic, observe the replay batch, and check the
source watermark, destination journal and guest state against the uninterrupted run.
For committed cases this checks the bytes of frames the sink will suppress, and the
destination checks exercise acceptance of an already-journaled head.

After those comparisons, sleep both vats to checkpoint and close their delivered state.
Record their published tokens, cuts, journal lengths and outbound bases.
Restart again and wait for normal readiness, with the observations armed and before any
probes.
Require no qualifying counter dispatch or batch, no additional recorder marker appends,
and no change to the recorded tokens, cuts, journal lengths or outbound bases.
Then read both facets and require the same count and recorder list.

## Witness implementation

Run the serial AVA vectors in
[`test/ironhorse/reliability.js`](../../../../packages/thixotrope/test/ironhorse/reliability.js)
beside the existing `SIGKILL recovery at` loop.
The test uses `launch` and `readCheckpointState` and reads the recorder journal and its
hub queue from the same state directory.
Keep observations for each subprocess outside its cloned state directory so they survive
a kill without influencing recovery.
Use readiness and delivery observations to synchronize reads and fail explicitly if a
requested stop is missed.

The fixture runs in
[`test/ironhorse/process-daemon.mjs`](../../../../packages/thixotrope/test/ironhorse/process-daemon.mjs).
Add setup and commands for the two facets alongside `kill-at` and `read`.
Extend the `increment` selector and the `engine.start` delivery wrapper so the qualifying
input identifies batch observations in both live dispatch and startup replay.
Wrap `store.setHubState` and the recorder's `appendJournal` using the existing
`boundary` helper.
Scope the hub-store stop to the write offering the target source watermark and full queued
marker list, and call the real methods in live order on both sides of each boundary.

Observe the numbered batch at `onFrames`, where
[`daemon.js`](../../../../packages/thixotrope/src/core/daemon.js) calls
`holder.sink.deliverBatch(frames)`.
The [test daemon](../../../../packages/thixotrope/test/ironhorse/observed-daemon.mjs)
redirects just its hub import to a [wrapper](../../../../packages/thixotrope/test/ironhorse/observed-hub.mjs).
The wrapper copies the transport's frames before passing the originals to the real sink.
The production daemon and delivery path require no observation hooks.
The existing `onOutboundBatch` engine wrapper sees the bytes before the transport assigns
identities.
Use
[`hub.js`](../../../../packages/thixotrope/src/net/hub.js)'s `deliverBatch` and `flushOutbox`
and [`durable-worker-transport.js`](../../../../packages/thixotrope/src/core/durable-worker-transport.js)'s
`connection.write` to locate the persistence and acceptance boundaries.
Run the new tests in the existing native `test:ironhorse` lane.

## Remaining coverage

The failed-append case checks a complete unsynced line still visible after process death.
The [journal vectors](worker-journal-append-vectors.md) exercise other surviving tails
and both kinds of retry separately.
Process death preserves the operating system cache.
Physical power loss, torn writes and interruption inside the filesystem replacement or
SQLite commit remain in the [power-loss coverage gap](../holes/worker-recovery-power-loss.md).
The counter run interrupts recovery of the predecessor before or after hub publication.
The [checkpoint selection vectors](worker-recovery-vectors.md) cover a pending heap intent
and a lost SQLite commit reply.
A turn interrupted inside dispatch or cleanup, explicit finalizer-generated output,
external peers, and multiple destinations require separate vectors.
