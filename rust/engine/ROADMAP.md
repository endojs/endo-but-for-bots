# Persistent IronHorse

## Current goal — SpecGraph and checkpoint performance across Thixotrope and IronHorse

Prioritize this work on `codex/ironhorse-incremental-checkpoints`, branched from
`bots/llm` at `e23f7f57fc2b9348fd1882073bf52c55a43323b6`.
Keep the other roadmap milestones on `codex/ironhorse-persistent-vm` and their
dedicated branches.
This branch covers the specification, implementation and measurement of the worker's
recovery path and the costs it incurs in both projects.

Write down each behavior before changing it.
A maintainer changing a requirement must be able to find the affected production code,
callers and tests across both projects, then verify the change against that requirement.
Start with the [recovery path](spec/README.md#trace-the-crash-recovery-path).
Run `rust/engine/spec/specgraph impact IH-RECOVERY-HEAP-1` for a worked example.

**Research goal — lightweight sleeping vats.**
Aim for zero additional private heap payload for a pristine vat and a small private checkpoint
for a vat that forwards one capability and can revoke it.
Count shared runtime storage, host routing records and peak worker memory separately.
The [lightweight vat study](targets/native/research/lightweight-vats.md) tracks the separate
storage experiments.
The [offline delta measurements](targets/native/research/vat-delta.md) quantify the storage
cost of exact SQLite reconstruction against same-vat and shared reference images.

- [x] Make [crash consistency](spec/decisions/worker-crash-consistency.md) traceable
  across the journal, hub, worker, SQLite store and checkpoint policy.
  Run `specgraph impact worker-crash-consistency` and review every affected handoff.
  The CLI tests check the implementation and test links and reject stale recovery reviews.
- [x] Start [impact analysis from a changed document](spec/README.md#start-from-a-changed-document).
  Follow all vector registries to their requirements and mapped code and tests.
  Check their declarations and the links from requirements with `specgraph doctor`.
  Trace the durable intent write and the adapter request with `IH-RECOVERY-CUT-1`.
  The worker check now exercises startup rediscovery of a journal suffix under all
  three SES configurations.
- [x] Trace the Rust worker, both boot bundles, the Thixotrope journal, hub, SQLite heap
  and recovery tests from the [recovery requirements](spec/nodes/worker-checkpoint-recovery.md).
  Check the source and test anchors in CI and run the real worker and transport.
- [x] Specify [when a worker may commit](spec/nodes/checkpoint-policy.md), test the
  policy independently, challenge it with mutations and use it in the production worker.
  `impact IH-POLICY-BOOT-1` shows both the policy and the worker that calls it.
- [x] Avoid whole database copies and hashes on incremental wake and sleep.
  Defer the supervised boot write, skip redundant restarts and clean checkpoints,
  reuse decoded arenas and restrict buffer writes to the affected extents.
  [Measurements](../../packages/thixotrope/designs/ironhorse-incremental-checkpoints.md)
  cover repeated scalar edits and the last byte of a 100 MiB buffer.
- [x] Give Thixotrope a [recovery decision table](spec/registries/worker-recovery-vectors.md)
  and independent rejection checks linked to the transport that applies it.
  Keep publication and journal ownership in the consumer.
- [x] Check repeated wake and sleep without deliveries at 16 and 100 MiB.
  Trace the [worker frame checks](spec/nodes/worker-checkpoint-recovery.md#inbound-frame-hardening)
  through the SES bundle separately from the native VM hardening pilot.
- [x] Compare [multi-frame replay](spec/holes/worker-effect-replay.md) before hub
  duplicate suppression and check the destination journal across repeated restarts.
- [x] Exercise ten host file errors, a refused WAL write and reconstructed SQLite
  images in the [storage fault vectors](spec/registries/worker-storage-fault-vectors.md).
- [x] Verify recovery when SQLite refuses a WAL sync, the first close fails to sync
  the main file, or a worker exits just before WAL sync.
  A surviving WAL and its directory must be synced before the consumer can trim.
  Trace the [startup check](spec/registries/worker-storage-fault-vectors.md#writer-exit-before-wal-sync)
  with `impact IH-RECOVERY-RESYNC-1`.
- [x] Establish the [WAL name on supervised reopen](spec/registries/worker-storage-fault-vectors.md#wal-creation-on-reopen)
  before startup writes or folding can damage the published predecessor.
  Inject both sync failures and compare the surviving files after cleanup.
  A new worker is required for this guarantee.
- [x] Limit supervised reads of a large retained buffer across wake, idle sleep,
  first delivery, sparse update, checkpoint and reopen.
  [SQLite read requests](../../packages/thixotrope/designs/ironhorse-incremental-checkpoints.md#demand-reads-on-supervised-wake)
  through readiness fell from 105,099,076 to 265,468 bytes for the 100 MiB fixture.
  Trace `IH-RECOVERY-WAKE-1` and `IH-RECOVERY-FAULT-1` for budget and output parity
  and replay after an unreadable extent.
  The VM still allocates the logical chunk arena and restores free lists and side tables.
  Object-heavy heaps and full collections can touch many more pages.
- [x] Compare [two object graphs](../../packages/thixotrope/designs/ironhorse-incremental-checkpoints.md#waking-a-linked-object-graph)
  at 100,000 objects through the first delivery.
  Array validation and full collection still read the chain at different phases.
  Trace `IH-RECOVERY-OBJECTS-1` for the checks and implementation.
- [x] Measure [manifest queries through the first delivery](../../packages/thixotrope/designs/ironhorse-incremental-checkpoints.md#manifest-queries-through-the-first-delivery).
  The [SQLite store](../endo/ironhorse-store-sqlite/src/lib.rs) reuses a successful
  check for point reads on an exclusive private connection until a write attempt.
  Both 100,000-object fixtures went from 1,185 manifest queries to four, with
  unchanged file read volume.
  Array latency improved in both local trials and the head-only result was mixed.
  Trace `IH-RECOVERY-OBJECTS-1` and `IH-NATIVE-CHECKPOINT-1` together for the
  observer, migration and commit checks and the URI fallback.
- [x] Verify [destination journal recovery](spec/registries/worker-journal-append-vectors.md)
  across ambiguous append errors and writer exit before duplicate suppression.
  The transport checks use the filesystem store and a counting worker.
  Recovery syncs a surviving journal and its directory once per store owner.
  A successful append advances the cached absolute count without rereading the file.
- [x] Combine a failed destination append with the real hub and daemon in the
  [multi-frame replay workload](spec/registries/worker-effect-replay-vectors.md).
  A full unsynced line survived process death.
  The queued frame matched its bytes and destination sequence.
  Two interrupted restarts followed by a successful one delivered each marker once.
- [x] Interrupt a [Linux VM](targets/native/virtual-power.md) at checkpoint and journal
  boundaries, including a second stop during recovery.
  The unsynced promotion rename and destination line disappeared on remount.
  The committed increment and all three ordered markers survived without duplication.
- [x] Check [both sides of SQLite WAL sync](targets/native/virtual-power.md#december-13-2026-observations),
  the first fold and the initial heap rename.
  The guest replayed two inputs before sync, zero after sync and all six before
  first publication, matching the journal byte for byte in each case.
- [x] Prevent an older worker's single-file snapshot from publishing a stale heap.
  Trace `IH-RECOVERY-COPY-1` for the
  [failed fold and WAL inspection tests](spec/registries/worker-storage-fault-vectors.md#older-single-file-snapshots).
  Both preserve the published predecessor and the input needed for replay.
- [x] Interrupt a [published fold](spec/registries/worker-virtual-power-vectors.md#fold-after-journal-trimming)
  after the consumer has trimmed the journal.
  The worker resumed the expected token at cut 6 and both restarts returned one
  without replay.
  Trace `IH-RECOVERY-FOLD-1` from publication and trimming through worker shutdown.
- [x] Check [surviving files before sync](targets/native/virtual-power.md#background-writeback)
  after a guest interruption at the first heap rename and the first destination append.
  Recovery ignored the unpublished heap and replayed six inputs on the first restart.
  The next restart resumed directly without replay.
  The destination journal kept its first line across two interruptions and the
  recorder accepted sequences 3 through 5 in order without duplicates.
- [x] Trace parsing, reopen, same-lease repair and append in one file with
  `impact IH-RECOVERY-INPUT-1`.
  The reverse trace of `packages/thixotrope/src/store/store-fs.js` lists all four
  original locations plus passive inspection, and the native audit checks each one.
- [x] Exercise [short destination appends](targets/native/virtual-power.md#short-destination-appends)
  and interrupt repair before directory sync.
  A complete record missing its newline and an incomplete object both recovered
  to the same 342-byte journal as the uninterrupted control.
  Four refusal checks exercise scratch file and directory sync failures during repair.
- [x] Exercise the [other repair outcome](targets/native/virtual-power.md#survival-of-a-repaired-journal)
  with background writeback before directory sync.
  Both replacement files survived the second guest interruption.
  The recorder accepted sequences 3 through 5 exactly once in both cases.
  Trace `IH-RECOVERY-INPUT-1` and `IH-RECOVERY-EFFECT-1` for both suites.
- [x] Link the [saved VM observations](targets/native/evidence/virtual-power-short-append.json)
  to the production checks for destination acceptance and duplicate suppression.
  `check worker-checkpoint-recovery` reports the missing generated unit and points
  to the integration, offline evidence and VM checks for the existing code.
- [x] Interrupt a [pending WAL flush](targets/native/virtual-power.md#pending-wal-flush)
  while the guest kernel waits for the journal commit.
  The interrupted guest replayed two inputs and the released control replayed none.
  Both returned one on two subsequent boots.
  Trace `IH-RECOVERY-RESYNC-1` for the worker and the saved kernel traces.
- [x] Verify a [partial page after journal trimming](targets/native/virtual-power.md#partial-main-page-after-trimming)
  before SQLite opens the remounted database.
  The test forced a 1,024-byte prefix of page 880 to storage and kept the committed WAL.
  The fresh guest read the old suffix and new prefix, then recovered the promoted token.
  Both restarts returned one with zero inputs replayed.
  Trace `IH-RECOVERY-FOLD-1` for the consumer, worker and saved evidence.
- [ ] Qualify the [remaining storage cuts](spec/holes/worker-recovery-power-loss.md),
  including physical power loss on the target storage stack.
- [x] Compare [guest disk writes](targets/native/device-writes.md) in idle intervals,
  unchanged wakes and dirty checkpoints on a dedicated volume.
  Five clean cycles with 100 MiB retained wrote 1,060,126,720 bytes under the legacy
  protocol and 245,760 bytes under the incremental protocol.
  Both protocols recorded zero bytes in the isolated 25-second quiet intervals.
- [x] Count [logical heap copy bytes](targets/native/device-writes.md#logical-heap-copy-bytes)
  independently of guest disk writes.
  With 100 MiB retained, five legacy cycles copied 529,059,840 bytes at wake and
  529,059,840 at snapshot in both the native and guest scalar runs.
  The incremental path performed neither copy.
- [x] Compare [direct worker and transport wakes](targets/native/device-writes.md#exploratory-results-on-december-13).
  A direct resume followed by EOF reproduced all 49,152 bytes per cycle at both
  heap sizes in the exploratory run.
- [x] Keep the WAL index in memory on exclusive SQLite reopen.
  Trace `IH-RECOVERY-OPEN-1` for writer exclusion and recovery from a previous
  writer that left both sidecars.
  The shared-memory file disappeared, but the clean cycle still wrote 49,152 bytes.
  An [empty file control](targets/native/device-writes.md#empty-file-control)
  reproduced that cost without SQLite in all ten samples.
- [x] Separate [daemon inspection, answer releases and guest reads](targets/native/device-writes.md#daemon-and-hub).
  Five direct daemon inspections caused no worker starts, deliveries or disk writes.
  Two answer releases woke sleeping workers without new application requests.
  Five reads on already awake workers caused 25 deliveries and 4,362,240 guest disk
  bytes without a worker start or checkpoint.
  Use `trace IH-RECOVERY-IDLE-1` for both paths.
- [x] Compare [matched resident reads](targets/native/device-writes.md#unused-publication-names)
  at three sizes of the local hub publication table.
  The largest case added 192,512 bytes of unrelated state.
  The local store resubmitted those bytes on all 35 saves, adding 6,737,920 bytes.
  The reported deployment uses a different store that writes changed rows.
- [x] Trace `IH-RECOVERY-EDGES-1` and skip unchanged page reference summaries.
  In the [linked object comparison](targets/native/device-writes.md#reference-index-work-on-dirty-checkpoints)
  782 marker edits caused 28 reverse index mutations, down from 4,726.
  Five scalar checkpoints wrote 81,920 fewer guest disk bytes at both heap sizes.
  The one-marker native checkpoint took longer in both timing series.
- [x] Trace `IH-RECOVERY-ARRAYS-1` and `IH-RECOVERY-RESERVE-1` across the real
  peer, both boot bundles, worker and store.
  The [outbound batch comparison](targets/native/device-writes.md#real-peer-deliveries-and-array-capacity)
  matched frame bytes, sequence, saved meter and 100,000 retained entries across
  replay and resident checkpoints.
  For four alternating empty and three-frame batches the combined WAL length
  fell from 11,177,688 to 1,339,128 bytes with a 4 KiB initial reserve.
  The worker still encodes and submits the whole changed array section.
- [x] [Borrow live Array rows](targets/native/device-writes.md#borrowed-array-rows-during-checkpoint-encoding)
  while encoding a dirty section and pass the validated updates directly to SQLite.
  The sparse fixture avoids copying 50,001 items and preserves the section bytes.
  The retry test checks ordinary Arrays and Arguments across a failed publication.
- [x] Compare [guest disk writes through close](targets/native/device-writes.md#array-writes-on-the-guest-disk)
  with and without the reserve on the same peer workload.
  Four alternating deliveries fell from 23,822,336 to 4,136,960 bytes.
  Moving the retained row by 24 bytes per delivery still cost 23,396,352 bytes.
  Trace `IH-RECOVERY-RESERVE-1` for the workload, offset checks and storage code.
- [x] Measure [array row movement across a workspace edit](targets/native/device-writes.md#array-rows-across-a-workspace-edit).
  Of 245 rows, one grew and only one unchanged 12-byte row moved.
  The saved inventory value survived a fresh wake.
  Neither checkpoint reached the reserve band.
- [x] Report [per-worker activity](targets/native/device-writes.md#per-worker-activity)
  in passive supervisor status, including failed attempts and clean sleeps.
  On both guest runs the 25 resident deliveries split 15 to the caller and 10
  to the counter while five status inspections left both workers asleep.
  Trace `IH-RECOVERY-IDLE-1` from the measurement contract through both projects.
- [x] Cross-check the [reported no-wake interval](targets/native/device-writes.md#service-writes-without-a-wake).
  Two workers went to sleep and the daemon recorded two snapshots during the
  24.748 seconds in which the sampled counter rose by 41,041,920 bytes.
- [x] Compare [automatic sleep and quiet windows](targets/native/device-writes.md#observing-automatic-sleep-on-linux)
  on an isolated Linux supervisor with the regular control adapter and worker.
  Five first sleep snapshots coincided with 272,019,456 service write bytes on the
  state device and the next quiet window with 147,456.
  `IH-RECOVERY-IDLE-1` traces the sampler, pending work flag, cached journal
  inspection and saved windows.
- [x] Trace [first sleep file activity](targets/native/device-writes.md#file-activity-during-first-sleep)
  across the worker, SQLite and supervisor.
  The control wrote back 33,113 main database pages and 33,286 WAL pages.
  Of the workspace's 74,186,763 arena bytes, 73,891,583 were already reusable.
- [x] Trace `IH-RECOVERY-INVENTORY-1` from the
  [workspace startup change](targets/native/device-writes.md#workspace-inventory)
  through guest string decoding and allocation to SQLite.
  Sending bounded strings in one evaluation reduced the first workspace file
  from 80,678,912 to 12,652,544 bytes.
  Across five first sleeps the guest volume wrote 137,158,656 bytes, down from
  273,477,632, with 18 workspace live deliveries in both runs.
  Existing heaps retain their layout.
- [x] Compare a [private first checkpoint using a rollback journal](targets/native/device-writes.md#first-publication-with-the-release-worker)
  against ordinary WAL in disposable release builds.
  The 16 MiB worker trial halved SQLite write bytes but used 15 sync calls instead of 3.
  In one [guest pair](targets/native/device-writes.md#guest-disk-during-five-first-sleeps)
  volume writes fell from 137.18 MB to 70.98 MB across five first sleeps.
  Aggregate snapshot time rose from 407 ms to 421 ms.
  Trace `IH-RECOVERY-HEAP-1` and `IH-RECOVERY-STORAGE-1` for both observations.
- [x] Exercise [20 failure cases](targets/native/device-writes.md#recovery-of-the-experimental-first-checkpoint)
  across the experimental worker and consumer.
  Both guest rename outcomes replayed six inputs on first recovery and none
  on the following restart.
- [x] Interrupt the [guest during both journal transitions](targets/native/virtual-power.md#private-journal-transitions).
  All four cuts around SQLite header sync retained the full journal.
  Every recovery replayed six inputs into a fresh heap and the next restart replayed none.
- [ ] Compare first sleep latency and volume writes on the target storage
  before adopting an alternative journal mode.
- [x] Compare [session size and start frequency](targets/native/device-writes.md#session-heap-sizes-and-starts-across-repeated-samples)
  across the first 17 samples.
  One roughly 68 MiB session accounted for 163 of 234 observed wake attempts
  among session workers present throughout, excluding pairs across revision changes.
  The sampled daemon totals do not establish per-session latency.
- [x] Pair [restore and sleep times with file lengths](targets/native/device-writes.md#heap-size-and-elapsed-time)
  for a single worker in a Linux guest.
  The new request arrived during replay after restore and was delivered once.
  Four other workers stayed asleep through the measurement.
- [x] Separate [control socket writes](targets/native/device-writes.md#control-socket-writes)
  from cached daemon reads.
  Reuse a single connection for the four status requests in each measurement.
  Across eight requests the guest wrote about 6 MB less in each of two runs.
  The hub and endpoint still persist routing changes on this path.
- [x] Check the [Tokyo protocol measurements](../../packages/thixotrope/designs/ironhorse-incremental-checkpoints.md#tokyo-checkpoint-protocol-measurements)
  at `1b7d43d89` against the eight archived rows.
  At 100 MiB the scalar control copied 1,058,119,680 logical bytes across five cycles.
  The incremental path made no heap copies or whole-file hashes.
  These samples predate the new WAL directory check.
- [x] Check the [December 14 Tokyo rerun](../../packages/thixotrope/designs/ironhorse-incremental-checkpoints.md#december-14-rerun)
  at `57f2953a1` with the checked WAL directory sync and the batched text decoder.
  Across 1, 16 and 100 MiB the incremental scalar median sleep was 6.66–7.24 ms
  and wake was 10.30–11.82 ms, with no whole-heap copies or hashes.
  The direct worker fixture published 100 MiB in 547.30 ms and checkpointed a
  final-byte edit in 1.76 ms with one chunk row submitted and a 74,192-byte open WAL.
  The default-limit text regression passed on fresh state.
- [ ] Stage the checkpoint worker and boot bundles on the host line with fresh scratch
  state and repeat on representative session heaps, including interruption under load.
  Pin the executable and both boot bundles for each vat across restart.
  Changing the runtime for existing state needs a separate compatibility plan.
- [x] Isolate [inbound text decoding](../../packages/thixotrope/designs/ironhorse-incremental-checkpoints.md#inbound-text-delivery)
  from SES frame hardening and compare the decoder change in the real worker path.
  Trace `IH-RECOVERY-TEXT-1` for repeated 23,000-byte text arguments at default limits.
  The changed boot completes the workload on fresh state, with the 64 KiB call still
  requiring more fuel in the same fixture.
- [ ] Measure representative messages on the target service.
  Separate cold boot, message transfer, application initialization and warm deliveries
  using the [measurement protocol](spec/decisions/worker-measurements.md).
- [ ] Measure restore and sleep by published heap size on the target service.
  Separate journal replay from restore and distinguish clean sleep from sleep
  with a final snapshot.
- [ ] Compare target-service writes during confirmed quiet intervals and during
  sleep with a final snapshot, using the same devices and daemon generation.
  Identify which files account for the writes before changing storage policy.
  The reported 47–212 kB/s window included a final 57 MB snapshot and a 10.5 MB
  hub compaction, so it cannot establish the cost of a settled idle daemon.

The December 13 tower report motivates whole-heap copy removal (item 1) and reducing
boot and wake work (part of item 6).
The size supplement also identifies wakes with no intervening delivery and disk writes
during a period with no wakes.
Measure idle wake and sleep separately from a scalar mutation and a large buffer edit.
Distinguish a host file copy, a SQLite row submission and device traffic.
A clean sleep can skip the snapshot call entirely, so the
[daemon's snapshot count](../../packages/thixotrope/src/control/measured-engine.js)
cannot serve as a count of sleeps.
Local timings do not establish the production write rate, memory use or session latency.
Deployment settings, multi-session fairness, session-program round trips, general collector
redesign and host job scheduling have separate owners or milestones.

The original IronHorse roadmap follows the [December 6 handoff][plan] from `llm` revision
`372e6adc087e4ca66700caa6380001a5b6cffc73`.
The comparison, test drivers and original requirements are preserved on `bots/codex/pigiron`
at `43958514e62f8bb16cd5cbc5ce27d8340d445b54`.
Use this file to track work in the target tree.
The native runtime contracts cover [hardening](spec/nodes/native-uint8array-harden.md),
[one metered input](spec/nodes/native-delivery-primitives.md) and
[ordinary heap checkpoints](spec/nodes/native-checkpoint-primitives.md).

[plan]: https://github.com/endojs/endo-but-for-bots/blob/43958514e62f8bb16cd5cbc5ce27d8340d445b54/rust/engine-trials/ROADMAP.md

## Progress

| Step | State | Exit condition |
| --- | --- | --- |
| M0 | Upstream baseline recorded | [Native evidence](targets/native/evidence/README.md) covers the paired workloads, rollback, Map, strict Script and application results. Full-profile ratchets and idle-machine limits remain open. |
| M1 | Operational for the pilot | [Trace](targets/native/evidence/impact-integrity.json) connects owned paths, requirements and tests. The gate rejects stale, empty and misidentified runs. Independent qualification is open. |
| M2 | [Experimental U1 pilot passes](targets/native/evidence/native-hardening.md) | Both 100 MiB shapes publish and reopen. Independent adjudication and full scratch and resumed-work accounting remain open. |
| M3 | Native primitives from [PR #1700](https://github.com/endojs/endo-but-for-bots/pull/1700) | Run one strict input and its runnable Promise jobs under one budget, return ordered private effects on completion, and let the caller explicitly checkpoint or restore the ordinary heap. |
| M4 | Pending | Read one marker in a million-entry Map without decoding unrelated bodies. Verify edits, live iteration, pins and exact tracing across restart. |
| M5 | Pending | Verify portable code admission and resume compartments, shared captures, pending promises and async frames with identical behavior and fuel. |
| M6 | Pending | Complete logical GC before explicit consumer-requested cleanup. Keep fuel and reachability invariant under optional physical reclamation. |
| M7 | Pending | Qualify one native memory and SQLite configuration, then verify browser restart independently. |

The graph includes the native primitives and their worker recovery consumer.
Keep the existing compiler, interpreter, collector and store implementations wherever they
meet reviewed requirements.
Add a contract, vectors, an ownership mapping and failed or missing evidence before changing
another behavior.
Version incompatible changes and retain the corresponding legacy behavior.
Escalate a forced migration or a change that requires replacing an engine subsystem.

## M3 review boundary

The caller supplies one linked strict Script and owns the input source and recovery policy.
A Script can return or throw.
Both completions drain runnable jobs and return their ordered effects if the budget permits.
A failed execution returns no effects.
The caller discards the affected interpreter or restores a known good checkpoint before reuse.
The ordinary heap store lets the caller choose when to checkpoint and which checkpoint to reopen.

The [grouped delivery experiment](https://github.com/endojs/endo-but-for-bots/tree/ironhorse/grouped-delivery-outbox)
preserves the Endo `DeliveryMachine`, its private input journal and replay, durable output
batches, and publication recovery tests for separate review.
The existing Thixotrope worker and transport continue to use their own journal and recovery
policy.

## Incremental checkpoint integration

The [worker recovery contract](spec/nodes/worker-checkpoint-recovery.md) traces a durable
input through dispatch, the hub watermark and the journal position selected by SQLite.
The [consumer protocol](../../packages/thixotrope/designs/ironhorse-incremental-checkpoints.md)
reuses the existing heap format and keeps the worker alive for in-place cadence checkpoints.
The [integration check](spec/README.md#trace-the-crash-recovery-path) covers the Rust process,
both boot bundles, lost replies and repeated restart.
Run the [Linux VM tests](targets/native/virtual-power.md) separately.
Physical power loss and the M4 goal of reading only demanded objects remain open.

## Next change

On the checkpoint branch, use the
[passive comparison](targets/native/device-writes.md#passive-comparison-on-the-target-service)
to distinguish clean sleeps, snapshot work and settled intervals with no activity.
Count actual copy operations separately from changes to file lengths.
Keep per-vat elapsed time separate from daemon-wide totals.
The [first sleep array sections](targets/native/device-writes.md#array-sizes-at-first-sleep)
were all below 55,000 bytes, well below the 1 MiB threshold for reserved space.
The [inventory edit](targets/native/device-writes.md#array-rows-across-a-workspace-edit)
also stayed below the reserve band.
Require evidence of significant movement on a larger application before changing
the layout.
Keep observer traffic separate when measuring the target service.
Connection reuse reduced control overhead on the local filesystem store.
Measure the deployed store independently before drawing conclusions about its writes.
Keep WAL in production.
The [private checkpoint experiment](targets/native/device-writes.md#first-publication-with-the-release-worker)
reduced writes in a guest but added syncs and did not improve aggregate snapshot time.
The process interruption and refusal tests passed, including the consumer's
journal, replay and ordered effects.
The recorded guest interruption checks cover both journal changes with the earlier boot bundle.
The [decoder boot rerun](targets/native/virtual-power.md#repeat-with-the-batched-text-decoder)
matched the recovery outcomes of the ordinary, SQLite, partial-fold and flush controls
across 55 guest boots and 20 abrupt stops.
Measure the production write rate and first sleep cost on the target storage before
considering adoption.
Keep primitive qualification and selective access to persisted Maps on the other
roadmap branches.
The [language baseline](targets/native/evidence/README.md#review-of-lost-passes) tracks the
upstream global Proxy setter failure.

## First checks

From the repository root, use Node 22.18 or later, Python 3.11 or later and the pinned Rust
toolchains.
The smoke cases also use the pinned XS submodule.

```sh
git submodule update --init c/moddable
rust/engine/spec/specgraph setup
rust/engine/spec/specgraph status
rust/engine/spec/specgraph impact IH-POLICY-BOOT-1 IH-RECOVERY-HEAP-1
rust/engine/spec/specgraph worker-check
gate=rust/engine/targets/native/workflow.py
python3 "$gate" audit
python3 "$gate" impact IH-U8H-WORK-1
python3 "$gate" impact rust/engine/ironhorse-vm/src/interp/property/integrity.rs
python3 -m unittest discover -s rust/engine/targets/native -p 'test_*.py'
out=$(mktemp -d)
python3 "$gate" run "$out/observation"
python3 "$gate" verify "$out/observation"
python3 "$gate" run "$out/pilot" --pilot
python3 "$gate" verify "$out/pilot" --pilot
python3 "$gate" run "$out/primitives" --primitives
python3 "$gate" verify "$out/primitives" --primitives
```

The upstream graph reports generation status.
Its missing units are expected for retained behavior.
Only the [native evidence process](spec/decisions/retained-code-qualification.md) can
establish integration coverage for the declared build and store.
An inherited smoke pass leaves the independent work and restart obligations open.
