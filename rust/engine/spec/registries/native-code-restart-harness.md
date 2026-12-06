---
id: native-code-restart-harness
kind: registry
target: rust
depends: [native-verified-artifact, native-compartment-restart]
affects: [IH-AOT-VERIFY-1, IH-AOT-RESTORE-1, IH-RSM-FRAME-1, IH-RSM-FUEL-1]
---

# M5 experimental process harness

## Submissions

Provide the [wire packet](native-aot-trial-packet.md), behavior nodes and pinned vectors to
an independent checker. Pin the exact submitted cases, programs, ledger, binary digests and
the checker's first answer before giving access to runtime or previous observations.
The hand-authored literal wire encoder in targets/native/fixtures/native-aot-trial supplies
envelope bytes and the result 1 oracle. It is independent of production encoding and execution.
Its expected literal is a wire-level fixture.
The trial fixture digest list is targets/native/fixtures/native-aot-trial/packet.sha256. Separately check compiler reproducibility
against the compiler's strict Script output and publish the lowered object and source binding.

- `compile(unit, context)` starts the offline compiler; it emits artifact bytes and a
  trusted exact-source association. A refused strict source publishes neither output.
- `boot(catalog, store, trial)` creates a disposable store and fixed effect tag. The
  loader verifies the tuple, pregrants and admitted entries before handle publication.
  `input(ordinal, entry, wholeFuel)` supplies a named verified entry under M3.
  `publish(attempt, expectedHead)` uses the M3 commit and outbox.
- `reopen(copy, catalog, binary)` exits the previous process, reopens through the specified
  reader and reports refusal class or ready. Inspect without store writes, then observe
  ordinary guest behavior through a later verified input. `fault(copy, case)` makes
  one isolated substitution with integrity bindings otherwise valid as applicable.
- `collectTrace(copy)` uses the M4 exact tracing observer to report reachable edges of
  the captured closure, environment, live frame, Promise and durable Map. It does not
  introduce a new guest collection or cleanup feature.

Capture per-case raw debit, rejection cause, stable check site and first refusal, logical
quota and exact copy cost, consumed frontier, ordered effects and occurrence IDs.
Record opens through close, metadata and physical body accesses, related and unrelated
payloads, cached and linked code identity, authority and frame validation, exact trace edges,
store writes, and isolated byte/work/space peaks. Compare symbolic IDs independently of
physical addresses, page faults, store rows and native process handles.

## Loader-only test

Build compiler-facing CLI and loader as distinct native Rust dependency roots.
Pin Cargo.lock, named features, target and toolchain. Save cargo metadata and cargo tree
features plus normal and build edges from the loader root, including transitive dependencies.
Reject ironhorse-compile, source parser entry points and the existing Endo Program::compile
adapter in the loader graph. Audit runtime and environment compiler attachment, default
and inherited child services, module loader fallback, and linked executable symbol inputs.
The loader may reuse VM, snapshot, store and publication code factored independently of
the compilation adapter. Keep the original native M3 build unchanged as a reference.

Copy only loader binary, trusted catalog, exact authorized source-string data if needed
for a mapping call, immutable artifacts and store files to a fresh process directory.
No source files, executable compiler, build tool, guest loader service or network is present.
Check the positive payload and a mapped lookup after reopen, compiler and host-loader
fallback refusal, and both directions of reader incompatibility. A compiler-present run
with a no-call counter is only a reference arm.

## M4 integration and trace

Use M3 memory and SQLite as bounded reference arms. The integrated gate requires a combined
M4 successor SQLite run, with a durable Map holding a relevant closure and an unrelated
cold object, and a separate unrelated cold artifact in the catalog.
Inventory exact reachability before and after dropping roots. Include Map entry to closure,
closure to home environment and shared capture, frame to callable and operands, pending
reaction to frame and its resolver and result Promise, and callable or frame to the
immutable artifact via the verified entry. Root ownership follows the guest graph for cells,
frames and pending reactions, and the trusted catalog for retained artifact files.
A dropped Map edge releases only its own reference. A still-reachable frame may keep the
same cell and artifact alive. Observe the edges with the M4 exact trace witness. Keep
artifact file retention owned by the consumer and schedule no M6 callbacks.
Require zero unrelated heap or code body fetches from pre-open through close, with the
cold missing/corrupt distinction and physical cap from the wire packet.
Use the two-entry Map for exact edge observations and rerun the M4 two-scale point checks
under the combined compatibility tuple with the relevant closure as the selected value.

## Independent fuel trace

Use stable IDs `map.match`, `map.refused`, `closure.resume`, `await.resume`,
`job.dequeue`, `job.nested`, `promise.adopt` and `delivery.settle`.
Require the artifact/entry/instruction or native site and occurrence on every logical event.
Record before and after raw totals, settled check outcome and exact source-match debit.
The independent expectation producer reads the frozen schedule and the verified fixture's
logical instruction/native event path. Include inherited reservations and reversals.
Use replay, cold open, warm, delayed I/O and each declared physical maintenance schedule.
The receipt-minus-one case must fail. A separate derived budget must pass admission and
before-settlement jobs, then exhaust at a named settled site inside the resumed job.
Use the fixture's repeated cell/read loop for that arm, increasing the loop count in the
disposable independent fixture only if the selected schedule's floor leaves no such budget.
Freeze the count and exact expected failure site before a candidate run.

## Recovery and applicability

Run process exit before commit and loss of the local commit reply with the AOT+M4 tuple.
Before the consumer records disposition, reopen twice and compare the pending output bytes,
order and occurrence IDs. After the consumer records disposition, reopen and check which
batches remain. This measures what the consumer can recover locally.
The consumer owns dispatch and retry. Peer acknowledgements belong to the messaging protocol.
Run the deliberately split outbox/heap transaction control on the same tuple.
A valid isolated M3 test does not establish those outcomes on other layouts.
Preserve a real legacy worker/store pair through attempts by the opposite reader; compare
its durable bytes and demonstrate another normal legacy worker input and reopen.
