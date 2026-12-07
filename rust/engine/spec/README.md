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
