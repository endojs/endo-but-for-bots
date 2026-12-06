---
id: native-aot-suspended-baseline
kind: registry
target: rust
depends: [native-aot-root-drivers, native-compartment-restart]
affects: [IH-AOT-VERIFY-1, IH-AOT-RESTORE-1, IH-RSM-FRAME-1, IH-RSM-HOME-1, IH-RSM-JOBS-1, IH-RSM-FUEL-1]
---

# Frozen combined restart inputs at the A3 producer boundary

Use all the exact mapped and trusted inputs in
[combined-inputs.json](../../targets/native/fixtures/native-aot-trial/combined-inputs.json)
for [R3-pending-finally](native-code-restart-vectors.md#a0-and-r3-frozen-trial-cases).
R1 is the control with a single suspension before completion.
The combined input SHA-256 is
`3dc26e75451667d84fa07232fe974786bbb6516fedacb553337efd607a65a2a8`.

Run the [fixture probe](../../targets/native/fixtures/native-aot-trial/probe_combined.py) from
the checkout root with the pinned Rust toolchain.

```sh
python3 rust/engine/targets/native/fixtures/native-aot-trial/probe_combined.py
```

The probe builds the ordinary compiler and the A3 producer, verifies the input file's digest
against the packet, and encodes all nine distinct strings as exact UTF-16LE.
A separate process compiles each source directly under the ordinary strict Script compiler and
reports the code and symbol atom lengths before artifact admission.
The producer runs with profile 3 and context 1 for mapped input, and profile 4 and context 2
for trusted input.
The probe validates the accepted envelope against the independent lengths and exact source
binding, distinguishes metadata reconstruction from later artifact verification, and leaves
temporary inputs and artifacts outside the checkout.

## Observed producer inventory

These outcomes were reproduced at A3 revision `4a9fa6931`.

| Input | UTF-16 units | Ordinary code bytes | Ordinary symbol bytes | Producer outcome |
| --- | ---: | ---: | ---: | --- |
| mapped `child` | 1201 | 1042 | 195 | Compiler output refused as `Incompatible` |
| mapped `homeProbe` | 16 | 13 | 18 | Accepted |
| trusted `seed` | 1738 | 1723 | 158 | Compiler output refused as `Incompatible` |
| trusted `prefix` | 51 | 61 | 43 | Compiler output refused as `Incompatible` |
| trusted `fulfill` | 132 | 173 | 60 | Compiler output refused as `Incompatible` |
| trusted `reject` | 132 | 173 | 59 | Compiler output refused as `Incompatible` |
| trusted `finish` | 130 | 171 | 59 | Compiler output refused as `Incompatible` |
| trusted `observe` | 177 | 188 | 94 | Compiler output refused as `Incompatible` |
| trusted `mappedReopen` | 264 | 205 | 92 | Compiler output refused as `Malformed` |

All nine inputs compiled through the ordinary strict Script API.
The accepted `homeProbe` artifact SHA-256 is
`65ce398083f0e9344fc289c3f7d27f464aea2d2ececda9662fe9760dd1396a77`.
The eight refusals are offline metadata-reconstruction outcomes, before artifact publication or
delivery.
The probe executes no guest code and opens no store.

The ordinary trusted atoms use a wide string in `seed` and array construction in the effect
inputs.
The mapped child includes substantive inline function bodies, nested exception and finally
control, two awaits in one async activation, and a 4,096-iteration loop.
Before qualifying the mapped child, derive its entry and suspension records from those ordinary
bytes.
At restore, match the exact executable identity and entry, legal suspend successor, operand and
local shapes, active handlers, pending completion and Promise reaction linkage.

## Next ordinary shared SQLite comparison

Use
[`async_activations_survive_sqlite_sleep_cycles`](../../../endo/ironhorse-store-sqlite/tests/engine_lifecycle.rs)
as the standalone SQLite control and
[`async_locals_catch_finally_and_multiple_awaits_survive_checkpoints`](../../ironhorse-snapshot/tests/async_carry.rs)
as the image and memory-store control.
The same memory-store suite includes repaired-checksum corruption of async anchors, resolver
capabilities and cursors.
The
[shared machine controls](../../ironhorse-snapshot/tests/shared_machine.rs)
exercise suspended work's defining globals and queued resumes across snapshot restore.

First run the full combined packet through the ordinary linked-code shared SQLite path with
the mapped child and home grants selected for their exact source.
Run fulfillment and rejection in separate stores.
Compare a continuous session, fresh-process SQLite opens and an in-process memory-store
reference.
After seed, prove the result aliases and first await remain pending before settlement.
Test active and between-job publication probes independently of the successful quiescent
checkpoints.

Commit prefix A, then run settlement B with the before- and after-settlement marker jobs.
Reopen after B with the continuation suspended in finally and carrying its pending return or
throw.
Run finish, reopen again, and run the guest observation and separately granted home probe.
Compare every ordered effect record against
[combined-expected.json](../../targets/native/fixtures/native-aot-trial/combined-expected.json),
including nested reaction order and the distinct final fulfillment and rejection records.
Record raw and whole fuel, remaining fuel, dispatch counts, commit frontier, outbox, semantic
checkpoint contents and allocator records.
For the funded retry, fail B one whole unit short after A has committed and replay only B
from the same predecessor.
Apply the artifact and frame corruption cases to the subsequent verified run, with repaired
enclosing checksums, and require refusal before writes.
