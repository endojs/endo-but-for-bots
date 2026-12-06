# M5 review and change impact

The December delivery-restart roadmap and PigIron's AOT, meter, turn and heap contracts are
pinned at 43958514e62f8bb16cd5cbc5ce27d8340d445b54.
The inherited IronHorse revision is 372e6adc087e4ca66700caa6380001a5b6cffc73.
The candidate starting revision inspected for the packet is
63b51e9e8997b2589202e5bcf6b7bdb2401e1423.
At that baseline, M3 exposes a compiler-linked Program catalog and no loader-only AOT
entry point. The existing compiler lowered every combined fixture Script and rejected the
duplicate-parameter strict early error in a local component probe. The existing VM executed
the six literal code bytes and returned 1. A separate Node VM harness reproduced both
ordinary JavaScript marker traces. These are preparation observations. No exact native
loader or integrated case in the new recipe has run on the baseline. The inherited paths below are candidate reuse seams.
No M5 candidate observations or independent qualification are recorded.

## Requirement ledger

| Requirement | Owner | Surfaces | Evidence |
| --- | --- | --- | --- |
| IH-AOT-IDENTITY-1 | Compiler and artifact integration | A, B | A1 independent bytes and contexts |
| IH-AOT-VERIFY-1 | VM bytecode admission | A, B | A1 verifier limits and invalid metadata |
| IH-AOT-AUTHORITY-1 | VM compartments and Endo adapter | B, C | A2 mapping, aliases and grant isolation |
| IH-AOT-RESTORE-1 | Snapshot and artifact integration | B, C, D | A2, R1 and F1 tuple and substitution |
| IH-RSM-HOME-1 | VM compartments | C, D | R1 home, grants and capture identity |
| IH-RSM-FRAME-1 | VM persistence | B, D | R1 quiescence and bad continuation metadata |
| IH-RSM-JOBS-1 | VM Promise and consumer integration | C, D, E | R1, R2 and F1 resolution and rollback |
| IH-RSM-PROXY-1 | VM object and persistence | D, E | R2 live and revoked cold/warm behavior |
| IH-RSM-FUEL-1 | Meter and consumer integration | B, C, D, E | F1 independently charged exact and short runs |

## Surfaces and inherited controls

Paths are relative to the engine directory except where prefixed with ../endo.

- **A. Lowering.** Review ironhorse-compile/src/lib.rs, coder.rs and opcodes.rs.
  Preserve the compiler_opcode_contract test and inventory supported instructions before
  adding portable records. Path-specific lowering, symbol order or metadata can differ
  while an older semantic suite still passes.
- **B. Verification and linking.** Review ironhorse-vm/src/opcode.rs and interp/link.rs,
  realm.rs, admission.rs and delivery.rs under the VM source directory.
  Compare the unlinked decoder and runtime linker boundary with the proposed verifier.
  The M3 native delivery relinker and source-compiler refusal are retained controls.
  Check that linkage cannot expose a partially admitted artifact.
- **C. Compartment and consumer policy.** Review ironhorse-vm/src/compartment.rs,
  interp/shared_persist.rs and ../endo/src/ironhorse_delivery.rs. Preserve
  ironhorse-vm/tests/guest_compartment.rs and
  ironhorse-runtime/tests/runtime_compile_meter.rs on existing entry points.
  Inventory compiler services attached to both machine and environment, including
  child inheritance and dynamic constructors.
- **D. Checkpoint.** Review VM interp/persist.rs, suspend.rs, restore.rs and
  snapshot_rows.rs, snapshot machine.rs and store.rs and the Endo SQLite store.
  Preserve async_carry, promise_carry, proxy_carry, persist_gates and
  relink_suspend_schedules. Reuse carry and row validation where they establish
  exact identities and edges. Compare root discovery with the M4 wake and trace
  contract before selecting where artifact and continuation metadata are read.
- **E. Semantics and fuel.** Review VM interp/natives/promise.rs, suspension and proxy
  paths, ironhorse-meter definitions, VM meter.rs and interp/metering.rs, delivery.rs
  and the Endo MeterBounds code. Retain await_promise_resolve_constructor,
  proxy_revocation, meter_bounds and ironhorse_meter_bounds. Pin the inherited raw
  implementation independently of the expected charge derivation and diagnose deltas.
  Keep finalizer notification outside ordinary Promise pumping.

## Gate and scope

Reuse the M3 audit, impact and execute/verify flow.
Give M5 its own named recipes and nonzero per-vector observations.
Pin required contracts, independent byte and receipt producers, inputs, source-free
runtime build and both store configurations before using results for qualification.
Require failing or explicitly missing baseline observations before production changes.
Track required artifact, compiler, VM, adapter, build, and store inputs bidirectionally.
Stale evidence or an omitted variant cannot satisfy the gate.

The integrated M5 gate requires selective wake and exact Map tracing on the M4 successor
format. Keep an M3-only store as a reference or intermediate implementation.
Use the [loader-only and integrated harness](native-code-restart-harness.md) and
the [wire and fixed authority packet](native-aot-trial-packet.md).
Record the independent review separately from inherited tests and acceptance observations. M6 adds the exact logical GC and cleanup deliveries.
M7 assigns release evidence and qualifies browser restart separately.

## First independent admission packet

A separate Sol 6.2 reader produced the
[literal admission corpus](../../targets/native/fixtures/native-aot-trial/independent/README.md)
from the exact four specification inputs and literal fixture in `specification.sha256`.
The reader was assigned those inputs in a fresh context on a shared filesystem.
The first submission, including its 81 cases and protocol, is pinned by `SHA256SUMS`
with SHA-256 `50900474af03a0511346f6f0a1ab29aa73df8614d2884d1c40eb68e8050bb2b7`.
A constant-success stand-in failed the signed-result and trailing-byte controls.
No candidate loader existed at the time of submission.
Use the compiler-free implementation of this packet as the first admission probe.
Check the expanded corpus in a disposable directory from `rust/engine`.

```sh
packet=targets/native/fixtures/native-aot-trial/independent
shasum -a 256 -c "$packet/specification.sha256"
out=$(mktemp -d)
cp -R "$packet/." "$out/"
(cd "$out" && python3 -B cases.py && shasum -a 256 -c SHA256SUMS)
```

The process protocol tests admission, literal execution and immutable grant lookup.
The receipt, provenance, general control-flow, combined restart and legacy-reader vectors
remain separate obligations.

## Local scope of the crash matrix

The frozen F1 vector uses “post-send retry” to describe a consumer scenario.
Under the [consumer handoff decision](../decisions/native-pin-recovery.md), the engine
observation ends at its local store. If the commit reply is lost, reopen the store and
read the committed input frontier and outputs. Before the consumer records disposition,
reopen again and check that the same pending bytes, order and occurrence IDs are available.
After consumer-recorded disposition, check which batches remain.
The embedding chooses which requests to retry and which outputs to transmit.
Peer acknowledgements and the exchange of object references belong to the messaging protocol.

## Literal pilot limits

The pilot admits a single strict entry with no arguments or captures.
BEGIN_STRICT establishes the frame, INTEGER_1 pushes a signed byte, SET_RESULT
consumes it and RETURN terminates with an empty operand stack.
Require three fall-through edges, the exact section boundaries and no trailing instruction.
The internal work probe counts bytes each time they are inspected, plus records,
instructions, edges and abstract slots.
Test exact and one-short work and explicit buffer limits on fresh verification.
Report the capacity of those buffers separately from unmeasured compiler-generated
stack and process overhead.
The isolated CLI exercises a trusted lookup fixture.
Guest compartment authority, cached verification and continuation recovery still
require the integrated checks above.
