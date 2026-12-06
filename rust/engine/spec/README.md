# IronHorse specification graph

From the repository root, install the pinned workflow with Node 22.18 or newer.

```sh
rust/engine/spec/specgraph setup
rust/engine/spec/specgraph status
rust/engine/spec/specgraph trace IH-U8H-SEM-1
rust/engine/spec/specgraph trace rust/engine/ironhorse-vm/src/interp/property/integrity.rs
rust/engine/spec/specgraph impact IH-U8H-WORK-1 --json
rust/engine/spec/specgraph trace IH-DLV-ROLLBACK-1
rust/engine/spec/specgraph trace IH-ARR-ATTR-1
rust/engine/spec/specgraph impact IH-ACC-RECEIPT-1 --json
rust/engine/spec/specgraph holes --owner
rust/engine/spec/specgraph holes --all
```

For an offline installation, pass the directory containing the pinned `workflow/`
to `setup`.
Setup checks its revision and the workflow tool file hashes.
The wrapper checks those pins again before running CLI commands.
Use `fetch-upstream` to populate the separate source cache and verify the upstream excerpts.

The Rust target traces retained files and inherited smoke cases through the
[native ownership map](../targets/native/ownership.json) and
[pilot recipe](../targets/native/recipes/uint8array-harden.json).
The CLI's generated implementation and test counts are separate from the retained paths and
inherited witnesses shown by text trace.
The resume node depends on the hardening node, so a work requirement impact includes the
resume node as a dependant.

## M3 delivery and publication

Read [accounting](nodes/native-delivery-accounting.md), [delivery](nodes/native-delivery.md)
and [publication](nodes/native-publication.md) in dependency order.
The accounting experiment selects the hardening pilot's U1 behavior.
An accounting change therefore affects both execution and recovery.
Use the [failure vectors](registries/native-delivery-vectors.md) for the expected outcomes
and the [review ledger](registries/native-delivery-review.md) for ownership,
existing controls and missing evidence.
The [delivery recipe](../targets/native/recipes/native-delivery.json) selects named native
controls through the [integration gate](../targets/native/README.md).
See the [trial evidence](../targets/native/evidence/m3/README.md) for the supported scope.

The [ordinary Array item contract](nodes/native-array-item-attributes.md) covers indexed
assignment, sort writeback and descriptor persistence in ordinary M3 and S1.
Track its independent [witness gap](holes/native-array-item-attributes-witness.md) separately
from sort accounting.

## M4 selective wake and durable Map

Start with [the cold lookup](nodes/native-selective-wake.md) and
[the transactional Map](nodes/native-durable-map.md).
The [source crosswalk](registries/native-map-sources.md) distinguishes the historical
experiments from the [eager publication control](../targets/native/evidence/m4/red/README.md).
See the [review ledger](registries/native-map-review.md) for the ownership and witness plan.
The numeric pilot tests a subset of the [full vectors](registries/native-map-vectors.md).
The [consumer boundary decision](decisions/native-pin-recovery.md) places persistent object
handles and transport at the embedding and messaging boundaries.

## M5 portable closures

The [portable closure trial](registries/native-aot-closure-trial.md) checks ordinary
inline entries and shared mutable cells in a compiler-free loader, then checks those
callable references through a separately rooted checkpoint.
The [compiler-free execution evidence](../targets/native/evidence/m5/README.md#executing-captured-code-without-the-compiler)
includes ordinary compiler output and independently derived metadata for seven programs.

## Reading status

The graph uses the [retained-code decision](decisions/retained-code-qualification.md).
The retained hardening, delivery, publication, Array and Map nodes have no generated Rust units.
The CLI reports them as missing, including when their integration tests pass.
An explicit `check` for a unit without a generation exits unsuccessfully.
Use the native target's integration gate only for the evidence its recipe names.
The graph records open independent witness gaps even when an inherited smoke passes.
Generated-unit freshness and qualification for an executed native configuration are
separate claims.
