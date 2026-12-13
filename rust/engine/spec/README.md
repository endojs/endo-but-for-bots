# IronHorse specification graph

For checkpoint changes, start with the [crash consistency review](decisions/worker-crash-consistency.md).
Run `rust/engine/spec/specgraph impact worker-crash-consistency` from the repository
root to find the affected production paths and tests across both projects.

Start with the requirement that describes the behavior you want to change.
Use `impact` to locate the production code, callers, checks and dependent contracts.
Update the requirement and its examples first, then change the affected code and tests.
Use `trace` on the affected files to check for other obligations before committing.

From the repository root, install the pinned workflow with Node 22.18 or newer.

```sh
rust/engine/spec/specgraph setup
rust/engine/spec/specgraph status
rust/engine/spec/specgraph trace IH-U8H-SEM-1
rust/engine/spec/specgraph trace rust/engine/ironhorse-vm/src/interp/property/integrity.rs
rust/engine/spec/specgraph impact IH-U8H-WORK-1 --json
rust/engine/spec/specgraph holes --all
```

Setup downloads the public GitHub Pages distribution and verifies its archive hash before extraction.
It then checks the pinned revision and workflow tool file hashes.
If Pages advances to a different revision, use an archived copy of the pinned distribution or
review and update the pins.
For offline setup, extract the pinned distribution and pass the directory containing
`workflow/` to `setup`.
The wrapper checks the revision and workflow tool file hashes again before running CLI commands.
Use `fetch-upstream` to populate the separate source cache and verify the upstream excerpts.

The Rust target combines unit citations with the
[native ownership map](../targets/native/ownership.json),
[hardening recipe](../targets/native/recipes/uint8array-harden.json),
[primitive recipe](../targets/native/recipes/native-primitives.json) and
[recovery recipe](../targets/native/recipes/worker-recovery.json).
When several operations in one file implement the same requirement, list each
location in the recovery recipe.
A path maps to a unique string in that file or to a nonempty list of distinct
strings, each of which must occur exactly once.
Keep every reviewed location visible in forward and reverse traces and count
the file once in the status inventory.
Check every mapped Rust test verdict, including additional tests in the same file.
For example, a change to `IH-RECOVERY-INPUT-1` needs review of journal parsing,
reopen, repair under the same lease, append and inspection, all in `store-fs.js`.

Text and JSON impact reports include both implementation and test locations.
Paths under `gen/` are relative to `rust/engine`.
Other production paths are relative to the repository root.
An unresolved bundle location means the expected text could not be located uniquely.
Build the bundles and check the mapping with `worker-check`.

## Start from a changed document

Pass a graph document path to `impact` to review its requirements, checks and callers.
Use a path relative to the working directory or the engine root, or an absolute path.
A node, constraint, decision, upstream record or hole has the same impact as its ID.
A vector registry names the individual requirements it exercises in its `affects` list.
Review the whole list when changing shared examples.
A path and an ID may appear in the same query.
Keep the original inputs visible and count each affected requirement once.
Unrecognized paths must fail, even when other inputs are valid.

```sh
rust/engine/spec/specgraph trace rust/engine/spec/registries/worker-status-write-vectors.md
rust/engine/spec/specgraph impact rust/engine/spec/registries/worker-status-write-vectors.md
rust/engine/spec/specgraph impact spec/registries/worker-recovery-vectors.md --json
```

Each Markdown file directly under `spec/registries/` starts with an `affects:`
block list, with one requirement ID per line.
`trace` of that file shows the declaring lines and the linked requirements.
Append `:LINE` to trace one declaration.
The examples below the list share the whole file's requirements.
`doctor` rejects missing, malformed, empty or duplicate entries, unknown IDs
and explicit IronHorse requirement references omitted from the list.
A node's relative link to a registry must resolve.
If a requirement links to a registry, include that requirement in the registry's list.
Update this list alongside the examples.
Continue to use the graph's requirement definitions and production mappings
for the actual impact calculation.

The native target uses the [retained-code decision](decisions/retained-code-qualification.md).
Graph status reports missing generated units for the engine code retained in its existing crates.
An explicit `check` for such a unit reports its absent generation and exits unsuccessfully.
Use the native target's integration gate for the retained evidence.
The graph records open independent witness gaps even when an inherited smoke passes.
Generated-unit freshness and qualification for an executed native configuration are
separate claims.
For a mapped unit without a generated directory the text reports must identify
which check applies to the existing source.
Label generation advice as applying to generated units only.
When a generated check fails for missing worker recovery code under `gen/`, show
the integration command, the offline journal evidence check and the instructions
for a fresh VM run.
Preserve the failing exit code and the pinned JSON response.
Neither a source mapping nor an earlier saved observation establishes that the
current implementation has passed its integration checks.

## Trace the crash recovery path

The [worker recovery node](nodes/worker-checkpoint-recovery.md) covers the consumer of
the ordinary SQLite primitives.
Its [recipe](../targets/native/recipes/worker-recovery.json) names the Rust worker,
the JavaScript supervisor, the boot bundle inputs and outputs, and the test witnesses.
Trace a requirement for file and line references or a file for the applicable requirements.
For example, changing the rule for supervised boot affects the Rust policy, its worker
caller, the policy vectors and the subprocess check of the durable heap.
Changing the publication order also requires reviewing Thixotrope's intent write,
SQLite commit and journal pruning.
Start with the following queries.

```sh
corepack yarn install --immutable
rust/engine/spec/specgraph doctor
rust/engine/spec/specgraph impact IH-POLICY-BOOT-1
rust/engine/spec/specgraph impact IH-RECOVERY-CUT-1 IH-RECOVERY-HEAP-1 --json
rust/engine/spec/specgraph check checkpoint-policy
rust/engine/spec/specgraph trace IH-RECOVERY-CUT-1
rust/engine/spec/specgraph trace rust/thixotrope-ironhorse-worker/src/main.rs
python3 -B rust/engine/targets/native/workflow.py impact IH-NATIVE-CHECKPOINT-1
rust/engine/spec/specgraph worker-check
rust/engine/spec/specgraph trace packages/thixotrope/dist-ironhorse/boot.js
rust/engine/spec/specgraph trace packages/thixotrope/dist-ironhorse/worker-peer.js
```

The CLI tests require current, explicit reviews of the recovery and policy links.
They check the crash decision's links to native checkpoint and rollback and change
a requirement in a temporary graph to confirm that the existing reviews go stale.
After changing a decision that affects the policy, recheck the scoped Rust inputs
even when the policy action table stays unchanged.
See the [Rust target instructions](../targets/rust/README.md) and the
[review procedure](decisions/worker-crash-consistency.md#how-to-review-a-change).

The Rust target's `worker-check` command verifies the checkpoint policy lock and checks,
builds the release worker and both bundles, runs the worker, buffer and restore tests,
checks named native integration results and exercises the transport with simulated failures.
It reports digests of the mapped inputs and artifacts and fails if they change during testing.
The test requires a native Unix environment with the repository's Node, Yarn, Python
and Rust, plus a C11 compiler and SQLite headers for the disposable test worker.
The [sync cases](registries/worker-storage-fault-vectors.md#returning-a-sync-error-through-sqlite)
and [failed copy preparation](registries/worker-storage-fault-vectors.md#older-single-file-snapshots)
use a separate executable built with the same bundled SQLite and Rust sources.
Its digest stays pinned across the fault and recovery.
Injection is armed only on the target worker's checkpoint or standalone close.
The same test build measures SQLite read requests for 16 and 100 MiB retained buffers
and [two shapes of a linked object graph](registries/worker-wake-vectors.md#cost-of-opening-a-linked-object-graph).
When measuring reads it also counts [manifest and row queries](registries/worker-wake-vectors.md#manifest-lookups).
Trace `IH-RECOVERY-OBJECTS-1` for the point-read checks, query observer and
[paired benchmark](../../../packages/thixotrope/designs/ironhorse-incremental-checkpoints.md#manifest-queries-through-the-first-delivery).
The unmodified release executable runs the other integration cases and timing benchmarks.
The [wake vectors](registries/worker-wake-vectors.md) check the first delivery and
checkpoint separately so moving a full buffer read out of startup cannot pass.
The sleep and wake benchmark checks operation counts for scalar edits and idle wakes.
The [page reference checks](registries/worker-device-write-vectors.md#page-references)
count SQLite mutations separately and check query results after rebuild and rollback.
The [array comparison](registries/worker-device-write-vectors.md#outbound-batches-and-saved-arrays)
uses the actual peer and boot bundle, replays each input and checks the resulting
frames and meter against a resident worker at every checkpoint.
The [Array encoding checks](registries/worker-array-encoding-vectors.md) compare
borrowed rows with a full snapshot, count copies and retry after a failed SQLite write.
Elapsed times are observations and have no CI threshold.
The frame checks require the freshly built SES bundle and run with assertions enabled.
Use `impact IH-RECOVERY-FRAME-1` for the pipe, the SES hardener and its 1 MiB fixture.
The 100 MiB native VM hardening matrix exercises a different implementation.
The ordinary `check` currently runs only the isolated checkpoint policy.
Five nodes still have no generated directory.
Use the integration checks above for the actual runtime path.
The text status notes and the `retained` field in `status --json` describe retained coverage.
They identify mappings and checks to run and make no claim that a test has passed.

If a previous installation reports a different workflow revision, move the ignored
`rust/engine/.specgraph` directory aside and run `setup` again.

### Following one delivery through recovery

Use these requirement IDs with `trace` in execution order.

| Requirement | What to inspect |
| --- | --- |
| IH-RECOVERY-BOOT-1 | The runtime pins the worker and boot scripts and fences prior writers. |
| IH-RECOVERY-INPUT-1 | The transport journals the input and the daemon finds pending work. |
| IH-RECOVERY-FRAME-1 | The pipe hardens the decoded bytes using the worker's SES bundle. |
| IH-RECOVERY-EFFECT-1 | The worker drains jobs and the hub commits ordered effects. |
| IH-RECOVERY-ARRAYS-1 | Trace the outbound queue through array storage and resumed delivery. |
| IH-RECOVERY-RESERVE-1 | Check the SQLite array record layout, rollback and old writer compatibility. |
| IH-RECOVERY-INVENTORY-1 | Follow workspace initialization through compilation and first sleep. |
| IH-RECOVERY-CUT-1 | The transport saves the proposed journal position and sequence numbers. |
| IH-RECOVERY-OPEN-1 | Follow exclusive SQLite open, writer exclusion and WAL recovery. |
| IH-RECOVERY-EDGES-1 | Check when the store may reuse a dirty page’s reverse references. |
| IH-RECOVERY-HEAP-1 | SQLite commits the reserved token with the heap changes. |
| IH-RECOVERY-STORAGE-1 | Check the surviving heap, token and journal when a storage operation fails. |
| IH-RECOVERY-FOLD-1 | Follow an acknowledged checkpoint through journal trimming and SQLite close. |
| IH-RECOVERY-COPY-1 | Check that a pinned older worker left a self-contained database before copying it. |
| IH-RECOVERY-RESYNC-1 | Sync a surviving WAL and its directory before readiness can authorize journal trimming. |
| IH-RECOVERY-IDLE-1 | Distinguish passive inspection, answer releases and guest calls. |
| IH-RECOVERY-WAKE-1 | Inspect lazy attachment, bounded buffer accesses and SQLite read volumes. |
| IH-RECOVERY-OBJECTS-1 | Compare object reads during array validation and the first delivery with full collection. |
| IH-RECOVERY-FAULT-1 | Preserve replay after a deferred storage failure during delivery. |
| IH-RECOVERY-INTENT-1 | Reject a mismatched reference or invalid successor before replay. |
| IH-RECOVERY-REPLAY-1 | The token selects the record and the transport replays its suffix. |

For a change to checkpoint ordering, inspect the complete path in one query.

```sh
rust/engine/spec/specgraph impact IH-RECOVERY-CUT-1 IH-POLICY-REQUEST-1 \
  IH-RECOVERY-HEAP-1 IH-RECOVERY-FOLD-1 spec/registries/worker-recovery-vectors.md
```

In [the transport](../../../packages/thixotrope/src/core/durable-worker-transport.js),
`checkpointInternal` writes the intent before the
[adapter](../../../packages/thixotrope/src/ironhorse/ironhorse-engine.js)
sends the reserved token to the [worker](../../../rust/thixotrope-ironhorse-worker/src/main.rs).
After a matching reply, `publishSnapshot` saves the watermarks before journal pruning.
After an interruption, `recoverSnapshot` chooses the record by the recovered token.
Review the [restart cases](../../../packages/thixotrope/test/incremental-checkpoint-transport.test.js)
with the [SQLite WAL cases](../../../rust/thixotrope-ironhorse-worker/tests/checkpoint.rs).

The hub may publish a batch before the next heap checkpoint.
The [effect replay check](holes/worker-effect-replay.md) compares the original and
replayed frames before the hub suppresses duplicates.
The [storage fault vectors](registries/worker-storage-fault-vectors.md) distinguish
returned errors, reconstructed heap images, virtual machine loss and physical power loss.
For a fresh guest without the old kernel's page cache, run the
[virtual interruption test](../targets/native/virtual-power.md) separately.
Trace `IH-RECOVERY-FOLD-1` for the [partial-page test](../targets/native/virtual-power.md#partial-main-page-after-trimming)
and the pre-start check of surviving bytes after the journal was trimmed.
For a stop during SQLite's WAL sync, use the [pending flush suite](../targets/native/virtual-power.md#pending-wal-flush).
Trace `IH-RECOVERY-STORAGE-1`, `IH-RECOVERY-RESYNC-1` and `IH-RECOVERY-REPLAY-1`
to find the worker, the consumer's checkpoint choice and the recorded guest traces.
Use the [writeback suite](../targets/native/virtual-power.md#background-writeback)
to require survival of the unpublished heap and the first destination journal line.
Trace `IH-RECOVERY-HEAP-1`, `IH-RECOVERY-INPUT-1` and `IH-RECOVERY-EFFECT-1` to
find the production paths and the offline check of the recorded guest observations.
The [short append suite](../targets/native/virtual-power.md#short-destination-appends)
interrupts repair of the destination journal.
The [delayed repair suite](../targets/native/virtual-power.md#survival-of-a-repaired-journal)
requires the renamed replacement on remount before the next daemon can repair it.
Both `IH-RECOVERY-INPUT-1` and `IH-RECOVERY-EFFECT-1` link to the repair boundary,
the checker and its saved observations.
The ordinary worker check also requires all four combinations of short tail and
[refused sync](registries/worker-journal-append-vectors.md#refusal-during-journal-repair).
To measure [guest disk writes](../targets/native/device-writes.md) with a counting
program and the same release worker, use the separate `writes` suite.
Both `worker-check` and `writes` verify the [logical copy lengths](registries/worker-device-write-vectors.md#active-cases)
for the legacy control and reject an incremental whole-file copy.
Use `trace IH-RECOVERY-HEAP-1` for the normal path and `trace IH-RECOVERY-COPY-1`
for the legacy control.
For a live supervisor, [sample worker activity](../targets/native/device-writes.md#passive-comparison-on-the-target-service)
without starting a guest query.
Trace `IH-RECOVERY-IDLE-1` for the queue, supervisor status, Linux counter collection
and verification of the saved windows.
Use the [first sleep trace](../targets/native/device-writes.md#file-activity-during-first-sleep)
to separate main file, WAL and other writeback in the disposable guest.
Run `impact IH-RECOVERY-INVENTORY-1` to follow the
[workspace comparison](../targets/native/device-writes.md#workspace-inventory)
from the factory source through decoding and allocation to SQLite.
The native Python suite rechecks both captures.
The worker check also runs workspace initialization and restart tests.
Use the [daemon suite](../targets/native/device-writes.md#daemon-and-hub) to
include the hub and distinguish worker starts from deliveries.
Trace `IH-RECOVERY-IDLE-1` for the [timing fields](registries/worker-device-write-vectors.md#per-worker-timings),
the transport, supervisor and corresponding observations.
The native check runs the controlled clock and supervisor tests.
The guest checks per-worker activity against the independent engine totals.
For a [paired guest disk comparison](../targets/native/device-writes.md#array-writes-on-the-guest-disk),
run the `arrays` suite with the pre-reserve and current workers.
The guest uses a single delivery per wake and includes the database fold on sleep.
`worker-check` verifies the mapped test anchors but does not launch QEMU.
