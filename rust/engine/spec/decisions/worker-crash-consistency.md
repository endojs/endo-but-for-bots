---
id: worker-crash-consistency
kind: decision
status: decided
affects: [IH-RECOVERY-BOOT-1, IH-RECOVERY-INPUT-1, IH-RECOVERY-EFFECT-1, IH-RECOVERY-OPEN-1, IH-RECOVERY-HEAP-1, IH-RECOVERY-CUT-1, IH-RECOVERY-INTENT-1, IH-RECOVERY-STORAGE-1, IH-RECOVERY-RESYNC-1, IH-RECOVERY-REPLAY-1, IH-RECOVERY-FOLD-1, IH-RECOVERY-FAULT-1, IH-RECOVERY-COPY-1, IH-POLICY-BOOT-1, IH-POLICY-REQUEST-1, IH-POLICY-STOP-1, IH-NATIVE-CHECKPOINT-1, IH-NATIVE-ROLLBACK-1]
sources: [worker-baseline, ironhorse-baseline]
---

# How to preserve a vat across a crash without copying its heap

## Decision

Treat recovery as a property of the entire delivery path.
For every acknowledged input, be able to identify the durable state that will
either reproduce its effects or show that they were already committed.
At every instruction boundary, including during recovery itself, assume the
process could stop permanently.
A new process has only what survives on storage.
It must reach the same guest state and ordered effects as uninterrupted execution,
or stop with the evidence needed for another attempt.

This argument assumes one fenced writer per identity, a compatible pinned runtime,
deterministic replay, atomic replacement of individual records and storage that
honors successful file, directory and transaction syncs.
Assume the storage directories and their ancestors are already durably installed.
Require a contiguous journal whose absolute base and end bracket the selected cut.
Missing inputs below that cut are safe only to the extent the selected heap covers them.
Progress also requires working storage and eventual scheduling.
See the [qualification limits](../holes/worker-recovery-power-loss.md) for actual
devices, newly created directories and images outside these assumptions.

## Which durable fact establishes what

| Owner | Durable fact | What it permits |
| --- | --- | --- |
| Sender or hub | Numbered frame with its bytes and destination | Retry until the receiver owns it durably. |
| Thixotrope input store | Absolute journal base and contiguous accepted inputs | Acknowledge acceptance and rediscover work after a restart. |
| Thixotrope hub | Source session watermark and the effects of the accepted frames committed together | Discard duplicate source frames and retry queued destination frames. |
| IronHorse | SQLite main file plus WAL, with the token and matching guest state in one committed transaction | Identify which heap survived at the stable reference. |
| Thixotrope transport | Published record and, while necessary, a proposed record | Select the input position and both output and delivery positions belonging to that heap. |

The [native rollback rule](../nodes/native-checkpoint-primitives.md) separates
execution from checkpointing.
The [worker policy](../nodes/checkpoint-policy.md) decides when a checkpoint
command may write.
The [consumer contract](../nodes/worker-checkpoint-recovery.md) governs when it
is safe to forget inputs.
Never infer a durable cut from guest quiescence, receipt of an ordinary delivery
reply, the newest filename or the number of times an input has executed.

## Check the invariants at each handoff

1. **Acceptance.** Until the journal append is durable the sender keeps its copy.
   Recover or repair a surviving tail before using it to acknowledge a retry.
   Startup must discover an unconsumed suffix even if no more messages arrive.
   Check [same-writer retry and new-writer recovery](../registries/worker-journal-append-vectors.md)
   separately.
2. **Execution.** Drain the scheduled work for the input before exposing its
   ordered batch to the hub.
   Discard a failed incarnation before another delivery or checkpoint.
   An unreadable deferred row cannot be treated as a successful empty read.
   Preserve the input on failure.
3. **Effects.** The hub can commit effects before the next heap checkpoint.
   The old heap and retained inputs must reproduce the exact source session,
   frame bytes and sequence numbers, including jobs run after the initial call.
   Compare these [before duplicate suppression](../registries/worker-effect-replay-vectors.md).
   The hub retains its queued copy until the destination has durably accepted it.
   Check the destination journal and guest result independently.
   This argument applies to the local replayable hub protocol.
   Arbitrary irreversible calls outside that protocol need a separate durability argument.
4. **Publication.** Select a cut only after the output callbacks for the completed
   prefix have succeeded.
   A record binds the heap reference, committed token, absolute next input index,
   outbound sequence base and last delivered hub sequence.
   Always move all five fields together.
   The hub's own source watermark can already be ahead of the saved outbound base.
5. **Reclamation.** Delete an input prefix only after durable publication covers it.
   Never discard a WAL to make a heap appear closed.
   Never prune an unconsumed suffix or release the last referenced heap.
   After pruning, recovery must work without those inputs, even during an
   [interrupted fold](../registries/worker-virtual-power-vectors.md#fold-after-journal-trimming).

## Walk the crash boundaries

On first publication the private file has no published predecessor.
Close and check the fold, sync the standalone file, rename it into the stable
directory and sync the directory before publishing the record.
Until publication, bootstrap from pinned sources and replay the complete journal.
A leftover file alone grants no authority to trim.
The [legacy immutable path](../registries/worker-storage-fault-vectors.md#older-single-file-snapshots)
also requires a closed, self-contained database before it can copy a main file.

On each supervised reopen take exclusive ownership with automatic and close-time
folds disabled.
Verify the WAL file, sync its bytes if nonempty and sync its directory in either case.
Only after success allow startup repairs, folding and a ready reply.
A failed sync must leave both files available to the next owner.
After those checks a failed restore can safely fold the WAL on close, provided
the next owner can recover the same committed state.
This sequence requires a worker built with the early sync checks.
A host upgrade cannot add it to a previously pinned executable.
SQLite can copy pages from a large transaction into the main file before replying.
If the WAL name then disappears, a partially overwritten predecessor and an intent
are insufficient to reconstruct the already trimmed prefix.
This is why a directory sync at reply time would be too late.
Check the [open sequence](../registries/worker-storage-fault-vectors.md#wal-creation-on-reopen)
even on an otherwise idle wake.

For a later checkpoint let P be the published record and N the proposed record
at the same stable reference.
The [publication decision](worker-publication.md) describes the storage operations.
Check the following cases in order, including stops on both sides of each sync.

| Last step reached | What a fresh owner may use |
| --- | --- |
| Before N is durably prepared | P and its complete suffix. Do not issue the commit on failed preparation. |
| Intent durable, commit may have started | Keep P, N and the journal. Reopen and let the recovered token choose. |
| Commit reply lost or WAL file sync uncertain | Still keep both candidates. The worker reply cannot authorize trimming on its own. |
| Matching reply and required syncs succeeded | Publish N atomically. If publication was interrupted, either retain the intent or find N already published. |
| N published, trim incomplete | Start at N's absolute cut even if earlier entries are still present. |
| Trim durable, connection closes or WAL folds | N must be recoverable from the stable heap and WAL alone for the covered prefix. |

After an uncertain outcome wait for the old writer to exit.
Repeat the supervised open sequence before reporting the recovered token.
Apply the [token decision table](../registries/worker-recovery-vectors.md) before
dispatch, promotion or pruning.
An unknown token, missing published heap, incompatible runtime or invalid intent
requires refusal.
If confirmation fails during recovery, preserve the records and retry the same
decision after another reopen.

For example, P covers inputs through index 3 and N through index 5.
Input 6 has already arrived.
With P, replay inputs 4, 5 and 6 using P's outbound base.
With N, replay only input 6 using N's base.
If the hub already accepted frames from 4 and 5, the P replay must reconstruct
their original identities and bytes.
A second stop between selecting N and pruning cannot turn 4 and 5 into new work.

## How to review a change

Run these commands from the repository root after [setup](../README.md).

```sh
graph=rust/engine/spec/specgraph
"$graph" impact worker-crash-consistency
"$graph" trace IH-RECOVERY-CUT-1
"$graph" trace packages/thixotrope/src/core/durable-worker-transport.js
"$graph" suspect
"$graph" holes
```

For each changed handoff, name the old owner, new owner, atomic operation and
first step that can destroy the old copy.
Update the requirement and its failure vectors first.
Follow the impact report through production code, both boot bundles where applicable,
the [recovery mappings](../../targets/native/recipes/worker-recovery.json) and checks.
Trace changed sources back to their other requirements.
Show why a second interruption leaves a permitted state.
Check rejection paths by deliberately presenting a wrong token, offset or effect.
A passing end-state counter alone can hide duplicated frames or missing journal data.

```sh
python3 -B rust/engine/targets/native/workflow.py audit
python3 -B -m unittest discover -s rust/engine/targets/native -p 'test_*.py'
"$graph" check checkpoint-policy
"$graph" worker-check
node --test rust/engine/spec/test-cli.mjs
```

Use the [fault vectors](../registries/worker-storage-fault-vectors.md) to distinguish
returned errors from a process killed before or after the operation.
For storage changes run the affected [fresh guest suites](../../targets/native/virtual-power.md)
and compare raw files on remount before opening them.
Record what was observed, which boot selected which token, actual replay counts,
frame comparisons and the limits of the experiment.
Offline evidence checks verify previously recorded observations.
They cannot establish how a new executable or another physical device behaves.

Reconcile changed decision and hole links with their requirements and witnesses.
Only then use `specgraph review <record-id> --by <role> --reason "<evidence and limits>"`.
The review stamp tracks requirement text.
It does not replace review of source diffs, prove an executable ran or close a hole.

## Alternatives

Copying the entire database at every checkpoint provides a separate predecessor
file but still requires agreement with the journal and the hub.
An in-place commit without an intent can leave a new heap paired with the old cut.
An outbox inside the VM would move ownership of transport and retry policy into
the engine.
The chosen design uses recoverable input, explicit heap tokens and the hub's
durable queue to coordinate separate local commits.
