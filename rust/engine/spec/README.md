# IronHorse specification graph

From the repository root, install the pinned workflow with Node 22.18 or newer.

```sh
rust/engine/spec/specgraph setup
rust/engine/spec/specgraph status
rust/engine/spec/specgraph trace IH-U8H-SEM-1
rust/engine/spec/specgraph trace rust/engine/ironhorse-vm/src/interp/property/integrity.rs
rust/engine/spec/specgraph impact IH-U8H-WORK-1 --json
rust/engine/spec/specgraph trace IH-DLV-ROLLBACK-1
rust/engine/spec/specgraph impact IH-ACC-RECEIPT-1 --json
rust/engine/spec/specgraph holes --owner
rust/engine/spec/specgraph holes --all
```

Setup downloads the public GitHub Pages distribution and verifies its archive hash before extracting it.
It then checks the pinned revision and workflow tool file hashes.
If Pages advances to a different revision, use an archived copy of the pinned distribution or
review and update the pins.
For an offline installation, extract the pinned distribution and pass the directory containing
`workflow/` to `setup`.
The wrapper checks the revision and workflow tool file hashes again before running CLI commands.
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

## Reading status

The graph uses the [retained-code decision](decisions/retained-code-qualification.md).
The retained hardening, delivery and publication nodes have no generated Rust units.
The CLI reports them as missing, including when their integration tests pass.
An explicit `check` for a unit without a generation exits unsuccessfully.
Use the native target's integration gate only for the evidence its recipe names.
The graph records open independent witness gaps even when an inherited smoke passes.
Generated-unit freshness and qualification for an executed native configuration are
separate claims.
