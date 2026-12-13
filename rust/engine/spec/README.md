# IronHorse specification graph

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

The Rust target traces retained files and maintained cases through the
[native ownership map](../targets/native/ownership.json),
[hardening recipe](../targets/native/recipes/uint8array-harden.json) and
[primitive recipe](../targets/native/recipes/native-primitives.json).
The CLI's generated implementation and test counts are separate from the retained paths and
inherited witnesses shown by text trace.
The resume node depends on the hardening node, so a work requirement impact includes the
resume node as a dependant.

The native target uses the [retained-code decision](decisions/retained-code-qualification.md).
Graph status reports missing generated units for the engine code retained in its existing crates.
An explicit `check` for such a unit reports its absent generation and exits unsuccessfully.
Use the native target's integration gate for the retained evidence.
The graph records open independent witness gaps even when an inherited smoke passes.
Generated-unit freshness and qualification for an executed native configuration are
separate claims.

## Trace the crash recovery path

The [worker recovery node](nodes/worker-checkpoint-recovery.md) covers the consumer of
the ordinary SQLite primitives.
Its [recipe](../targets/native/recipes/worker-recovery.json) names the Rust worker,
the JavaScript supervisor, the boot bundle inputs and outputs, and the test witnesses.
Trace a requirement for file and line references or a file for the applicable requirements.
Use the native impact command for machine-readable source, test and dependency mappings.

```sh
corepack yarn install --immutable
rust/engine/spec/specgraph doctor
rust/engine/spec/specgraph trace IH-RECOVERY-CUT-1
rust/engine/spec/specgraph trace rust/thixotrope-ironhorse-worker/src/main.rs
python3 -B rust/engine/targets/native/workflow.py impact IH-NATIVE-CHECKPOINT-1
rust/engine/spec/specgraph worker-check
rust/engine/spec/specgraph trace packages/thixotrope/dist-ironhorse/boot.js
rust/engine/spec/specgraph trace packages/thixotrope/dist-ironhorse/worker-peer.js
```

The Rust target's `worker-check` command builds the release worker and both bundles,
runs the worker tests, checks named native integration results and exercises the transport
with simulated failures.
It reports digests of the mapped inputs and artifacts and fails if they change during testing.
The test requires a native Unix environment with the repository's Node, Yarn, Python and Rust.
The ordinary `check` command applies to generated units.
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
| IH-RECOVERY-EFFECT-1 | The worker drains jobs and the hub commits ordered effects. |
| IH-RECOVERY-CUT-1 | The transport saves the proposed journal position and sequence numbers. |
| IH-RECOVERY-HEAP-1 | SQLite commits the reserved token with the heap changes. |
| IH-RECOVERY-REPLAY-1 | The token selects the record and the transport replays its suffix. |

The hub may publish a batch before the next heap checkpoint.
The [effect replay gap](holes/worker-effect-replay.md) describes the additional evidence
needed to connect these two local commits.
