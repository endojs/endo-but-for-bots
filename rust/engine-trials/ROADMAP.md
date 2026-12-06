# IronHorse roadmap for a persistent Hardened JavaScript VM

**Handoff for a future implementation agent. Work is paused.**
Start when the project owner resumes implementation.
Use the existing IronHorse compiler, interpreter, slot identities, native methods, meter,
exact collector, snapshot machinery and SQLite adapter.
Bring over PigIron's behavioral requirements, adversarial tests and measurement techniques.
Keep conventional JavaScript compatibility and warm execution performance visible throughout.

## Start here

> Work on the current `endojs/endo-but-for-bots` `llm` branch in a dedicated checkout.
> Read this roadmap and its four linked chapters.
> Start with M0 and M1.
> Deliver a pinned baseline, one reviewed contract, independent checks and a change-impact
> report before editing production behavior.
> Preserve code that passes, make the smallest justified change for a failing requirement,
> and demonstrate the failure and its correction.
> Record the exact commit, commands, evidence, remaining gaps and next step at each milestone.
> Stop for a decision if progress requires replacing a core subsystem or changing a published
> compatibility promise without a versioned path.

This handoff lives on the PigIron comparison branch.
Give the agent access to this checkout as a read-only evidence source alongside its target
checkout, or transfer the [handoff bundle](#handoff-bundle).
The historical [trial reports](README.md) and reference graph are inputs to review.
The approved IronHorse graph will own the new profile's behavior.
No PigIron production crate, bytecode, heap format or price schedule is a prerequisite.

## M0 — Identify the target and establish the baseline

The December 6 comparison used IronHorse `017ebfbe424fdb575b5e151d6496b8ef79774171`.
That engine tree matched the then-local `bots/llm` at `0e99e04648cd`.
The remote `llm` head checked for this roadmap was
`372e6adc087e4ca66700caa6380001a5b6cffc73`, with engine tree
`6be7110418f9b246fae52cf82db151b702b4f473`.
The engine changes include the Test262 consolidations, Promise and await semantics, Proxy
handling, typed arrays, snapshot fixtures and a hardened-closure benchmark.
The SQLite adapter, Endo engine adapter and Rust application worker matched the trial
revision byte for byte.
The [experimental patch](ironhorse-map/engine.patch) passed a context-only
`git apply --check` at the roadmap revision.
No comparison binary was rebuilt at that revision for this plan.

From the target checkout, resolve the remote again and record the actual base.

```sh
git remote -v
git fetch --no-tags bots refs/heads/llm
base=$(git rev-parse FETCH_HEAD)
git show -s --format='%H %cI %s' "$base"
git rev-parse "${base}:rust/engine"
git status --short
```

Use the remote pointing to `endojs/endo-but-for-bots` if it has another local name.
Start a feature branch at that commit without disturbing other work.
If the head has moved, review the diff from the roadmap revision and revise the affected
packets first.
Use the target checkout for all source paths, even when a reference link opens an older tree.
Keep the evidence checkout pinned separately.

* Run the [native controls](roadmap/qualification.md) and collect the matching compiler,
  feature, math, meter, snapshot, store, worker and Test262 identities.
  Use the existing [paired driver](sqlite-performance.md#reproduction) with the new IronHorse
  root and the PigIron revision pinned by that trial.
  Preserve raw results and tag all historical and current observations separately.
* The [Map reproduction](ironhorse-map/run.sh) archives a hard-coded historical revision.
  For a current comparison, make a disposable copy of the driver, pin the new SHA, check
  the patch, and run **unpatched stock first**.
  Then run both arms with the same fixtures and build configuration in scratch space.
  Keep the same-binary stock control distinct from an unpatched binary.
  Record any required patch adaptations.
  Never apply that experimental patch as a production migration.
* Publish a gap table by requirement with the current result, affected paths, inherited
  tests and missing evidence.
  Refresh each relevant baseline before changing that behavior.
  A long corpus run can proceed alongside graph authoring.

## Implementation order and completion tests

The milestones below are proposed work packages.
A milestone can close with evidence alone where the existing behavior passes.
Each row inherits the [spec-graph review process](roadmap/spec-graph.md).
Use one release configuration for the final combined run.

| Order | Work and dependencies | Evidence needed to close |
| --- | --- | --- |
| M1 | Start the [graph and ownership inventory](roadmap/spec-graph.md) after M0 identifies the target. | Trace a hardening requirement to production paths and executable checks, and a changed file back to every affected requirement. Reject a stale or empty run. Record inherited and independently checked evidence separately. |
| M2 | Use [native byte-view hardening](roadmap/qualification.md#native-hardening-pilot) as the first complete change through M1. | Both native 100 MiB shapes pass at existing limits, work avoids per-index enumeration and the semantics, rollback and meter controls pass. |
| M3 | Establish the [consumer path](roadmap/delivery-restart.md) after M1. Define the meter and artifact identities before the first delivery. | The consumer controls publication after quiescence. A failed B leaves A staged. Crash and retry recover one state, input frontier and ordered batch from the same transaction. |
| M4 | Prove [selective wake and mutation](roadmap/storage-gc.md) after M1. Integrate through M3 before accepting durable behavior. | Million-key hit, miss, edit, iteration and pin controls pass through close, including zero unrelated bodies. Exact GC sees every new reference and can recover a dropped Map. |
| M5 | Combine [restart and admission](roadmap/delivery-restart.md) with M3–M4. | Verified strict AOT execution, a retained guest compartment, aliased captures, suspended awaits and jobs resume with identical guest observations, output order and fuel. |
| M6 | Extend [GC and reclamation](roadmap/storage-gc.md) over the M3–M5 representations. | The consumer runs logical GC to completion and separately requests callbacks. Dead inventory is reclaimed. Changing physical maintenance cannot change exact or one-short outcomes. |
| M7 | Run the [release matrix](roadmap/qualification.md#release-matrix) after native convergence. | One named profile passes combined workloads and compatibility gates, followed by actual browser restart evidence. Publish unsupported combinations and rollback instructions. |

M2 can test rollback from a single committed seed before M3 exists.
Close the grouped restart check only after M3 passes.
After M1, parallel owners can cover M2, M3, the M4 read path, and the M5 artifact verifier.
Give one integrator ownership of the checkpoint schema, writer transaction, root inventory
and schedule identifiers.
Agree on their contracts before parallel code changes.
Include exact tracing when adding the first durable edge.
M6 extends that baseline to bounded maintenance and weak semantics.
Keep unsupported storage modes unavailable until their collectors can see the new edges.

## Decisions and limits

- Use an opt-in strict persistent profile.
  Preserve existing callers, historical charge schedules and supported store readers.
  Keep the current runtime compiler available to legacy callers.
  Give dynamic compilation in the new profile its own later decision and metering contract.
- Use safe Rust in all new engine and bridge code.
  Keep the reviewed in-process SQLite dependency and existing store boundary.
  Preserve the consumer's authority over scheduling, external queues, retention and the
  single authoritative history.
  No autonomous cleanup, host queue service or new worker process is required.
- Before allocating production format or meter versions, document compatibility, migration,
  admission limits and recovery of existing stores.
  Seek an owner decision for a forced migration, dropping supported behavior, relaxing
  zero-unrelated-body access, or requiring a new consumer responsibility.
  Preserve the failing example and alternatives if an architectural assumption breaks.
- Keep the [native trial results](sqlite-performance.md) as regression probes.
  Set quantitative performance tolerances from reproducible local controls and consumer
  needs before evaluating a candidate.
  No measured millisecond value in the comparison is a universal release limit.

For each handoff, record the milestone, base and candidate revisions, requirement IDs,
dependency changes, commands and raw output locations, expected and observed failures,
adjudication status, rollback path and next unblocked action.
Update progress in the target repository.
Keep the PigIron graph and the historical comparison intact.

## Handoff bundle

Give the bundle to the integrator.
An independent check writer receives only the frozen packet described in the
[workflow chapter](roadmap/spec-graph.md).
Build the reference bundle from the evidence checkout with the target commit available.
The two archives below supply different directories.

```sh
bundle=$(mktemp -d)
git archive HEAD rust/engine-trials rust/pigiron | tar -x -C "$bundle"
git archive 372e6adc087e4ca66700caa6380001a5b6cffc73 rust/engine \
  rust/endo/ironhorse-store-sqlite rust/endo/src/ironhorse_engine.rs | tar -x -C "$bundle"
tar -czf "$bundle.tar.gz" -C "$bundle" rust
```

Extract in a separate directory and start at `rust/engine-trials/ROADMAP.md`.
This is a reading copy with selected source trees.
Build in real checkouts with their Cargo workspaces, pinned submodules, graph distribution
and verified Test262 corpus.
Historical reports also link to local application research outside this bundle.
