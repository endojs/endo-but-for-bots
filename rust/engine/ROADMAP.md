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
| M0 | Upstream baseline recorded | [Native evidence](targets/native/evidence/README.md) covers the paired workloads, rollback, Map, strict Script and application results. Full-profile ratchets and idle-machine limits remain open. |
| M1 | Operational for the pilot | [Trace](targets/native/evidence/impact-integrity.json) connects owned paths, requirements and tests. The gate rejects stale, empty and misidentified runs. Independent qualification is open. |
| M2 | [Experimental U1 pilot passes](targets/native/evidence/native-hardening.md) | Both 100 MiB shapes publish and reopen. Complete scratch and resumed work accounting, independent adjudication and consumer-level rollback remain open. |
| M3 | [Contract and vectors reviewed](spec/registries/native-delivery-review.md), implementation paused | Prove B-only retry, quiescence and atomic publication of the heap, input frontier and ordered outputs. |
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

## Next change

M3 covers [accounting](spec/nodes/native-delivery-accounting.md),
[delivery](spec/nodes/native-delivery.md) and [publication](spec/nodes/native-publication.md).
The [test packet](spec/registries/native-delivery-vectors.md) describes expected outcomes.
No M3 checks have run.
When implementation resumes, extend the existing gate to cover the Endo adapter and M3
requirements, then freeze the trial configuration and obtain independent checks.
Start from the [grouped rollback failure](targets/native/evidence/paired/README.md).
Have A stage an edit and output, exhaust B, then retry only B.
Require the same state, ordered outputs and input frontier as uninterrupted execution.
Crash on both sides of publication and open a fresh process to determine what is visible.
Keep receipt enforcement distinct from the VM's periodic meter check.
Track the upstream global Proxy setter failure separately in the
[language baseline](targets/native/evidence/README.md#review-of-lost-passes).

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
python3 "$gate" run "$out/pilot" --pilot
python3 "$gate" verify "$out/pilot" --pilot
```

The upstream graph reports generation status.
Its missing units are expected for retained behavior.
Only the [native evidence process](spec/decisions/retained-code-qualification.md) can
establish integration coverage for the declared build and store.
An inherited smoke pass leaves the independent work and restart obligations open.
