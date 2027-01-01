---
affects:
  - IH-RECOVERY-EFFECT-1
  - IH-RECOVERY-INPUT-1
---

# Recover a worker input after an uncertain journal append

[IH-RECOVERY-INPUT-1 and IH-RECOVERY-EFFECT-1](../nodes/worker-checkpoint-recovery.md)
place ownership of each numbered frame with the hub until its destination accepts it.
The destination's journal and its received sequence must agree before dispatch or
duplicate suppression.
A complete line in the filesystem cache may have survived a writer that failed before
syncing the append.

## Retry under the same lease

Start with a trimmed journal at a nonzero absolute base and a retained input.
Have the next append throw before writing, after writing a partial object, immediately
after the closing brace, or after a complete line.
In every case, the connection must withhold acceptance and leave delivery unscheduled.
Before any further use under that lease, restore the last acknowledged journal prefix.
If repair fails, continue to refuse the uncertain suffix.
Retry the numbered input, repeat it once more and send a distinct following input.
Require one copy of each accepted input in order, with the expected absolute length.
The successful append path must keep its cached length without rereading the journal.

## Reopen after writer exit

Start independently with each of the same surviving tails.
A complete object may be recovered even if only its newline was lost.
Separate it from the next append, and discard an incomplete object.
Make the recovered journal file and its directory durable before any recovered entry
can cause dispatch, advance the received sequence or release a duplicate from the hub.
A failed recovery sync must prevent acceptance and allow another attempt.
Retry the original numbered frame and a distinct following frame.
Check journal entries and guest deliveries independently.
Reopen once more to verify the result.
Do not rewrite an intact journal on every wake or sync it on every length query.

## Refusal during journal repair

On a fresh store, refuse the scratch file sync before replacement or the containing
directory sync after replacement for each of the two
[short tails](worker-virtual-power-vectors.md#short-destination-appends).
Require the former failure to leave the original tail and the latter to expose the
repaired bytes without treating them as durable.
Block journal use until retry succeeds.
Check the successful retry sync order, absolute positions, a following append and
another reopen.
Never discard an acknowledged prefix or join a new line to an unterminated record.

These cases concern the single writer and the hub's stable destination sequence.
They confer no duplicate detection on unnumbered calls.
Physical power interruption remains a [separate check](../holes/worker-recovery-power-loss.md).

## Startup with outstanding input

For IH-RECOVERY-INPUT-1, restart without delivering another message.
Seed one healthy worker with a journal suffix and another whose checkpoint
already covers its last input.
The daemon must resume the former and leave the latter asleep, even when
another worker fails during startup.
Run the [daemon recovery test](../../../../packages/thixotrope/test/daemon-journal-recovery.test.js)
in each of the three transport test configurations.
