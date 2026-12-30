---
id: worker-checkpoint-recovery
kind: behaviour
target: rust
prefix: IH-RECOVERY
depends: [native-checkpoint-primitives, checkpoint-policy]
---

# Recover a worker and its journal position together

## Contract

A single supervised Rust worker owns a compatible SQLite heap.
Its consumer owns a durable input journal, checkpoint metadata and an ordered hub sink.
The worker announces the current and reserved successor tokens as lowercase hexadecimal.
A checkpoint request names that successor and specifies whether to close the file.
A result identifies the committed token.
A disconnected caller must reopen to discover the outcome.
Assume durable local transactions, a filesystem honoring sync and one fenced writer.
This profile uses the ordinary native checkpoint API and the worker's own dispatch adapter.

## Requirements

- **IH-RECOVERY-BOOT-1** — Pin the executable, boot script and peer bundle before starting.
  Fence abandoned writers before removing disposable incarnations.
  Bootstrap once on a new private heap and reapply limits on restore.
  Refuse a missing published file, incompatible profile or unknown committed token before
  dispatching input.
- **IH-RECOVERY-INPUT-1** — Durably append accepted input before dispatch.
  Keep the absolute journal index and hub delivery watermark across truncation.
  Restart must rediscover an unconsumed journal suffix without a new message.
  An append error leaves the frame with the sender.
  Under the current lease, restore the acknowledged prefix before using that journal.
  On reopen, separate complete records from a torn tail and make the recovered journal
  and its directory durable before using its entries for replay or duplicate suppression.
- **IH-RECOVERY-FRAME-1** — Use the SES hardener installed by the worker boot bundle
  to harden the decoded inbound frame record before enqueueing it on an open pipe.
  For a dense byte view without additional own properties, avoid creating a descriptor
  object per index or permanently recording its index names.
  Preserve the frame, view and prototype invariants in the isolated frame checks.
- **IH-RECOVERY-TEXT-1** — Decode inbound text with the existing fallback's results
  and errors, including mixed-width UTF-8, without copying the accumulated prefix
  for each decoded code point.
  Through the local durable hub and the installed boot and peer, a fresh vat must
  handle two successive 23,000-byte ASCII string arguments with 1,000,000 slots,
  256 MiB of chunk capacity and 10,000,000 computrons per crank.
  Preserve the wire encoding and ordinary metering.
- **IH-RECOVERY-EFFECT-1** — Complete dispatch, runnable jobs and scheduled cleanup rounds
  before taking ordered frames from the trusted bootstrap.
  The consumer assigns stable sequence numbers and commits the hub watermark with frame
  effects before forwarding.
  Replay from the same checkpoint and journal must reproduce the same ordered frame
  bytes with the same source session and sequence numbers before hub deduplication.
  Each destination must accept each effect exactly once, including when recovery
  repeats after a journal append and before the hub removes its queued copy.
  A failed dispatch must not checkpoint its writes.
- **IH-RECOVERY-ARRAYS-1** — Taking an outbound batch must leave the next
  delivery with an empty queue and preserve unrelated guest arrays.
  For identical inbound frames from the same checkpoint, keeping the worker
  resident or restoring between deliveries must produce the same ordered frame
  bytes and metering state at every cut.
  Include deliveries producing no frames and changes in batch size.
  Measure how often the stored array section changes and its size separately
  from the cost of the first drain and from writes to the log.
  During [incremental encoding](../registries/worker-array-encoding-vectors.md),
  borrow Array items from the live machine and submit validated section updates
  to SQLite without duplicating their payloads.
  Preserve the canonical section bytes, digest and retry behavior.
- **IH-RECOVERY-RESERVE-1** — A small change in the length of a large stored
  array section must permit reuse of the unchanged, aligned part of the record.
  On the [SQLite workload](../registries/worker-device-write-vectors.md#array-record-capacity)
  use fewer WAL bytes than replacing the unreserved record at every size change.
  The [paired guest test](../registries/worker-device-write-vectors.md#array-writes-on-the-state-volume)
  must also reduce aggregate block writes across complete wake and sleep cycles
  with alternating batch sizes and an aligned retained array.
  Measure [shifts of unchanged rows](../registries/worker-device-write-vectors.md#interpreting-array-shifts-in-application-traffic)
  across a real workspace edit separately without assuming the same saving.
  Preserve canonical section bytes, hashes, meter and heap version, including
  when an earlier writer reopens the store.
  Change storage layout only within an authorized write transaction.
  A failed checkpoint must leave the previous layout and contents recoverable.
- **IH-RECOVERY-INVENTORY-1** — Initialize the workspace inventory in a single
  worker evaluation and preserve an existing inventory on restart.
  Keep the factory source intact across transport, including non-BMP characters.
  Do not introduce intermediate journal entries or persisted staging variables.
  On retained boots that copy decoded prefixes, bound the source pieces and reduce
  [first sleep storage](../registries/worker-device-write-vectors.md#workspace-inventory)
  on the supervisor fixture without additional workspace deliveries.
  Measure first sleep storage separately on boots that join decoded pieces.
  Leave journal replay, boot identity and SQLite durability unchanged.
- **IH-RECOVERY-IDLE-1** — In a settled daemon, inspecting cached worker status must
  leave sleeping vats asleep and must not send guest messages or request checkpoints.
  Measure delivery, wake, checkpoint and storage activity separately.
  A guest query is a delivery even when it returns an unchanged value.
  Distinguish queries on an already resident worker from queries that start a worker.
  Keep journal repair and startup recovery outside the settled observation.
  Report cumulative counts and monotonic elapsed milliseconds by full worker ID
  for the [transport phases](../registries/worker-device-write-vectors.md#per-worker-timings).
  Keep a transport's measurements across sleep and restart of its worker process.
  Drop them on retirement and start fresh with a new daemon.
  Keep timing out of the heap, journal, replay decisions, metering and guest messages.
  Report outstanding journal repair and pending transport work so a worker cannot appear idle
  solely because none of the completed counts advanced.
  For [service observations](../registries/worker-device-write-vectors.md#passive-service-windows),
  keep worker activity separate from device accounting and reject comparisons
  that cross process generations or lose device identity.
  Pair [published heap sizes](../registries/worker-device-write-vectors.md#published-heap-size-and-elapsed-time)
  with a single worker's restore or sleep only when the sleeping endpoint is stable.
  Keep replay separate from restore and count final snapshot time inside sleep.
  Measure [control socket writes](../registries/worker-status-write-vectors.md)
  separately from local inspection and reuse one connection within a window.
- **IH-RECOVERY-OPEN-1** — An exclusive SQLite heap owner must keep the WAL index
  private to its connection on a normal reopen of a closed heap.
  Do not create a shared-memory index on that path.
  Refuse a second writer, read-only connections and unrelated databases.
  Keep the WAL and its recovery rules intact, including after another writer exits.
  The next owner must see the published token and contents.
- **IH-RECOVERY-HEAP-1** — On initial publication, close the SQLite database, sync the file,
  rename it into its stable directory and sync the directory before publishing the reference.
  Thereafter explicitly commit dirty heap rows and the reserved token in one transaction.
  A disposable bootstrap defers writing the booted state to the first explicit checkpoint.
  A first publication for sleep must not restart a process just to terminate it.
  Later cadence checkpoints keep the worker alive.
  Waking an unchanged published heap and sleeping again without delivery leaves its token,
  journal and metadata untouched after any necessary recovery.
  A one-byte write to an existing large buffer must not dirty untouched prefix extents.
  Neither wake nor checkpoint copies or hashes the whole database on this path.
  Disconnect and ordinary shutdown discard speculative changes.
- **IH-RECOVERY-EDGES-1** — A checkpoint must keep each source page's stored
  outgoing targets and the reverse index equivalent to its committed references.
  A dirty page with byte-identical targets in an existing indexed heap must not
  rewrite its summary or its reverse index rows.
  Persist the changed page itself and advance the index epoch with the manifest.
  Install missing summaries even when empty, replace changed targets and remove
  rows for discarded source pages.
  Index repairs, rollback and reopen must preserve the same query answers as a
  full derivation from the committed heap.
- **IH-RECOVERY-CUT-1** — Before an in-place commit, durably retain both the last published
  record and the proposed token, reference, delivered input cut, outbound sequence base and
  hub delivery watermark.
  Require all output callbacks covered by that cut to have succeeded.
  Require a matching reply and successful storage syncs before publishing the proposal.
  Publish it durably before pruning any journal entries.
  Failed preparation must not request a commit.
- **IH-RECOVERY-REPLAY-1** — After any uncertain outcome, wait for writer exit, reopen with
  WAL recovery and match the manifest token before replay.
  The previous token cancels the intent and the reserved token promotes it.
  Reject any other token.
  Repeated interruption of recovery must preserve the same selection, including a snapshot
  at cut zero and a retained journal prefix after publication.
  Never reclaim a database while its published reference is needed.
- **IH-RECOVERY-INTENT-1** — An intent requires a published predecessor, the same database
  reference and a distinct valid token, even when the heap carries the predecessor token.
  Reject an invalid intent before replay, promotion or journal pruning.
- **IH-RECOVERY-STORAGE-1** — Stop publication on a failed write, rename or sync.
  No failed preparation may request an in-place heap commit.
  No failed promotion may trim the journal.
  On each supervised reopen, establish the WAL name durably under exclusive ownership
  before a write or fold can overwrite any part of the published predecessor.
  This includes startup repairs, automatic checkpoints and cleanup on a failed open.
  A sync after the commit reply would be too late for an automatic checkpoint.
  A failed WAL sync must leave the intent and untrimmed journal available for recovery.
  A failed fold of the first checkpoint must leave the private heap unpublished.
  A failed trim must preserve the absolute positions of every unconsumed input.
  On reopen, an incomplete final WAL transaction leaves its predecessor visible.
  A complete durable transaction must survive a partial fold into the main file.
  The token and guest contents must agree before replay starts.
- **IH-RECOVERY-FOLD-1** — Once the consumer publishes an in-place checkpoint and
  removes its covered journal entries, a stop during the last connection's fold must
  preserve the published token and heap contents at the stable reference.
  Resume from that cut with the same outbound base and hub delivery watermark.
  Never depend on replay of a removed input.
  Check this even when the [surviving main page](../registries/worker-virtual-power-vectors.md#incomplete-main-page-after-trimming)
  contains bytes from both versions and the committed WAL survives intact.
- **IH-RECOVERY-COPY-1** — For a pinned worker using the older single-file protocol,
  wait for successful writer exit and establish that the private database has no WAL
  sidecar before hashing or copying it.
  If the WAL survives or the check fails, preserve the prior publication and journal.
  In-place checkpoints keep the database and WAL together.
- **IH-RECOVERY-RESYNC-1** — On supervised resume, acquire the exclusive writer lock
  and verify that the opened WAL exists as a regular file.
  Sync its contents if nonempty, then sync its directory even for a newly created empty WAL.
  A complete commit frame can be visible in the operating system cache even if the
  previous writer stopped before sync.
  Complete both applicable checks before schema maintenance, folding or reporting readiness.
  If a sync fails, exit without a ready reply and preserve the main file and surviving WAL.
  The consumer retains the candidate records and journal for another attempt.
- **IH-RECOVERY-WAKE-1** — Supervised resume reads the state needed to attach the
  heap and validate its identity before readiness.
  Read slot pages and chunk extents as needed without decoding unrelated buffer payloads.
  Keep the ordinary standalone restore path as an eager control.
  Clean shutdown, a small scalar change and a bounded buffer edit must not require a full
  payload read just to release or commit the heap.
  A valid checkpoint must yield the same guest observations, budgets, output order,
  collection and finalization behavior as eager restore.
  Keep checkpoint writes and later reads paired with the same store and generation.
- **IH-RECOVERY-FAULT-1** — Preserve profile, schema, manifest and small-state checks
  at open and validate deferred records when read.
  If a required row cannot be read, stop the incarnation without completing the affected
  request, checkpointing its changes or reporting a deterministic guest halt.
  Keep the failed input available for recovery from the last committed token.
- **IH-RECOVERY-OBJECTS-1** — Report the cost of waking an object graph separately
  from the cost of reading a byte buffer.
  Distinguish reads needed to validate restored references from reads during the
  first delivery, which includes collection and cleanup.
  Use the same validation and collection rules as a production delivery.
  Count [manifest queries](../registries/worker-wake-vectors.md#manifest-lookups)
  separately from point reads and file traffic.
  On a validated, exclusively owned heap, repeated point reads between writes
  must not issue one additional manifest query per row.

## Vectors

### Reading a working set

Use the [supervised wake vectors](../registries/worker-wake-vectors.md).
Measure reads before readiness separately from execution, collection and publication.

### Inbound frame hardening

Use the actual worker boot bundle with a preallocated 64 KiB, 256 KiB or 1 MiB
`Uint8Array`, both alone and as the value of a frame record.
Run each case with a fresh property-name table and again with the table exhausted.
Check that the view is nonextensible, its prototype frozen and the frame record frozen.
The [existing SES regression](../../ironhorse-vm/tests/harden_large_bytes.rs) supplies
the work bounds for this fixture.
Require zero new names, fewer than 1,024 additional live slots, less than one computron
and fewer than 32 bytes of chunk growth per input byte within the default worker budget.
These checks isolate hardening and the subsequent observations.
They exclude frame allocation, dispatch compilation, base64 decoding, guest handling
and collection, so they cannot establish a message size limit.
The [native hardener](native-uint8array-harden.md) has its own work contract.

### Inbound text decoding

Send two 23,000-byte ASCII arguments in order to one fresh vat through the local
durable hub using the release worker, installed SES boot, peer and default limits.
Use the observed application argument size as the regression fixture.
Measure larger arguments separately under the configured limits.
Check the argument length and endpoint characters in the vat and return a scalar
for each call.
Send mixed-width Unicode and check exact text equality in the vat.
The [delivery regression](../../../../packages/thixotrope/test/ironhorse/scenarios.js)
runs with the built artifacts in the integration check.
Record their identities when comparing different boots.
Use the [measurement decision](../decisions/worker-measurements.md) for the
separate decoder parity and delivery observations.

### Recovering an uncertain append

Use the [worker journal vectors](../registries/worker-journal-append-vectors.md).
Check retry in the original process separately from recovery by a new writer.

### Replaying a batch

Use the [multi-frame replay vectors](../registries/worker-effect-replay-vectors.md).
Observe the transport's actual numbering before the hub can ignore a duplicate.
Compare the destination's journal separately, because forwarding can transform a frame.

### Interrupted storage operations

Use the [storage fault vectors](../registries/worker-storage-fault-vectors.md).
A failed durability operation cannot authorize a subsequent publication step.
If a rename or database commit could have happened, recover from the complete record
visible on reopen and the heap token before allowing replay.
Check host errors separately from recovery of controlled SQLite images.
Run the [virtual interruption vectors](../registries/worker-virtual-power-vectors.md)
to check the same records after losing the entire guest page cache.

Use the [state disk workload](../registries/worker-device-write-vectors.md)
to distinguish idle traffic, unchanged wakes and dirty sleeps.
Count virtual block writes separately from host operations.

### Choosing the journal position

Use the [recovery decision table](../registries/worker-recovery-vectors.md) for
selection and rejection cases.
See the [consumer recovery protocol](../../../../packages/thixotrope/designs/ironhorse-incremental-checkpoints.md)
and the [source and test recipe](../../targets/native/recipes/worker-recovery.json).

## Decisions

Start with the [end-to-end recovery argument](../decisions/worker-crash-consistency.md)
and check each handoff before changing the order of writes or acknowledgments.

See the [worker publication decision](../decisions/worker-publication.md).

## Open questions

The [fault coverage gap](../holes/worker-recovery-power-loss.md) tracks untested failures.
