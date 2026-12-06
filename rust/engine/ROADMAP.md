# Persistent IronHorse

This branch implements the [December 6 handoff][plan] starting at upstream `llm` revision
`372e6adc087e4ca66700caa6380001a5b6cffc73`.
The comparison, test drivers and original requirements are preserved on `bots/codex/pigiron`
at `43958514e62f8bb16cd5cbc5ce27d8340d445b54`.
Use this file to track work in the target tree.
Use the [specification](spec/nodes/native-uint8array-harden.md) for the pilot contract.

[plan]: https://github.com/endojs/endo-but-for-bots/blob/43958514e62f8bb16cd5cbc5ce27d8340d445b54/rust/engine-trials/ROADMAP.md

## Progress

| Step | State | Exit condition |
| --- | --- | --- |
| M0 | Measuring the upstream baseline | [Native evidence](targets/native/evidence/README.md) identifies the exact builds, observations and gaps. |
| M1 | Graph, inventory and inherited smoke checks in place | Trace a requirement to owned paths and executable checks in both directions. Reject stale and empty evidence. Keep inherited tests distinct from independent qualification. |
| M2 | Baseline failure reproduced | Pass both 100 MiB hardening shapes, work counters and fresh-process rollback under a separate schedule while preserving historical behavior. |
| M3 | Pending | Run to quiescence, preserve the successful prefix when B fails and let the consumer publish the heap, input frontier and ordered outputs atomically. |
| M4 | Pending | Read one marker in a million-entry Map without decoding unrelated bodies. Verify edits, live iteration, pins and exact tracing across restart. |
| M5 | Pending | Verify portable code admission and resume compartments, shared captures, pending promises and async frames with identical behavior and fuel. |
| M6 | Pending | Complete logical GC before explicit consumer-requested cleanup. Keep fuel and reachability invariant under optional physical reclamation. |
| M7 | Pending | Qualify one native memory and SQLite configuration, then verify browser restart independently. |

The graph starts with a single behavior and its restart dependency.
Keep the existing compiler, interpreter, collector and store implementations wherever they
meet reviewed requirements.
Add a contract, vectors, an ownership mapping and failed or missing evidence before changing
another behavior.
Version incompatible changes and retain the corresponding legacy behavior.
Escalate a forced migration or a change that requires replacing an engine subsystem.

## First checks

From the repository root, use Node 22.18 or later, Python 3.11 or later and the pinned Rust
toolchains.
The smoke cases also use the pinned XS submodule.

```sh
git submodule update --init c/moddable
rust/engine/spec/specgraph setup
rust/engine/spec/specgraph status
gate=rust/engine/targets/native/workflow.py
python3 "$gate" audit
python3 "$gate" impact IH-U8H-WORK-1
python3 "$gate" impact rust/engine/ironhorse-vm/src/interp/property/integrity.rs
python3 -m unittest discover -s rust/engine/targets/native -p 'test_*.py'
out=$(mktemp -d)
python3 "$gate" run "$out/observation"
python3 "$gate" verify "$out/observation"
```

The upstream graph reports generation status.
Its missing units are expected for retained behavior.
Only the [native evidence process](spec/decisions/retained-code-qualification.md) can
establish integration coverage for the declared build and store.
An inherited smoke pass leaves the independent work and restart obligations open.
